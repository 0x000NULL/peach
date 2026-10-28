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
/// (past the Treasure and ESP logos), and frame 1140 shows the title: 704 x 448 in
/// double-density interlace, the frame the last two fields woven (the ship art panel on the
/// left over all 448 lines, the logo, PRESS START BUTTON), under both schedules. The golden was
/// pinned after the contact-sheet review (2026-10-20, at frame 2400); since the
/// R6 + 14h choice (2026-10-28) no room warning holds it back, so the same picture is pinned at
/// 1140 (the sheet review, 2026-10-28; 2400 is now its intro). Slow in debug.
#[test]
fn radiant_silvergun_title() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Radiant Silvergun (Japan)";
    for sync in [peach_core::Sync::Slices(64), peach_core::Sync::Exact] {
        let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
        s.sync = sync;
        for _ in 0..1140 {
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
        assert_eq!(format!("{hash:016x}"), "a66673a14b42097c", "RS's title changed under {sync:?}: new contact sheet");
    }
}

/// Panzer Dragoon II Zwei (USA) and Panzer Dragoon Saga (USA) (Disc 1), given room by +0Ch's
/// R6 + 14h (a choice, `bup::FREE_BLOCKS_AT`), go past their save warnings and stop
/// at 0600026Ch on a one-colour black picture. No picture golden while they are black (the
/// decision, 2026-10-28, as with VF2; PDZ2's M3 attract golden, f360 2d94c593a1d916a4, is
/// retired by that choice): these tripwires pin the behaviour instead. Title runs: slow in debug.
#[test]
fn panzer_dragoon_ii_zwei_reaches_0600026c() {
    // its save point: +0Ch for devices 0 and 1 (R6 + 14h non-zero), +10h writes PANDRA_ZWEI, +20h
    let want = [(0x28, 0x0600_7F60), (0x0C, 0), (0x1C, 0), (0x0C, 1), (0x1C, 1), (0x1C, 0), (0x10, 0), (0x20, 0)];
    reaches_0600026c("Panzer Dragoon II Zwei (USA)", &want, Some("PANDRA_ZWEI"), STALL_PDZ2);
}

#[test]
fn panzer_dragoon_saga_reaches_0600026c() {
    let want = [(0x0C, 2), (0x0C, 0), (0x1C, 0), (0x1C, 0), (0x0C, 0), (0x0C, 1), (0x0C, 0), (0x1C, 0), (0x1C, 0), (0x0C, 0)];
    reaches_0600026c("Panzer Dragoon Saga (USA) (Disc 1)", &want, None, STALL_PDS1);
}

/// The frames at which the two titles first call 0600026Ch.
const STALL_PDZ2: u32 = 183;
const STALL_PDS1: u32 = 296;

/// The tripwire for a stall with no picture to pin (2026-10-28): `dir`'s disc, run
/// with no input under both schedules, makes exactly the backup library calls `want` (entry
/// offset, R4), writes `written` if given, and first calls the unidentified service 0600026Ch
/// (HLE-BIOS.md) at frame `at`. Whatever changes the path (0600026Ch answered, the backup model)
/// fails it and asks for a new contact sheet.
fn reaches_0600026c(dir: &str, want: &[(u32, u32)], written: Option<&str>, at: u32) {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    for sync in [peach_core::Sync::Slices(64), peach_core::Sync::Exact] {
        let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
        s.sync = sync;
        let stalled = |s: &peach_core::Saturn| s.log.iter().any(|l| l.contains("unknown BIOS service 0600026C"));
        while !stalled(&s) && s.frame() < 1200 {
            s.run_frame();
        }
        assert!(stalled(&s), "{dir}: no 0600026Ch by frame 1200 under {sync:?}: new contact sheet");
        let calls: Vec<(u32, u32)> = s
            .log
            .iter()
            .filter_map(|l| {
                let (_, rest) = l.split_once("BUP entry +")?;
                let offset = u32::from_str_radix(rest.get(..2)?, 16).ok()?;
                let r4 = u32::from_str_radix(rest.split_once("(r4 ")?.1.get(..8)?, 16).ok()?;
                Some((offset, r4))
            })
            .collect();
        eprintln!("{dir} under {sync:?}: 0600026Ch at frame {}, calls {calls:X?}", s.frame());
        assert_eq!(calls, want, "{dir}'s backup calls changed under {sync:?}: new contact sheet");
        if let Some(name) = written {
            assert!(s.log.iter().any(|l| l.contains(&format!("BUP file \"{name}\": write, result 0"))), "{dir}: {name} not written");
        }
        assert_eq!(s.frame() as u32, at, "{dir} reached 0600026Ch at another frame under {sync:?}: new contact sheet");
    }
}

/// Daytona USA (USA), run with no input, stops on its own backup-memory warning (blue text; it
/// never calls +0Ch without the start call's device flag) and holds it to frame 1800 at least; the
/// first stable frame, 348, is pinned under both schedules as a regression golden (the
/// backup-RAM-unavailable path, COMPAT). Pinned after the contact-sheet review
/// (2026-10-28), kept under the R6 + 14h choice. Slow in debug.
#[test]
fn daytona_usa_save_warning() {
    pinned_under_both_schedules("Daytona USA (USA)", 348, "6768bdd94ff0de26");
}

