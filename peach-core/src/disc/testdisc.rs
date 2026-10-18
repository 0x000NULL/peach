//! Builds small Saturn discs in memory, for tests and for our own test programs
//! (`peach-mkdisc`): a Mode1/2352 data track whose first 16 sectors are the system area (IP.BIN,
//! our own header and IP code; never Sega's security code), then an ISO9660 volume holding the
//! given files (paths like `DIR\NAME.EXT;1`), and optionally audio tracks after it. Each
//! directory must fit one sector. Adapted from Fig's testdisc (CLEAN-ROOM).

use super::{DATA, Disc, LEAD_IN, MemSource, SECTOR, SYNC, Track, TrackKind};
use std::collections::BTreeMap;

fn both16(v: u16) -> [u8; 4] {
    let [a, b] = v.to_le_bytes();
    [a, b, b, a]
}

fn both32(v: u32) -> [u8; 8] {
    let l = v.to_le_bytes();
    [l[0], l[1], l[2], l[3], l[3], l[2], l[1], l[0]]
}

fn dir_record(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
    let mut r = vec![0u8; 33];
    r[2..10].copy_from_slice(&both32(lba));
    r[10..18].copy_from_slice(&both32(size));
    r[25] = if dir { 2 } else { 0 };
    r[28..32].copy_from_slice(&both16(1));
    r[32] = name.len() as u8;
    r.extend_from_slice(name);
    if r.len() % 2 == 1 {
        r.push(0);
    }
    r[0] = r.len() as u8;
    r
}

/// Encodes a Mode1 sector at absolute `lba` holding `data` (EDC/ECC left zero).
fn sector(lba: u32, data: &[u8]) -> [u8; SECTOR] {
    let mut s = [0u8; SECTOR];
    s[..12].copy_from_slice(&SYNC);
    let (m, sec, f) = super::lba_to_msf(lba);
    let bcd = |v: u8| (v / 10) << 4 | (v % 10);
    s[12..16].copy_from_slice(&[bcd(m), bcd(sec), bcd(f), 1]);
    s[16..16 + data.len()].copy_from_slice(data);
    s
}

/// The data track as a raw Mode1/2352 image (a `.bin` starting at 00:02:00). `ip` is the whole
/// IP.BIN (at most 16 sectors); `files` are `(path, contents)`, laid out in the given order
/// after the directories, so the first file is the one IP's first read finds first.
pub fn data_track(ip: &[u8], volume_id: &str, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    assert!(ip.len() <= 16 * DATA, "IP.BIN overflows the system area");
    // Directory tree: dir path ("" = root) -> child names (dirs and files).
    let mut dirs: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    dirs.insert(String::new(), Vec::new());
    for (path, _) in files {
        let parts: Vec<&str> = path.split('\\').collect();
        let mut parent = String::new();
        for (i, p) in parts.iter().enumerate() {
            let is_dir = i + 1 < parts.len();
            let entry = (p.to_string(), is_dir);
            let kids = dirs.entry(parent.clone()).or_default();
            if !kids.contains(&entry) {
                kids.push(entry);
            }
            if is_dir {
                parent = if parent.is_empty() { p.to_string() } else { format!("{parent}\\{p}") };
                dirs.entry(parent.clone()).or_default();
            }
        }
    }
    // Volume sectors: 0-15 the system area, 16 PVD, 17 terminator, a directory each, the files.
    let mut next = 18u32;
    let dir_lba: BTreeMap<String, u32> = dirs.keys().map(|d| (d.clone(), (next, next += 1).0)).collect();
    let mut file_lba = BTreeMap::new();
    for (path, data) in files {
        file_lba.insert(path.to_string(), next);
        next += (data.len() as u32).div_ceil(DATA as u32).max(1);
    }
    let total = next as usize;
    let mut vol = vec![vec![0u8; DATA]; total];
    for (i, chunk) in ip.chunks(DATA).enumerate() {
        vol[i][..chunk.len()].copy_from_slice(chunk);
    }

    let mut pvd = vec![0u8; DATA];
    pvd[0] = 1;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 1;
    let pad32 = |s: &str| {
        let mut f = [b' '; 32];
        f[..s.len().min(32)].copy_from_slice(&s.as_bytes()[..s.len().min(32)]);
        f
    };
    pvd[8..40].copy_from_slice(&pad32("SEGA SEGASATURN"));
    pvd[40..72].copy_from_slice(&pad32(volume_id));
    pvd[80..88].copy_from_slice(&both32(total as u32));
    pvd[128..132].copy_from_slice(&both16(DATA as u16));
    let root = dir_record(&[0], dir_lba[""], DATA as u32, true);
    pvd[156..156 + root.len()].copy_from_slice(&root);
    vol[16] = pvd;
    vol[17][0] = 255;
    vol[17][1..6].copy_from_slice(b"CD001");
    vol[17][6] = 1;

    for (d, kids) in &dirs {
        let me = dir_lba[d];
        let parent = d.rsplit_once('\\').map_or(String::new(), |(p, _)| p.to_string());
        let mut buf = dir_record(&[0], me, DATA as u32, true);
        buf.extend(dir_record(&[1], dir_lba[if d.is_empty() { "" } else { parent.as_str() }], DATA as u32, true));
        let mut kids = kids.clone();
        kids.sort();
        for (name, is_dir) in kids {
            let full = if d.is_empty() { name.clone() } else { format!("{d}\\{name}") };
            let (lba, size) = if is_dir {
                (dir_lba[&full], DATA as u32)
            } else {
                let data = &files.iter().find(|(p, _)| *p == full).unwrap().1;
                (file_lba[&full], data.len() as u32)
            };
            buf.extend(dir_record(name.as_bytes(), lba, size, is_dir));
        }
        assert!(buf.len() <= DATA, "test directory {d} overflows a sector");
        vol[me as usize][..buf.len()].copy_from_slice(&buf);
    }
    for (path, data) in files {
        let lba = file_lba[*path] as usize;
        for (i, chunk) in data.chunks(DATA).enumerate() {
            vol[lba + i][..chunk.len()].copy_from_slice(chunk);
        }
    }

    let mut image = Vec::with_capacity(total * SECTOR);
    for (i, s) in vol.iter().enumerate() {
        image.extend_from_slice(&sector(LEAD_IN + i as u32, s));
    }
    image
}

