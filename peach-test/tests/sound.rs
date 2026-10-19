//! The sound side: sndtest (tests/roms/sndtest) runs its 68000 program, which checks the SCSP's
//! DMA, timer A and interrupts and plays nine sections, each announced to the SH-2 with a sound
//! request. Both schedules give the same program text and the same audio, sample for sample
//! (docs/M1-SYNC.md "As built: the sound side"); the sections are measured here.

use peach_core::{Saturn, Sync};

/// The audio golden, pinned after the listening pass on the FLAC (approved 2026-10-18;
/// docs/SCSP.md).
const SNDTEST_PCM: Option<u64> = Some(0x0a2ec8d0349aaa03);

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
    eprintln!("sndtest: {} samples, xxh3 {hash:016x}", r.pcm.len());
    if let Some(want) = SNDTEST_PCM {
        assert_eq!(hash, want, "the sndtest audio golden");
    }
}
