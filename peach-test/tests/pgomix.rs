//! `pgomix` (M6): the PGO workload (see the program's header comment). It must report PASS by
//! frame 300 (both CPUs, both DMA levels, V-blank and the 68000 counted) and keep running; its
//! picture at frame 400 is the golden, pinned after the contact-sheet review.
//! PEACH_PGOMIX_PNG=<dir> writes the frame for the sheet.

#[test]
fn the_pgo_workload_passes_and_keeps_running() {
    let disc = peach_test::own_roms().join("pgomix.cue");
    let mut s = peach_test::open(&disc).unwrap();
    let mut frames = 0;
    for _ in 0..330 {
        s.run_frame();
        frames += 1;
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    let beat = tty.heartbeat;
    while frames < 400 {
        s.run_frame();
        frames += 1;
    }
    assert!(s.tty().unwrap().heartbeat > beat + 50, "the workload keeps running after PASS");
    let p = s.picture();
    if let Ok(dir) = std::env::var("PEACH_PGOMIX_PNG") {
        peach_test::write_png(std::path::Path::new(&dir).join("pgomix.png").as_path(), p.width, p.height, &p.rgba).unwrap();
    }
    let hash = peach_test::frame_hash(p.width, p.height, &p.rgba);
    eprintln!("pgomix: xxh3 {hash:016x}");
    if let Some(want) = GOLDEN {
        assert_eq!(format!("{hash:016x}"), want, "pgomix's picture changed: new contact sheet");
    }
}

/// Pinned after the contact-sheet review (approved 2026-10-21).
const GOLDEN: Option<&str> = Some("fe26865ca53df1af");
