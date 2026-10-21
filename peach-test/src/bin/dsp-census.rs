//! `dsp-census`: route B's census of the SCSP DSP's microword layout, exactly as pre-registered
//! in docs/CLEAN-ROOM.md ("The SCSP DSP's microword layout"): D1 the per-bit census, then R0, R1,
//! R2 and R5 over every placement of the fields they read, joined exhaustively with a packing
//! check, and D3's per-field verdict. Counts only; it never prints a step.
//!
//! usage: dsp-census <title>=<dump> [<title>=<dump> ...]   (dumps from peach-test --dump-dsp)
//!        dsp-census --synthetic <programs>                (the timing run: pseudo-random steps)
//! A title may be given several dumps (several fields); its distinct programs are counted once.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

/// The multi-bit fields no rule reads, which must still fit the bits a candidate leaves:
/// TRA 7, TWA 7, CRA 6, IWA 5, EWA 4, YSEL 2, SHFT 2 (Figure 5.1).
const OTHER_BLOCKS: [u32; 7] = [7, 7, 6, 5, 4, 2, 2];
/// IRA indexes MEMS (32) + MIXS (16) + EXTS (2).
const IRA_MAX: u64 = 49;
/// Above this many joins the tool stops before joining (never samples).
const JOIN_LIMIT: u64 = 2_000_000_000;

struct Program {
    steps: Vec<u64>,
    madrs: [u16; 32],
}

struct Title {
    name: String,
    programs: Vec<Program>,
}

impl Title {
    fn steps(&self) -> impl Iterator<Item = (u64, &[u16; 32])> {
        self.programs.iter().flat_map(|p| p.steps.iter().map(move |&s| (s, &p.madrs)))
    }
    fn count(&self) -> usize {
        self.programs.iter().map(|p| p.steps.len()).sum()
    }
}

fn field(step: u64, lo: u32, width: u32) -> u64 {
    step >> lo & ((1 << width) - 1)
}

fn mask(lo: u32, width: u32) -> u64 {
    ((1u64 << width) - 1) << lo
}

/// A dump: COEF at words 0-63, MADRS at 64-95, MPRO from word 128 (100800h), a step's four
/// words [63:48] first (Figure 4.6). Only the non-zero steps are kept.
fn parse(bytes: &[u8]) -> Result<(Vec<u64>, [u16; 32]), String> {
    if bytes.len() != 1280 {
        return Err(format!("a dump is 1280 bytes, not {}", bytes.len()));
    }
    let w = |i: usize| u16::from_be_bytes([bytes[2 * i], bytes[2 * i + 1]]);
    let mut madrs = [0; 32];
    for (i, m) in madrs.iter_mut().enumerate() {
        *m = w(64 + i);
    }
    let steps = (0..128)
        .map(|s| (0..4).fold(0u64, |a, k| a << 16 | w(128 + 4 * s + k) as u64))
        .filter(|&s| s != 0)
        .collect();
    Ok((steps, madrs))
}

