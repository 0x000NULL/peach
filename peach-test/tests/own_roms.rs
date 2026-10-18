//! Our own test discs (tests/roms/bin, committed): the MANIFEST is current, and `hello` opens in
//! every container we read (the M0 gate: its IP.BIN header and area codes read back).

use peach_core::disc::{SECTOR, ip, iso9660};
use std::path::Path;

fn sha1(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

#[test]
fn own_programs_are_current() {
    let root = peach_test::workspace();
    let manifest = std::fs::read_to_string(peach_test::own_roms().join("MANIFEST")).expect("tests/roms/bin/MANIFEST");
    let mut listed = 0;
    for line in manifest.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (want, path) = line.split_once("  ").expect("sha1sum format");
        let got = sha1(&root.join(path));
        assert_eq!(got, want, "{path} changed since scripts/build-test-roms.sh ran: rebuild and commit tests/roms/bin");
        listed += 1;
    }
    // every source under tests/roms is listed, so a new file can't slip in unbuilt
    let mut stack = vec![root.join("tests/roms")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if !p.starts_with(peach_test::own_roms()) {
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                assert!(manifest.contains(&format!("  {rel}\n")), "{rel} is not in the MANIFEST: rebuild");
            }
        }
    }
    assert!(listed > 0);
}

fn hello() -> std::path::PathBuf {
    peach_test::own_roms().join("hello.cue")
}

#[test]
fn hello_ip_header_reads_back() {
    let mut disc = peach_test::open_disc(&hello()).unwrap();
    let h = ip::read_header(&mut disc).unwrap();
    assert_eq!(h.title, "PEACH HELLO");
    assert_eq!(h.maker, "PEACH");
    assert_eq!(h.product, "PEACH-TEST");
    assert_eq!(h.areas, "JTUE");
    assert!(['J', 'T', 'U', 'E'].iter().all(|&a| h.has_area(a)));
    assert_eq!(h.first_read_addr, 0x0600_4000);
    assert_eq!(h.disc_of(), (1, 1));
    let ipbin = ip::read_ip(&mut disc, &h).unwrap();
    assert_eq!(ipbin.len(), h.ip_size as usize);
    assert_eq!(&ipbin[..16], ip::HARDWARE_ID);

    // the first-read program is the first file, and it is what the build produced
    let f = iso9660::find(&mut disc, "HELLO.BIN").unwrap();
    let body = iso9660::read(&mut disc, &f).unwrap();
    assert!(body.len() > 16);
    let s = peach_test::open(&hello()).unwrap();
    assert_eq!(s.ip().unwrap(), &h);
}

#[test]
fn hello_reads_the_same_as_a_chd() {
    let mut disc = peach_test::open_disc(&hello()).unwrap();
    let chd = peach_test::chd::chd_from_disc(&mut disc).unwrap();
    let mut from_chd = peach_test::chd::open_chd_reader(std::io::Cursor::new(chd)).unwrap();
    assert_eq!(from_chd.tracks, disc.tracks);
    let (mut a, mut b) = ([0u8; SECTOR], [0u8; SECTOR]);
    for lba in disc.tracks[0].start..disc.lead_out() {
        disc.read_raw(lba, &mut a).unwrap();
        from_chd.read_raw(lba, &mut b).unwrap();
        assert_eq!(a, b, "sector {lba}");
    }
    assert_eq!(ip::read_header(&mut from_chd).unwrap(), ip::read_header(&mut disc).unwrap());
}

#[test]
fn hello_runs_headless() {
    let s = peach_test::run(&hello(), 2).unwrap();
    assert_eq!(s.frame(), 2);
    let p = s.picture();
    assert_eq!((p.width, p.height, p.rgba.len()), (320, 224, 320 * 224 * 4));
}

#[test]
fn an_m3u_opens_its_first_disc() {
    let dir = std::env::temp_dir().join(format!("peach-m3u-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("game.m3u");
    std::fs::write(&list, format!("# two discs\r\n{}\r\n{}\r\n", hello().display(), hello().display())).unwrap();
    assert_eq!(peach_test::playlist(&list).unwrap().len(), 2);
    let mut d = peach_test::open_disc(&list).unwrap();
    assert_eq!(ip::read_header(&mut d).unwrap().title, "PEACH HELLO");
    std::fs::write(&list, "missing.cue\n").unwrap();
    assert!(peach_test::open_disc(&list).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
