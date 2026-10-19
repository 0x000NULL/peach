//! Save states (peach-core/src/state.rs): a state taken mid-run and loaded into a freshly booted
//! machine carries on exactly as the original does (the same pictures, text, audio, registers,
//! and the same state bytes afterwards), under both schedules and with or without the render
//! worker; a state for another game, version or a damaged one is refused and changes nothing.

use peach_core::state::StateError;
use peach_core::{Saturn, Sync};

fn boot(name: &str, sync: Sync, worker: bool) -> Saturn {
    let mut s = peach_test::open(&peach_test::own_roms().join(format!("{name}.cue"))).unwrap();
    s.sync = sync;
    if !worker {
        s.without_worker();
    }
    s
}

/// What a run shows from outside, frame by frame.
#[derive(Debug, PartialEq)]
struct Trace {
    pictures: Vec<u64>,
    audio: Vec<[i16; 2]>,
    tty: Option<String>,
    regs: [[u32; 16]; 2],
    pcs: [u32; 2],
}

fn run(s: &mut Saturn, frames: u32) -> Trace {
    let (mut pictures, mut audio) = (Vec::new(), Vec::new());
    for _ in 0..frames {
        s.run_frame();
        let p = s.picture();
        pictures.push(peach_test::frame_hash(p.width, p.height, &p.rgba));
        audio.extend(s.drain_audio());
    }
    Trace { pictures, audio, tty: s.tty().map(|t| t.text), regs: [s.cpu[0].r, s.cpu[1].r], pcs: [s.cpu[0].pc, s.cpu[1].pc] }
}

/// Runs `before` frames, saves, runs `after` more; then loads the state into a new machine
/// (with the worker as `worker_b`) and runs `after` frames there: both must agree.
fn round_trip(name: &str, sync: Sync, before: u32, after: u32, worker_b: bool) {
    let mut a = boot(name, sync, true);
    run(&mut a, before);
    a.drain_audio();
    let state = a.save_state();
    let ta = run(&mut a, after);
    let mut b = boot(name, sync, worker_b);
    b.load_state(&state).unwrap_or_else(|e| panic!("{name}: {e}"));
    let tb = run(&mut b, after);
    assert_eq!(ta, tb, "{name} {sync:?}: the loaded machine went its own way");
    assert!(a.save_state() == b.save_state(), "{name} {sync:?}: the states differ after {after} frames");
}

#[test]
fn states_round_trip_under_both_schedules() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        // the slave mid-spin, the SCU's timers and DMA, the screen mid-program
        round_trip("dualcpu", sync, 8, 20, true);
        round_trip("scutest", sync, 20, 30, true);
        // the sound side mid-section, the 68000 running
        round_trip("sndtest", sync, 150, 60, true);
    }
    // the renderers: VDP1's framebuffers, VDP2 with rotation and per-line changes
    for name in ["vdp1test", "spritetest", "rastertest", "rotatetest", "vdp2zoom"] {
        round_trip(name, Sync::Slices(64), 6, 6, true);
    }
}

#[test]
fn a_state_does_not_depend_on_the_render_worker() {
    round_trip("rastertest", Sync::Slices(64), 5, 8, false);
    round_trip("vdp2fx", Sync::Slices(64), 5, 8, false);
}

#[test]
fn bad_states_are_refused_and_change_nothing() {
    let mut hello = boot("hello", Sync::Slices(64), true);
    run(&mut hello, 3);
    let other = hello.save_state();

    let mut s = boot("dualcpu", Sync::Slices(64), true);
    run(&mut s, 5);
    let before = s.save_state();
    // another game (our discs differ in their product numbers)
    assert!(matches!(s.load_state(&other), Err(StateError::OtherGame(_))));
    // not a state, another version, cut short, a damaged section
    assert_eq!(s.load_state(b"hello"), Err(StateError::NotAState));
    let mut v = before.clone();
    v[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert_eq!(s.load_state(&v), Err(StateError::Version(99)));
    assert!(s.load_state(&before[..before.len() - 10]).is_err());
    let mut d = before.clone();
    let at = 8 + 4 + peach_core::state::GAME_ID + 4; // the first section's length
    d[at..at + 4].copy_from_slice(&3u32.to_le_bytes());
    assert!(s.load_state(&d).is_err());
    assert!(s.save_state() == before, "a refused state changed the machine");
    // and the machine still runs on as before
    let mut t = boot("dualcpu", Sync::Slices(64), true);
    run(&mut t, 5);
    assert_eq!(run(&mut s, 10), run(&mut t, 10));
}
