//! SH2_CHECK (M6): every one of our programs runs on two machines, the reference stepping one
//! instruction per scheduler turn and the fast engine (`Saturn::run_cpu`), and the two must
//! show the same registers and cycles at every one of the fast engine's run exits, fire the same
//! events at the same times in the same order, and show the same pictures and save states every
//! frame (`peach_test::engine_check`). CI sets SH2_CHECK=1; without it the test is skipped. The
//! titles take the same check through `peach-test --engine-check` (PROGRESS, M6).

use std::path::PathBuf;

#[test]
fn every_program_runs_the_same_on_both_engines() {
    if std::env::var("SH2_CHECK").as_deref() != Ok("1") {
        eprintln!("SH2_CHECK unset: skipped");
        return;
    }
    let mut cues: Vec<PathBuf> = std::fs::read_dir(peach_test::own_roms()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "cue")).collect();
    cues.sort();
    assert!(cues.len() >= 16, "our programs: {}", cues.len());
    // two machines and a whole save state compared every frame: shorter in debug
    let frames = if cfg!(debug_assertions) { 120 } else { 600 };
    for cue in &cues {
        match peach_test::engine_check(cue, frames, 1, &[]).unwrap() {
            Ok(c) => assert!(c.frames == frames && c.points > 0 && c.events > 0, "{}: {} frames, {} exits, {} events", cue.display(), c.frames, c.points, c.events),
            Err(why) => panic!("{}: {why}", cue.display()),
        }
    }
}
