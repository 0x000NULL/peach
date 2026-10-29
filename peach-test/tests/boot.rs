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

/// The dispatcher's observed contract (HLE-BIOS.md): a SYS_SETSINT function returns by RTS with
/// the interrupted registers kept, and 06000304h's answer for an interrupt with no function runs
/// as one when it is set back.
#[test]
fn disptest_passes_under_both_schedules() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("disptest", sync, 120);
        assert_pass(&s, "disptest");
        assert!(s.log.iter().all(|l| !l.contains("unhandled")), "{:?}", s.log);
    }
}

/// The boot's on-chip vectors (HLE-BIOS.md): VCRC 6465h and VCRWDT 6800h on both CPUs, and an
/// FRT compare-match and a WDT interval interrupt taken at 65h and 68h with only their level and
/// enable bits written.
#[test]
fn vcrtest_passes_under_both_schedules() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("vcrtest", sync, 120);
        assert_pass(&s, "vcrtest");
        assert!(s.log.iter().all(|l| !l.contains("unhandled")), "{:?}", s.log);
    }
}

/// paltest's disc lists area E only, so it runs on a PAL machine (`Tv::for_areas`): the PAL flag,
/// 313 lines, the 256-line mode and the PAL clocks against the RTC, in 320 and 352 modes.
#[test]
fn paltest_passes_under_both_schedules() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("paltest", sync, 1500);
        assert_eq!(s.tv(), peach_core::Tv::Pal);
        assert_pass(&s, "paltest");
    }
    // every other own program lists JTUE: NTSC, as before
    assert_eq!(boot("hello", Sync::Slices(64)).tv(), peach_core::Tv::Ntsc);
}

/// The backup library's start call leaves device 0 present (bup::DEVICE_PRESENT), and +0Ch's
/// free bytes and blocks for an empty store.
#[test]
fn buptest_passes_under_both_schedules() {
    for sync in [Sync::Exact, Sync::Slices(64)] {
        let s = run_to_done("buptest", sync, 60);
        assert_pass(&s, "buptest");
    }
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

/// `--trace-insns` is never a register stream (CLEAN-ROOM, 2026-10-28): without opcodes (a
/// title's trace) every step keeps its PC, and the registers only at a trap or service boundary,
/// a step in Peach's ROM or the first one back out of it. With opcodes (our programs only) every
/// step keeps them. Our programs set their own vectors and call no service, so hello's master is
/// sent through the service page as a title calls it: 06000344h with R4 = FFFFFFFFh, R5 = 0 (the
/// SCU mask ANDed with all ones: no change), returning to where it was.
#[test]
fn instruction_trace_keeps_registers_only_at_boundaries() {
    let rom = |pc: u32| pc & 0x07FF_FFFF < 0x0010_0000;
    for opcodes in [false, true] {
        let mut s = boot("hello", Sync::Exact);
        s.insn_limit = 1 << 24;
        s.insns = Some(Default::default());
        s.insn_opcodes = opcodes;
        for f in 0..10 {
            if f % 3 == 2 {
                let slot = (peach_core::bios::service::SCU_MASK_CHANGE & 0xF_FFFF) as usize;
                let entry = u32::from_be_bytes(s.bus.wram_h[slot..slot + 4].try_into().unwrap());
                let cpu = &mut s.cpu[0];
                (cpu.r[4], cpu.r[5], cpu.pr, cpu.pc) = (0xFFFF_FFFF, 0, cpu.pc, entry);
            }
            s.run_frame();
        }
        let v = s.insns.as_ref().unwrap();
        let mut was_rom = [false; 2];
        let (mut with, mut without, mut in_rom) = (0, 0, 0);
        for i in v.iter() {
            let c = i.cpu as usize;
            let boundary = rom(i.pc) || was_rom[c];
            was_rom[c] = rom(i.pc);
            in_rom += rom(i.pc) as u32;
            if i.regs.is_some() {
                with += 1;
                assert!(opcodes || boundary, "registers away from a boundary at {:08X}", i.pc);
            } else {
                without += 1;
                assert!(!opcodes && !boundary, "no registers at {:08X}", i.pc);
            }
        }
        assert!(in_rom >= 3, "the service calls were not traced ({in_rom} steps in the ROM)");
        if opcodes {
            assert_eq!(without, 0);
        } else {
            assert!(with > 0 && without > with, "with {with}, without {without}");
        }
    }
}

/// `--trace-io`'s summary (peach_core::io_trace) on our own program: scutest polls VDP2's TVSTAT
/// and drives the SCU, so the summary shows TVSTAT's reads with the PCs of its code in work RAM,
/// the SCU's accesses and the master's PCs, and no memory addresses.
#[test]
fn the_io_summary_counts_device_registers_with_pc_labels() {
    use peach_core::io_trace::{Device, IoTrace};
    let mut s = boot("scutest", Sync::Exact);
    s.bus.io_trace = Some(Box::new(IoTrace { on: true, ..Default::default() }));
    for _ in 0..120 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    assert_pass(&s, "scutest with the io summary");
    let t = s.bus.io_trace.as_ref().unwrap();
    let tvstat = &t.regs[&(0x05F8_0004, 2)];
    assert!(tvstat.reads > 0, "TVSTAT read");
    assert!(tvstat.read_pcs.keys().all(|(c, pc)| *c == 0 && pc >> 20 == 0x060), "labels are the master's PCs in work RAM: {:X?}", tvstat.read_pcs);
    assert!(t.regs.keys().any(|(a, _)| Device::of(*a) == Some(Device::Scu)), "the SCU's registers");
    assert!(t.regs.keys().all(|(a, _)| Device::of(*a).is_some()), "no memory addresses");
    assert!(t.pcs[0].values().sum::<u64>() > 1000, "the master's PCs counted");
    let lines = t.summary(usize::MAX, 3);
    assert!(lines.iter().any(|l| l.starts_with("io Vdp2 05F80004.2 reads ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("pcs cpu0 steps")));
}
