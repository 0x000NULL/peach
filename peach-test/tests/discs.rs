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

/// Panzer Dragoon II Zwei (USA), Start held at frames 700-719, reaches its title by frame 960 (the
/// logo over the stone, the copyright line) once the priority change returns with the masks it had
/// before its all-masked section (`bios::service::PRIORITY_CHANGE`, the ruling
/// 2026-10-28; it was a tripwire on the stall at 0600026Ch). Pinned at f960 under both schedules
/// after the sheet review (2026-10-28). Its menu and intro-card text is the disc's own art, verified
/// byte-exact and rendered per ST-058 (COMPAT; believed to be the title's script). Slow in debug.
#[test]
fn panzer_dragoon_ii_zwei_title() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Panzer Dragoon II Zwei (USA)";
    for sync in [peach_core::Sync::Slices(64), peach_core::Sync::Exact] {
        let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
        s.sync = sync;
        for _ in 0..960 {
            let next = s.frame() as u32 + 1;
            if s.bus.smpc.pads[0].is_some() {
                s.bus.smpc.pads[0] = Some(if (700..720).contains(&next) { peach_core::smpc::pad::START } else { 0 });
            }
            s.run_frame();
        }
        let pic = s.picture();
        let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
        assert_eq!(format!("{hash:016x}"), "5a9b5ff30217738a", "PDZ2's title changed under {sync:?}: new contact sheet");
    }
}

/// Panzer Dragoon Saga (USA) (Disc 1), with no input, calls the priority change right after its own
/// all-masked 06000340h (BFFFh), so its masks come back (`bios::service::PRIORITY_CHANGE`); its
/// V-blank-in function then runs again and the flag its main loop polls (0604BC84h) cycles. The
/// picture stays black (group A's next stall, PROGRESS), so this pins the behaviour, not a black
/// hash (2026-10-28; it was a tripwire on the stall at 0600026Ch). Slow in debug.
#[test]
fn panzer_dragoon_saga_resumes_after_the_priority_change() {
    let Some(roms) = peach_test::roms_dir() else {
        eprintln!("PEACH_ROMS unset: skipped");
        return;
    };
    let dir = "Panzer Dragoon Saga (USA) (Disc 1)";
    for sync in [peach_core::Sync::Slices(64), peach_core::Sync::Exact] {
        let mut s = peach_test::open(&roms.join(dir).join(format!("{dir}.cue"))).unwrap();
        s.sync = sync;
        let restored = |s: &peach_core::Saturn| s.log.iter().any(|l| l.contains("priority change restores"));
        while !restored(&s) && s.frame() < 1200 {
            s.run_frame();
        }
        assert!(restored(&s), "{dir}: no restoring priority change by frame 1200 under {sync:?}");
        let at = s.frame();
        assert_eq!(at, PDS1_RESTORE, "{dir} restored at another frame under {sync:?}: new contact sheet");
        let vblank_in = s.dispatched[0x40];
        let flag = |s: &peach_core::Saturn| s.bus.wram_h[0x4_BC84..0x4_BC88].to_vec();
        let (mut last, mut changes) = (flag(&s), 0);
        while s.frame() < at + PDS1_FRAMES {
            s.run_frame();
            let now = flag(&s);
            changes += (now != last) as u32;
            last = now;
        }
        let runs = s.dispatched[0x40] - vblank_in;
        eprintln!("{dir} under {sync:?}: restored at frame {at}; V-blank-in ran {runs} times and the flag changed {changes} times in {PDS1_FRAMES} frames");
        assert_eq!((runs, changes), (PDS1_RUNS, PDS1_CHANGES), "{dir}'s resumption changed under {sync:?}: new contact sheet");
    }
}

/// PDS1's tripwire (measured 2026-10-28, the same under both schedules): the restoring call's
/// frame, the frames watched after it, V-blank-in's runs and the flag's changes in them. Any change
/// (the next stall fixed, or a regression) fails it and asks for a new contact sheet.
const PDS1_RESTORE: u64 = 296;
const PDS1_FRAMES: u64 = 600;
const PDS1_RUNS: u64 = 21;
const PDS1_CHANGES: u32 = 5;

/// Daytona USA (USA), run with no input: with the start call's device 0 present (bup::DEVICE_PRESENT,
/// a choice, 2026-10-29) it finds room (+0Ch), writes `DAYTONA__00` and shows its
/// title, PRESS START BUTTON, from frame 526 (black from 136; the same picture under both schedules
/// on every frame to 1800). Frame 600 is pinned under both schedules (the sheet
/// review, 2026-10-29; was its save warning, f348 6768bdd94ff0de26, 2026-10-28). Slow in debug.
#[test]
fn daytona_usa_title() {
    pinned_under_both_schedules("Daytona USA (USA)", 600, "de063f9f610c3ca5");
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