/// The cue sheet for a data track file and audio track files (Redump's layout: each audio track
/// with a two-second stored pregap, INDEX 00 at 00:00:00 and INDEX 01 at 00:02:00).
pub fn cue_sheet(data_file: &str, audio_files: &[&str]) -> String {
    let mut s = format!("FILE \"{data_file}\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n");
    for (i, a) in audio_files.iter().enumerate() {
        s += &format!("FILE \"{a}\" BINARY\r\n  TRACK {:02} AUDIO\r\n    INDEX 00 00:00:00\r\n    INDEX 01 00:02:00\r\n", i + 2);
    }
    s
}

/// Builds the disc in memory: the data track, then each audio track (raw 16-bit stereo
/// samples, a two-second stored pregap of silence added in front).
pub fn build(ip: &[u8], files: &[(&str, Vec<u8>)], audio: &[Vec<u8>]) -> Disc {
    let data = data_track(ip, "PEACH_TEST", files);
    let names: Vec<String> = (0..audio.len()).map(|i| format!("a{i}.bin")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut images = vec![data];
    for a in audio {
        let mut t = vec![0u8; 150 * SECTOR];
        t.extend_from_slice(a);
        t.resize(t.len().div_ceil(SECTOR) * SECTOR, 0);
        images.push(t);
    }
    let sizes: Vec<u64> = images.iter().map(|i| i.len() as u64).collect();
    let mut n = 0;
    let sheet = super::cue::parse(&cue_sheet("d.bin", &refs), |_| {
        n += 1;
        Ok(sizes[n - 1])
    })
    .expect("our own cue sheet parses");
    Disc::new(sheet.tracks, Box::new(MemSource(images)))
}

/// A one-track disc with `files` and a minimal IP.BIN for `header` (tests).
pub fn simple(header: &super::ip::IpHeader, files: &[(&str, Vec<u8>)]) -> Disc {
    let mut ip = vec![0u8; super::ip::HEADER];
    header.write(&mut ip).expect("test header fits");
    build(&ip, files, &[])
}

/// A plain Track for callers that want to wrap an image themselves.
pub fn data_track_entry(sectors: u32) -> Track {
    Track {
        number: 1,
        kind: TrackKind::Mode1,
        sector_size: SECTOR as u16,
        gap_start: LEAD_IN,
        stored_start: LEAD_IN,
        start: LEAD_IN,
        end: LEAD_IN + sectors,
        file: 0,
        file_offset: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{TrackKind, ip, iso9660};
    use super::*;

    fn header() -> ip::IpHeader {
        ip::IpHeader {
            maker: "PEACH".into(),
            product: "PEACH-0001".into(),
            version: "V1.000".into(),
            date: "20261018".into(),
            device: "CD-1/1".into(),
            areas: "JTUE".into(),
            peripherals: "J".into(),
            title: "TEST".into(),
            ip_size: 0x100,
            master_stack: 0,
            slave_stack: 0,
            first_read_addr: 0x0600_4000,
            first_read_size: 0,
        }
    }

    #[test]
    fn header_files_and_audio_read_back() {
        let mut d = {
            let mut ip = vec![0u8; ip::HEADER];
            header().write(&mut ip).unwrap();
            build(&ip, &[("0.BIN;1", vec![0x5A; 3000]), ("DIR\\B.BIN;1", vec![1; 10])], &[vec![0x11; 4 * SECTOR]])
        };
        assert_eq!(ip::read_header(&mut d).unwrap(), header());
        let f = iso9660::find(&mut d, "0.BIN").unwrap();
        assert_eq!(iso9660::read(&mut d, &f).unwrap(), vec![0x5A; 3000]);
        assert_eq!(f.lba, LEAD_IN + 20, "the first file follows the PVD, terminator and two directories");
        assert_eq!(d.tracks.len(), 2);
        let a = d.tracks[1].clone();
        assert_eq!((a.kind, a.start - a.stored_start, a.end - a.start), (TrackKind::Audio, 150, 4));
        let mut raw = [0u8; SECTOR];
        d.read_raw(a.start, &mut raw).unwrap();
        assert_eq!(raw, [0x11; SECTOR]);
    }
}
