//! The exit titles (PEACH_ROMS, read only; skipped when unset): each disc opens from its cue
//! sheet and its IP.BIN header reads as recorded here (observed at M0, CLEAN-ROOM). Set
//! PEACH_ROMS_SHA1=1 to also check every file against the folder's MANIFEST (3.1 GiB).

use peach_core::disc::ip;

struct Title {
    dir: &'static str,
    product: &'static str,
    areas: &'static str,
    first_read: u32,
    tracks: usize,
    audio: usize,
}

const TITLES: &[Title] = &[
    Title { dir: "Guardian Heroes (USA)", product: "MK-81035", areas: "UT", first_read: 0x0600_4000, tracks: 24, audio: 23 },
    Title { dir: "Panzer Dragoon II Zwei (USA)", product: "MK-81022", areas: "JTU", first_read: 0x0600_8000, tracks: 4, audio: 3 },
    Title { dir: "Virtua Fighter 2 (USA) (RE)", product: "MK-81014", areas: "U", first_read: 0x0600_4000, tracks: 34, audio: 33 },
    Title { dir: "X-Men vs. Street Fighter (Japan) (3M)", product: "T-1226G", areas: "J", first_read: 0x0600_8000, tracks: 41, audio: 40 },
    Title { dir: "Daytona USA (USA)", product: "MK-81200", areas: "BKUT", first_read: 0x0600_3000, tracks: 22, audio: 21 },
    Title { dir: "Panzer Dragoon Saga (USA) (Disc 1)", product: "MK-81307", areas: "U", first_read: 0x0600_6000, tracks: 3, audio: 2 },
];

#[test]
fn exit_titles_open_and_their_headers_read() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    for t in TITLES {
        let cue = roms.join(t.dir).join(format!("{}.cue", t.dir));
        let mut disc = peach_test::open_disc(&cue).unwrap();
        let h = ip::read_header(&mut disc).unwrap();
        assert_eq!((h.product.as_str(), h.areas.as_str(), h.first_read_addr), (t.product, t.areas, t.first_read), "{}", t.dir);
        assert_eq!((disc.tracks.len(), disc.audio_tracks().count()), (t.tracks, t.audio), "{}", t.dir);
        let ipbin = ip::read_ip(&mut disc, &h).unwrap();
        assert_eq!(ipbin.len(), h.ip_size as usize, "{}", t.dir);
    }
}

#[test]
fn exit_titles_match_the_manifest() {
    let (Some(roms), Ok("1")) = (peach_test::roms_dir(), std::env::var("PEACH_ROMS_SHA1").as_deref()) else {
        eprintln!("PEACH_ROMS or PEACH_ROMS_SHA1=1 unset: skipped");
        return;
    };
    let manifest = std::fs::read_to_string(roms.join("MANIFEST")).unwrap();
    for t in TITLES {
        let mut n = 0;
        for line in manifest.lines().filter(|l| !l.starts_with('#')) {
            let Some((want, rel)) = line.split_once("  ") else { continue };
            if !rel.starts_with(t.dir) {
                continue;
            }
            let bytes = std::fs::read(roms.join(rel)).unwrap();
            assert_eq!(sha1_smol::Sha1::from(bytes).digest().to_string(), want, "{rel}");
            n += 1;
        }
        assert_eq!(n, t.tracks + 1, "{}: one cue and a bin a track", t.dir);
    }
}

/// Guardian Heroes (USA) reaches its title screen as shipped (a blank backup RAM: BUP's read
/// finds no file), and frame 8745 shows the title with PRESS START BUTTON. The golden was
/// pinned after the contact-sheet review (2026-10-20). A title run: slow in debug.
#[test]
fn guardian_heroes_title() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Guardian Heroes (USA)";
    let s = peach_test::run(&roms.join(dir).join(format!("{dir}.cue")), 8745).unwrap();
    let pic = s.picture();
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    assert_eq!(format!("{hash:016x}"), "3758ef1979fd3e3d", "GH's title changed: new contact sheet");
}

/// Radiant Silvergun (Japan) reaches its title with Start held at frames 700-719 and 1000-1019
/// (past the Treasure and ESP logos), and frame 2400 shows the title: 704 x 448 in
/// double-density interlace, the frame the last two fields woven (the ship art panel on the
/// left over all 448 lines, the logo, PRESS START BUTTON). The golden was pinned after the
/// contact-sheet review (2026-10-20). A title run: slow in debug.
#[test]
fn radiant_silvergun_title() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Radiant Silvergun (Japan)";
    let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
    for _ in 0..2400 {
        let next = s.frame() as u32 + 1;
        if s.bus.smpc.pads[0].is_some() {
            let start = (700..720).contains(&next) || (1000..1020).contains(&next);
            s.bus.smpc.pads[0] = Some(if start { peach_core::smpc::pad::START } else { 0 });
        }
        s.run_frame();
    }
    let pic = s.picture();
    assert_eq!((pic.width, pic.height), (704, 448), "the woven double-density frame");
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    assert_eq!(format!("{hash:016x}"), "a66673a14b42097c", "RS's title changed: new contact sheet");
}