/// Whether the 7 other blocks fit the free bits as contiguous ranges (gaps = maximal free runs).
fn packs(free: u64, memo: &mut HashMap<Vec<u32>, bool>) -> bool {
    let mut gaps = Vec::new();
    let mut run = 0;
    for b in 0..64 {
        if free >> b & 1 != 0 {
            run += 1;
        } else if run > 0 {
            gaps.push(run);
            run = 0;
        }
    }
    if run > 0 {
        gaps.push(run);
    }
    gaps.sort_unstable();
    if let Some(&r) = memo.get(&gaps) {
        return r;
    }
    // the blocks largest first, each tried once per distinct gap size
    fn fit(gaps: &mut Vec<u32>, blocks: &[u32]) -> bool {
        let Some((&b, rest)) = blocks.split_first() else { return true };
        let mut tried = BTreeSet::new();
        for i in 0..gaps.len() {
            if gaps[i] >= b && tried.insert(gaps[i]) {
                gaps[i] -= b;
                let ok = fit(gaps, rest);
                gaps[i] += b;
                if ok {
                    return true;
                }
            }
        }
        false
    }
    let r = fit(&mut gaps.clone(), &OTHER_BLOCKS);
    memo.insert(gaps, r);
    r
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Pair {
    ira: u32,
    iwt: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Triple {
    masa: u32,
    // the lower of MRD and MWT's positions, then the higher: R2/R5 cannot tell them apart
    rw: (u32, u32),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let titles = match args.first().map(String::as_str) {
        Some("--synthetic") => synthetic(args.get(1).and_then(|n| n.parse().ok()).unwrap_or(10)),
        Some(_) => match load(&args) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("dsp-census: {e}");
                std::process::exit(2);
            }
        },
        None => {
            eprintln!("usage: dsp-census <title>=<dump>... | --synthetic <programs>");
            std::process::exit(2);
        }
    };
    let t0 = Instant::now();
    let used: Vec<&Title> = titles.iter().filter(|t| t.count() > 0).collect();
    for t in &titles {
        println!("title {}: {} distinct program(s), {} non-zero steps", t.name, t.programs.len(), t.count());
    }

    // D1
    let mut never = !0u64;
    for t in &used {
        let mut counts = [0usize; 64];
        for (s, _) in t.steps() {
            for (b, c) in counts.iter_mut().enumerate() {
                *c += (s >> b & 1) as usize;
            }
            never &= !s;
        }
        let row: Vec<String> = (0..64).rev().map(|b| counts[b].to_string()).collect();
        println!("D1 {}: bits 63..0 set counts: {}", t.name, row.join(" "));
    }
    let never_bits: Vec<u32> = (0..64).rev().filter(|&b| never >> b & 1 != 0).collect();
    println!("D1: {} bit position(s) set in no step of any title: {:?} (expected 4, or 3 under the 61-bit reading)", never_bits.len(), never_bits);
    if used.len() < 3 {
        println!("D3: {} title(s) with a non-zero program, fewer than 3: no verdict", used.len());
    }
    let d1_ok = matches!(never_bits.len(), 3 | 4);
    if never_bits.len() < 3 {
        println!("D1: fewer never-set positions than the 60/61-field reading allows: the round stops");
        return;
    }

    let any_nonzero = |lo: u32, w: u32| used.iter().any(|t| t.steps().any(|(s, _)| field(s, lo, w) != 0));

    // R0 + R1: (IRA, IWT)
    let mut pairs = Vec::new();
    for ira in 0..=58 {
        if !any_nonzero(ira, 6) {
            continue;
        }
        for iwt in 0..64 {
            if mask(ira, 6) >> iwt & 1 != 0 || !any_nonzero(iwt, 1) {
                continue;
            }
            let ok = used.iter().all(|t| t.steps().all(|(s, _)| s >> iwt & 1 != 0 || field(s, ira, 6) <= IRA_MAX));
            if ok {
                pairs.push(Pair { ira, iwt });
            }
        }
    }
    println!("R0+R1: {} of at most 3717 (IRA, IWT) pairs pass every title", pairs.len());

    // R0 + R2 + R5: (MASA, {MRD, MWT})
    let mut triples = Vec::new();
    let mut r5_vacuous = 0usize;
    for masa in 0..=59 {
        if !any_nonzero(masa, 5) {
            continue;
        }
        for a in 0..64 {
            for b in a + 1..64 {
                let m = mask(masa, 5);
                if m >> a & 1 != 0 || m >> b & 1 != 0 || !any_nonzero(a, 1) || !any_nonzero(b, 1) {
                    continue;
                }
                let mut ok = true;
                let mut vac = false;
                for t in &used {
                    let n = t.count();
                    let (mut r2_bad, mut rw, mut hit) = (0usize, 0usize, 0usize);
                    for (s, madrs) in t.steps() {
                        let set = s >> a & 1 != 0 || s >> b & 1 != 0;
                        let ma = field(s, masa, 5) as usize;
                        if !set && ma != 0 {
                            r2_bad += 1;
                        }
                        if set {
                            rw += 1;
                            hit += (madrs[ma] != 0) as usize;
                        }
                    }
                    if r2_bad * 100 > n || 100 * hit < 95 * rw {
                        ok = false;
                        break;
                    }
                    vac |= rw == 0;
                }
                if ok {
                    triples.push(Triple { masa, rw: (a, b) });
                    r5_vacuous += vac as usize;
                }
            }
        }
    }
    println!(
        "R0+R2+R5: {} of at most 120960 (MASA, {{MRD, MWT}}) placements pass every title ({} of them with R5 vacuous for some title)",
        triples.len(),
        r5_vacuous
    );

    // the join, by projection: a pair survives when some triple fits beside it, and the other way
    let joins = pairs.len() as u64 * triples.len() as u64;
    println!("join: {} x {} = {joins} combinations at most (limit {JOIN_LIMIT})", pairs.len(), triples.len());
    if joins > JOIN_LIMIT {
        println!("join: over the limit; stopped before joining (never sampled)");
        return;
    }
    let pm = |p: &Pair| mask(p.ira, 6) | 1 << p.iwt;
    let tm = |t: &Triple| mask(t.masa, 5) | 1 << t.rw.0 | 1 << t.rw.1;
    let mut memo = HashMap::new();
    let mut live_pairs = BTreeSet::new();
    let mut live_triples = BTreeSet::new();
    let mut checked = 0u64;
    for p in &pairs {
        for t in &triples {
            let (a, b) = (pm(p), tm(t));
            if a & b != 0 {
                continue;
            }
            if live_pairs.contains(p) && live_triples.contains(t) {
                continue;
            }
            checked += 1;
            if packs(!(a | b), &mut memo) {
                live_pairs.insert(*p);
                live_triples.insert(*t);
            }
        }
    }
    println!("join: {checked} packing checks ({} distinct gap shapes), {} pairs and {} placements survive", memo.len(), live_pairs.len(), live_triples.len());

    // D3
    let settle = |name: &str, set: BTreeSet<String>| {
        let v: Vec<&String> = set.iter().collect();
        if v.len() == 1 && used.len() >= 3 && d1_ok {
            println!("D3 {name}: SETTLED at {}", v[0]);
        } else {
            println!("D3 {name}: open, {} position(s): {}", v.len(), v.iter().take(12).map(|s| s.as_str()).collect::<Vec<_>>().join(" "));
        }
    };
    let range = |lo: u32, w: u32| format!("[{}:{}]", lo + w - 1, lo);
    settle("IRA", live_pairs.iter().map(|p| range(p.ira, 6)).collect());
    settle("IWT", live_pairs.iter().map(|p| format!("[{}]", p.iwt)).collect());
    settle("MASA", live_triples.iter().map(|t| range(t.masa, 5)).collect());
    settle("{MRD, MWT}", live_triples.iter().map(|t| format!("{{[{}], [{}]}}", t.rw.1, t.rw.0)).collect());
    println!("time: {:.1} s", t0.elapsed().as_secs_f64());
}

