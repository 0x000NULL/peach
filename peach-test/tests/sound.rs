//! The sound side: sndtest (tests/roms/sndtest) runs its 68000 program, which checks the SCSP's
//! DMA, timer A and interrupts and plays nine sections, each announced to the SH-2 with a sound
//! request. Both schedules give the same program text and the same audio, sample for sample
//! (docs/M1-SYNC.md "As built: the sound side"); the sections are measured here.

use peach_core::{Saturn, Sync};

/// The audio goldens, pinned after the listening passes on the FLACs (docs/SCSP.md): sndtest
/// approved 2026-10-18 and again 2026-10-21 after the timer fix (p.94) and the 16-bit download
/// (p.19) moved it from 0a2ec8d0349aaa03; sndtest2 approved 2026-10-21.
const SNDTEST_PCM: Option<u64> = Some(0x5bd768b54d1c9f85);
const SNDTEST2_PCM: Option<u64> = Some(0x1298511ca9407b21);

/// Sound RAM's mailbox word `i` (tests/roms/sndtest/snd.h).
fn mbox(s: &Saturn, i: u32) -> u16 {
    s.bus.sound.side.scsp.ram16(0x7F000 + 2 * i)
}

struct Run {
    s: Saturn,
    pcm: Vec<[i16; 2]>,
    /// The section playing at the end of each frame, with the audio length then.
    marks: Vec<(u16, usize)>,
}