/// X-Men vs. Street Fighter (Japan) (3M), given room by +0Ch's R6 + 14h (a
/// choice), skips its warning, plays an effect and shows NOW LOADING from frame 956 to 1800 at
/// least (its parked MMPACK stall). Frame 956 is pinned under both schedules (the
/// sheet review, 2026-10-28; was its warning, f420 19e155d252372b54). Slow in debug.
#[test]
fn x_men_vs_street_fighter_loading() {
    pinned_under_both_schedules("X-Men vs. Street Fighter (Japan) (3M)", 956, "5c32489d39c1dcb2");
}

/// Runs `dir`'s disc with no input for `frames` frames under slices of 64 and under the exact
/// reference schedule, and checks the picture's hash after each.
fn pinned_under_both_schedules(dir: &str, frames: u32, golden: &str) {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    for sync in [peach_core::Sync::Slices(64), peach_core::Sync::Exact] {
        let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
        s.sync = sync;
        for _ in 0..frames {
            s.run_frame();
        }
        let pic = s.picture();
        let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
        assert_eq!(format!("{hash:016x}"), golden, "{dir}'s frame {frames} changed under {sync:?}: new contact sheet");
    }
}

/// A save state taken in the middle of a CD read carries on exactly as the unbroken run: Guardian
/// Heroes (USA) is stopped at the first frame where the drive is reading a data track with sectors
/// in flight (buffered in a partition or in the data transfer), saved, run on 300 frames, and the
/// state loaded into a freshly opened machine runs the same 300: the same pictures, work RAM
/// (both halves), backup RAM and CD block every frame, and the same state bytes after.
#[test]
fn guardian_heroes_state_round_trips_mid_read() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Guardian Heroes (USA)";
    let cue = roms.join(dir).join(format!("{dir}.cue"));
    let mut a = peach_test::open(&cue).unwrap();
    let reading = |s: &peach_core::Saturn| {
        let cd = &s.bus.cd;
        let data_track = cd.disc.as_ref().and_then(|d| d.track_at(cd.drive.fad)).is_some_and(|t| t.kind != peach_core::disc::TrackKind::Audio);
        cd.drive.status == peach_core::cdb::regs::status::PLAY
            && data_track
            && (cd.parts.iter().any(|p| !p.is_empty()) || !cd.data.is_empty())
    };
    while !reading(&a) {
        assert!(a.frame() < 3000, "no frame mid-read by 3000");
        a.run_frame();
    }
    let at = a.frame();
    let cd = &a.bus.cd;
    eprintln!(
        "mid-read at frame {at}: FAD {:X}, {} sectors buffered, {} words in transfer",
        cd.drive.fad,
        cd.parts.iter().map(|p| p.len()).sum::<usize>(),
        cd.data.len()
    );
    let state = a.save_state();
    let mut b = peach_test::open(&cue).unwrap();
    b.load_state(&state).unwrap();
    assert_eq!(b.frame(), at);
    let look = |s: &peach_core::Saturn| {
        let p = s.picture();
        let h = |m: &[u8]| peach_test::frame_hash(0, 0, m);
        (peach_test::frame_hash(p.width, p.height, &p.rgba), h(&s.bus.wram_l), h(&s.bus.wram_h), h(&s.bus.backup), s.bus.cd.drive.fad)
    };
    for f in 0..300 {
        a.run_frame();
        b.run_frame();
        assert_eq!(look(&a), look(&b), "frame {} ({f} after the load)", at as u32 + f + 1);
    }
    assert!(a.save_state() == b.save_state(), "the states differ 300 frames after the load");
}

/// Guardian Heroes (USA) plays into stage 1: Start held 10 frames at 8800, 9100, 9400, 9700 and
/// 10000 (the title, STORY MODE, Player Select with Han, STAGE-01), then C (its attack and
/// dialogue button) held 10 frames every 90 from 10500, through the opening dialogue. Frame 14500
/// is gameplay in the burning inn: the HUD, three enemies, fire (the gh-play probe's path). The
/// golden was pinned after the sheet review (2026-10-20). A title run: slow in debug.
#[test]
fn guardian_heroes_stage_one() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Guardian Heroes (USA)";
    let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
    for _ in 0..14500 {
        let f = s.frame() as u32 + 1;
        let start = [8800, 9100, 9400, 9700, 10000].iter().any(|&t| (t..t + 10).contains(&f));
        let c = f >= 10500 && (f - 10500) % 90 < 10;
        if s.bus.smpc.pads[0].is_some() {
            use peach_core::smpc::pad;
            s.bus.smpc.pads[0] = Some(if start { pad::START } else { 0 } | if c { pad::C } else { 0 });
        }
        s.run_frame();
    }
    let pic = s.picture();
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    assert_eq!(format!("{hash:016x}"), "363300aed2955ff1", "GH's stage 1 changed: new contact sheet");
}