fn load(args: &[String]) -> Result<Vec<Title>, String> {
    let mut by: BTreeMap<String, Vec<Program>> = BTreeMap::new();
    for a in args {
        let (name, path) = a.split_once('=').ok_or_else(|| format!("{a}: <title>=<dump>"))?;
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let (steps, madrs) = parse(&bytes)?;
        let progs = by.entry(name.to_string()).or_default();
        if !steps.is_empty() && !progs.iter().any(|p| p.steps == steps && p.madrs == madrs) {
            progs.push(Program { steps, madrs });
        }
    }
    Ok(by.into_iter().map(|(name, programs)| Title { name, programs }).collect())
}

/// The timing run: `n` titles of one 128-step program each, pseudo-random words (an LCG), with
/// four bits never set and MADRS non-zero, so every rule's loops run in full.
fn synthetic(n: usize) -> Vec<Title> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        x
    };
    (0..n)
        .map(|i| Title {
            name: format!("synthetic{i}"),
            programs: vec![Program { steps: (0..128).map(|_| next() & !0x8421_0000_0000_0000 | 1).collect(), madrs: [1; 32] }],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_big_endian_from_its_first_word() {
        let mut d = vec![0u8; 1280];
        d[256..264].copy_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
        d[128..130].copy_from_slice(&[0xAB, 0xCD]);
        let (steps, madrs) = parse(&d).unwrap();
        assert_eq!(steps, vec![0x1234_5678_9ABC_DEF0]);
        assert_eq!(madrs[0], 0xABCD);
    }

    #[test]
    fn packing_needs_contiguous_room() {
        let mut memo = HashMap::new();
        assert!(packs(!0, &mut memo));
        // 33 free bits in one run: exactly the blocks
        assert!(packs((1 << 33) - 1, &mut memo));
        // 33 free bits split 16 + 17: 7+7+2 and 6+5+4+2 fit
        assert!(packs((1 << 16) - 1 | ((1u64 << 17) - 1) << 20, &mut memo));
        // 33 free bits as 11 runs of 3: no room for a 7
        let thirds = (0..11).fold(0u64, |a, k| a | 7 << (5 * k));
        assert!(!packs(thirds, &mut memo));
    }
}
