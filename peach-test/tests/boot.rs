//! The M1 gate: our programs boot through the HLE BIOS and pass, under both schedules, with the
//! same results; and a schedule run twice gives the same trace (docs/M1-SYNC.md).

use peach_core::{Saturn, Sync};
use std::path::PathBuf;

fn disc(name: &str) -> PathBuf {
    peach_test::own_roms().join(format!("{name}.cue"))
}

fn boot(name: &str, sync: Sync) -> Saturn {
    let mut s = peach_test::open(&disc(name)).unwrap();
    s.sync = sync;
    s
}

/// Runs until the program reports PASS/FAIL (or `frames` pass), returning the machine.
fn run_to_done(name: &str, sync: Sync, frames: u32) -> Saturn {
    let mut s = boot(name, sync);
    for _ in 0..frames {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    s
}

fn assert_pass(s: &Saturn, name: &str) {
    let tty = s.tty().unwrap_or_else(|| panic!("{name}: no TTY written; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{name}: {}\nlog: {:?}", tty.text, s.log);
}

#[test]
fn hello_reaches_main_and_beats() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let mut s = run_to_done("hello", sync, 10);
        assert_pass(&s, "hello");
        let t = s.tty().unwrap();
        assert_eq!(t.text, "hello from peach\n");
        let before = t.heartbeat;
        s.run_frame();
        assert!(s.tty().unwrap().heartbeat > before, "the main loop runs");
    }
}

#[test]
fn cputest_passes() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("cputest", sync, 30);
        assert_pass(&s, "cputest");
    }
}

#[test]
fn scutest_passes_under_both_schedules_alike() {
    let exact = run_to_done("scutest", Sync::Exact, 120);
    assert_pass(&exact, "scutest exact");
    let sliced = run_to_done("scutest", Sync::Slices(64), 120);
    assert_pass(&sliced, "scutest sliced");
    assert_eq!(sliced.cpu[0].r, exact.cpu[0].r);
    assert_eq!(sliced.frame(), exact.frame());
}

#[test]
fn dsptest_passes() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("dsptest", sync, 20);
        assert_pass(&s, "dsptest");
    }
}

#[test]
fn dualcpu_passes_and_both_schedules_agree() {
    let exact = run_to_done("dualcpu", Sync::Exact, 60);
    assert_pass(&exact, "dualcpu exact");
    assert!(exact.log.iter().any(|l| l.starts_with("slave: boot")), "the slave was started: {:?}", exact.log);
    for slice in [16, 64, 1000] {
        let sliced = run_to_done("dualcpu", Sync::Slices(slice), 60);
        assert_pass(&sliced, "dualcpu sliced");
        // the same text (it prints the master's spin count), the same shared words, the same
        // registers on both CPUs
        assert_eq!(sliced.tty().unwrap().text, exact.tty().unwrap().text, "slice {slice}");
        let shared = |s: &Saturn| s.bus.wram_h[0x90000..0x9001C].to_vec();
        assert_eq!(shared(&sliced), shared(&exact), "slice {slice}");
        for c in 0..2 {
            assert_eq!(sliced.cpu[c].r, exact.cpu[c].r, "slice {slice} cpu {c} registers");
            assert_eq!(sliced.cpu[c].pc, exact.cpu[c].pc, "slice {slice} cpu {c} pc");
        }
    }
}

#[test]
fn a_schedule_run_twice_gives_the_same_trace() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let trace = || {
            let mut s = boot("dualcpu", sync);
            s.trace = Some(0xCBF2_9CE4_8422_2325);
            for _ in 0..20 {
                s.run_frame();
            }
            (s.trace.unwrap(), s.instructions())
        };
        let (a, b) = (trace(), trace());
        assert_eq!(a, b, "{sync:?}");
        assert!(a.1[1] > 0, "the slave ran");
    }
}
