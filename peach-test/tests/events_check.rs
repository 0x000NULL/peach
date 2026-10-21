//! The event schedule's A/B check (M6): every one of our programs runs on two machines, one with
//! the full event pass after every instruction and one gated (`Saturn::events`), and the two
//! must fire the same events at the same times in the same order, and show the same pictures
//! and the same save states every frame (`peach_test::events_check`). The titles take the same
//! check through `peach-test --events-check` (PROGRESS, M6).

use std::path::PathBuf;

#[test]
fn every_program_fires_the_same_events_gated() {
    let mut cues: Vec<PathBuf> = std::fs::read_dir(peach_test::own_roms()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "cue")).collect();
    cues.sort();
    assert!(cues.len() >= 16, "our programs: {}", cues.len());
    // two machines and a whole save state compared every frame: shorter in debug
    let frames = if cfg!(debug_assertions) { 120 } else { 600 };
    for cue in &cues {
        let r = peach_test::events_check(cue, frames, 1, &[]).unwrap();
        match r {
            Ok(c) => assert!(c.frames == frames && c.events > 0, "{}: {} frames, {} events", cue.display(), c.frames, c.events),
            Err(why) => panic!("{}: {why}", cue.display()),
        }
    }
}