fn run(sync: Sync) -> Run {
    let mut s = peach_test::open(&peach_test::own_roms().join("sndtest.cue")).unwrap();
    s.sync = sync;
    let (mut pcm, mut marks) = (Vec::new(), Vec::new());
    for _ in 0..900 {
        s.run_frame();
        pcm.extend(s.drain_audio());
        marks.push((mbox(&s, 1), pcm.len()));
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    // a little more, for the silence after the last section
    for _ in 0..12 {
        s.run_frame();
        pcm.extend(s.drain_audio());
    }
    Run { s, pcm, marks }
}

/// The samples of section `n`, less a margin at each end for the attack and release.
fn section(r: &Run, n: u16) -> &[[i16; 2]] {
    let start = r.marks.iter().find(|m| m.0 == n).map(|m| m.1).unwrap();
    let end = r.marks.iter().find(|m| m.0 == n + 1).map(|m| m.1).unwrap();
    let margin = (end - start) / 8;
    &r.pcm[start + margin..end - margin]
}

/// The frequency of one channel from its rising zero crossings: cycles between the first and
/// the last crossing (so silence around a note doesn't count).
fn frequency(pcm: &[[i16; 2]], ch: usize) -> f64 {
    let x: Vec<usize> = pcm.windows(2).enumerate().filter(|(_, w)| w[0][ch] < 0 && w[1][ch] >= 0).map(|(i, _)| i).collect();
    assert!(x.len() > 2, "no tone");
    (x.len() - 1) as f64 * 44_100.0 / (x[x.len() - 1] - x[0]) as f64
}

fn energy(pcm: &[[i16; 2]], ch: usize) -> f64 {
    pcm.iter().map(|s| (s[ch] as f64).powi(2)).sum::<f64>() / pcm.len() as f64
}

#[test]
fn sndtest_passes_and_both_schedules_agree() {
    let exact = run(Sync::Exact);
    let tty = exact.s.tty().expect("sndtest wrote no TTY");
    assert_eq!(tty.status, 1, "{}\nlog: {:?}", tty.text, exact.s.log);
    let sliced = run(Sync::Slices(64));
    assert_eq!(sliced.s.tty().unwrap().text, tty.text);
    assert_eq!(sliced.s.frame(), exact.s.frame());
    assert_eq!(sliced.pcm.len(), exact.pcm.len());
    assert!(sliced.pcm == exact.pcm, "the schedules' audio differs");

    let r = &exact;
    // 1: 440 Hz, centred
    let s1 = section(r, 1);
    let f = frequency(s1, 0);
    assert!((f - 440.0).abs() < 440.0 * 0.02, "section 1 at {f:.1} Hz");
    let (l, rt) = (energy(s1, 0), energy(s1, 1));
    assert!(l > 1e6 && (l / rt - 1.0).abs() < 0.01, "section 1 balance {l} {rt}");
    // 2: left only, then right only
    let s2 = section(r, 2);
    let (a, b) = s2.split_at(s2.len() / 2);
    let (a, b) = (&a[..a.len() * 3 / 4], &b[b.len() / 4..]);
    assert!(energy(a, 1) < 1.0 && energy(a, 0) > 1e6, "section 2 starts left only");
    assert!(energy(b, 0) < 1.0 && energy(b, 1) > 1e6, "section 2 ends right only");
    // 3: the 8-bit triangle at 220 Hz
    let f = frequency(section(r, 3), 0);
    assert!((f - 220.0).abs() < 220.0 * 0.02, "section 3 at {f:.1} Hz");
    // 6: FM is louder in its harmonics than the plain sine: more zero crossings at MDL B
    let s6 = section(r, 6);
    assert!(frequency(&s6[s6.len() * 3 / 4..], 0) > 500.0, "FM adds partials");
    // after the last section: silence
    let last = r.marks.iter().find(|m| m.0 == 9).unwrap().1;
    assert!(r.pcm[last + 4410..].iter().all(|s| s[0].abs() < 4 && s[1].abs() < 4), "silence at the end");

    let hash = peach_test::pcm_hash(&r.pcm);
    let starts: Vec<String> = (1..=9).map(|n| format!("{n}@{:.2}s", r.marks.iter().find(|m| m.0 == n).unwrap().1 as f64 / 44_100.0)).collect();
    eprintln!("sndtest: {} samples, xxh3 {hash:016x}, sections {}", r.pcm.len(), starts.join(" "));
    if let Some(want) = SNDTEST_PCM {
        assert_eq!(hash, want, "the sndtest audio golden");
    }
}

/// sndtest2 (tests/roms/sndtest2): the 68000's register checks pass (KYONEX's latch, SBCTL and
/// SSCTL 2, MIXS at 100E80h, STWINH, write-only registers, MOBUF's interrupt, DGATE, CA, timers B
/// and C on SCILV's shared column), both schedules give the same text and audio, and its five
/// sections measure as they should: MVOL in steps of 3 (9 dB each, our curve), EGHOLD's note
/// louder at its start than the plain attack's, a square tremolo of 24 dB, a square vibrato of
/// ±494 cents. Audio golden SNDTEST2_PCM.
#[test]
fn sndtest2_passes_and_measures() {
    let run2 = |sync: Sync| {
        let mut s = peach_test::open(&peach_test::own_roms().join("sndtest2.cue")).unwrap();
        s.sync = sync;
        let (mut pcm, mut marks) = (Vec::new(), Vec::new());
        for _ in 0..1500 {
            s.run_frame();
            pcm.extend(s.drain_audio());
            marks.push((mbox(&s, 1), pcm.len()));
            if s.tty().is_some_and(|t| t.status != 0) {
                break;
            }
        }
        Run { s, pcm, marks }
    };
    let r = run2(Sync::Exact);
    let tty = r.s.tty().expect("sndtest2 wrote no TTY");
    eprintln!("sndtest2: fail {:04X}, timer B {}, timer C {}, CA {}, MIXS {:04X}", mbox(&r.s, 3), mbox(&r.s, 5), mbox(&r.s, 6), mbox(&r.s, 7), mbox(&r.s, 8));
    assert_eq!(tty.status, 1, "{}", tty.text);
    let sliced = run2(Sync::Slices(64));
    assert_eq!(sliced.s.tty().unwrap().text, tty.text);
    assert!(sliced.pcm == r.pcm, "the schedules' audio differs");
    let tail = |n: u16| {
        let start = r.marks.iter().find(|m| m.0 == n).map(|m| m.1).unwrap();
        let end = r.marks.iter().find(|m| m.0 == n + 1).map(|m| m.1).unwrap_or(r.pcm.len());
        &r.pcm[start..end]
    };
    let db = |a: f64, b: f64| 10.0 * (a / b).log10();
    // 1: five MVOL steps of 0.3 s (13248 samples); the middle half of each step
    let s1 = tail(1);
    let step = 13248;
    let e: Vec<f64> = (0..5).map(|k| energy(&s1[k * step + step / 4..k * step + 3 * step / 4], 0)).collect();
    for k in 1..5 {
        let d = db(e[k - 1], e[k]);
        assert!((d - 9.0).abs() < 0.5, "MVOL step {k}: {d:.2} dB");
    }
    // 2: the first 0.05 s of each note: EGHOLD's is at full level, the plain attack's not yet
    let s2 = tail(2);
    let half = s2.len() / 2;
    let (a, b) = (energy(&s2[..2205], 0), energy(&s2[half..half + 2205], 0));
    assert!(db(b, a) > 6.0, "EGHOLD at the start: {:.1} dB over the plain attack", db(b, a));
    // 3: the tremolo's loud and quiet halves (50 ms windows): about 24 dB apart
    let s3 = tail(3);
    // (past the first window, and short of the key-off and the two ticks of release after it)
    let w: Vec<f64> = s3[2205..s3.len() - 2 * 4416 - 2205].chunks(2205).map(|c| energy(c, 0)).collect();
    let (hi, lo) = (w.iter().cloned().fold(0.0, f64::max), w.iter().cloned().fold(f64::MAX, f64::min));
    assert!((db(hi, lo) - 24.0).abs() < 2.0, "tremolo depth {:.1} dB", db(hi, lo));
    // 4: the vibrato's two pitches (50 ms windows): 440 Hz up and down 494 cents
    let s4 = tail(4);
    let f: Vec<f64> = s4[2205..s4.len() - 2 * 4416 - 2205].chunks(2205).map(|c| frequency(c, 0)).collect();
    let (top, bottom) = (f.iter().cloned().fold(0.0, f64::max), f.iter().cloned().fold(f64::MAX, f64::min));
    let cents = 1200.0 * (top / bottom).log2();
    assert!((cents - 2.0 * 494.0).abs() < 40.0, "vibrato span {cents:.0} cents ({bottom:.1}-{top:.1} Hz)");
    // 5: silence
    assert!(tail(5)[4410..].iter().all(|s| s[0].abs() < 4 && s[1].abs() < 4), "silence at the end");
    let starts: Vec<String> = (1..=5).map(|n| format!("{n}@{:.2}s", r.marks.iter().find(|m| m.0 == n).unwrap().1 as f64 / 44_100.0)).collect();
    let hash = peach_test::pcm_hash(&r.pcm);
    eprintln!("sndtest2: {} samples, xxh3 {hash:016x}, sections {}", r.pcm.len(), starts.join(" "));
    if let Some(want) = SNDTEST2_PCM {
        assert_eq!(hash, want, "the sndtest2 audio golden");
    }
}
