//! `peach-test`: open a disc, run it headless, print or check the picture's hash.
//! Exit 0 = pass, 1 = a check failed, 2 = an error.

use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(about = "Peach's headless harness")]
struct Args {
    /// A disc image (.cue, .chd, .iso, .m3u).
    disc: PathBuf,
    /// Frames to run.
    #[arg(long, default_value_t = 0)]
    frames: u32,
    /// Write the final picture as a PNG.
    #[arg(long)]
    png: Option<PathBuf>,
    /// Expected xxh3 of the final picture (16 hex digits); a mismatch exits 1.
    #[arg(long)]
    expect: Option<String>,
    /// Print the disc's IP.BIN header and tracks.
    #[arg(long)]
    info: bool,
    /// Print each CPU's state and the machine log at the end.
    #[arg(long)]
    cpu: bool,
    /// Print our test programs' TTY at the end; with --expect absent, a FAIL status exits 1.
    #[arg(long)]
    tty: bool,
    /// Write the audio of the whole run as a WAV (44.1 kHz stereo 16-bit) and print its hash.
    #[arg(long)]
    wav: Option<PathBuf>,
    /// Write every access to the CD block window (25800000h-258FFFFFh) to this file, a run of
    /// identical reads as one line, and print a summary per address (docs/CD-BLOCK.md).
    #[arg(long)]
    trace_cdb: Option<PathBuf>,
    /// Summarise the CPUs' accesses to the devices' registers (SMPC, A-bus, CD, SCSP, VDP1, VDP2,
    /// SCU) from frame FROM on (decimal): per register its reads, writes, last value read and the
    /// PCs that read it; per CPU its most frequent PCs (locations only, no registers).
    #[arg(long)]
    trace_io: Option<u32>,
    /// With --trace-io, also count work RAM reads and list the words the master's most frequent
    /// PCs read (what a wait loop polls), and print the SCU's IST and IMS at the end.
    #[arg(long, requires = "trace_io")]
    trace_io_ram: bool,
    /// Write the last N instructions run (both CPUs; no opcodes) to FILE: the PC of every step,
    /// the registers only at a trap or service boundary (a step in Peach's ROM or the first one
    /// back out of it). Never a register stream (CLEAN-ROOM, 2026-10-28).
    #[arg(long, num_args = 2, value_names = ["N", "FILE"])]
    trace_insns: Option<Vec<String>>,
    /// With --trace-insns, also record each instruction's opcode: our own test programs only,
    /// never a title (CLEAN-ROOM: a title's code is not decoded, whether its own or a linked
    /// library's).
    #[arg(long)]
    trace_opcodes: bool,
    /// With --trace-cdb, also trace the SMPC's registers.
    #[arg(long)]
    trace_smpc: bool,
    /// Log every BIOS service call (shown with --cpu).
    #[arg(long)]
    trace_services: bool,
    /// Print VDP1's registers and VDP2's non-zero registers at the end.
    #[arg(long)]
    vdp: bool,
    /// Hold pad 1's buttons: FRAME[+N]:BTN[+BTN...] (N frames, default 6), comma-separated;
    /// buttons A B C X Y Z L R START UP DOWN LEFT RIGHT. Frames here and in --png-at and
    /// --hash-every are the machine's own count, which a loaded state continues.
    #[arg(long, value_delimiter = ',')]
    press: Vec<String>,
    /// The backup RAM's data (32 KB, the window's odd bytes, as the frontend's internal.bup):
    /// loaded before the run when the file exists, written after it.
    #[arg(long)]
    bup: Option<PathBuf>,
    /// The cartridge in the slot instead of the disc's choice: none, 1m or 4m (the Extended RAM
    /// cart, TB#47).
    #[arg(long)]
    cart: Option<String>,
    /// Load a save state (peach-core's format) before running.
    #[arg(long)]
    load_state: Option<PathBuf>,
    /// Write a save state at the end of the run.
    #[arg(long)]
    save_state: Option<PathBuf>,
    /// Also write the picture at these frames (comma-separated) as <PNG_AT_DIR>/f<frame>.png.
    #[arg(long, value_delimiter = ',', requires = "png_at_dir")]
    png_at: Vec<u32>,
    /// The directory for --png-at's pictures.
    #[arg(long)]
    png_at_dir: Option<PathBuf>,
    /// Print the picture's hash every N frames (a run of the same hash as one line).
    #[arg(long)]
    hash_every: Option<u32>,
    /// With --hash-every, also hash the frame after each sample ("odd frames", the census's odd
    /// fields, 2026-10-29).
    #[arg(long, requires = "hash_every")]
    hash_odd: bool,
    /// Record every bus master's data reads and writes (both CPUs, their DMACs, SCU DMA and the SCU DSP's DMA, each line marked: read32, dma-read32, scu-dma-read8, dsp-dma-read32, ...) of START,LEN[,FRAME] (hex, addresses without partition
    /// bits; from FRAME on, decimal) and print them at the end (at most 4000 writes, then 4000 reads).
    #[arg(long)]
    watch: Option<String>,
    /// Log every SCU DMA start (shown with --cpu).
    #[arg(long)]
    trace_dma: bool,
    /// Write VDP1's VRAM (512 KB, raw) to this file at the end (diagnostics; a title's data:
    /// never committed or copied off the machine that ran it).
    #[arg(long)]
    dump_vdp1: Option<PathBuf>,
    /// Write VDP2's VRAM (512 KB) and then its color RAM (4 KB), raw, to this file at the end
    /// (diagnostics; a title's data: never committed or copied off the machine that ran it).
    #[arg(long)]
    dump_vdp2: Option<PathBuf>,
    /// Write the SCSP DSP's COEF, MADRS and MPRO (100700h-100BFFh: 640 words, big-endian, 1280
    /// bytes) to this file at the end: route B's runtime dump, that range only (CLEAN-ROOM "The
    /// SCSP DSP's microword layout"; a title's data: temp only, never committed or kept).
    #[arg(long)]
    dump_dsp: Option<PathBuf>,
    /// The event schedule's A/B check: two machines, one running the full event pass after every
    /// instruction (the reference) and one gated (`Saturn::events`), compared every frame: the
    /// events (what, when, in order), the picture and the whole save state. From FRAME on
    /// (decimal; 0 = from the start); the two run identically before it. Exit 1 at the first
    /// difference.
    #[arg(long)]
    events_check: Option<u32>,
    /// The SH-2 engine check (SH2_CHECK): the reference (one instruction per scheduler turn) and
    /// the fast engine side by side, compared every frame from FRAME (decimal; 0 = from the
    /// start): registers and cycles at every run exit, the events, the picture and the whole
    /// save state. Exit 1 at the first difference.
    #[arg(long)]
    engine_check: Option<u32>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("peach-test: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `--events-check`: see its argument.
fn events_check(args: &Args, from: u32) -> anyhow::Result<bool> {
    let presses = args.press.iter().map(|p| parse_press(p)).collect::<anyhow::Result<Vec<_>>>()?;
    match peach_test::events_check(&args.disc, args.frames, from, &presses)? {
        Ok(r) => {
            println!("events-check: ok, {} frames from {}, {} events the same, at the same times, in the same order; states and pictures equal every frame", r.frames, from.max(1), r.events);
            println!("frame {} xxh3 {:016x}", r.last_frame, r.last_picture);
            Ok(true)
        }
        Err(why) => {
            println!("events-check: {why}");
            Ok(false)
        }
    }
}

/// `--engine-check`: see its argument.
fn engine_check(args: &Args, from: u32) -> anyhow::Result<bool> {
    let presses = args.press.iter().map(|p| parse_press(p)).collect::<anyhow::Result<Vec<_>>>()?;
    match peach_test::engine_check(&args.disc, args.frames, from, &presses)? {
        Ok(r) => {
            println!("engine-check: ok, {} frames from {}, {} run exits with the same registers and cycles, {} events the same; states and pictures equal every frame", r.frames, from.max(1), r.points, r.events);
            println!("frame {} xxh3 {:016x}", r.last_frame, r.last_picture);
            Ok(true)
        }
        Err(why) => {
            println!("engine-check: {why}");
            Ok(false)
        }
    }
}

fn run(args: &Args) -> anyhow::Result<bool> {
    if let Some(from) = args.events_check {
        return events_check(args, from);
    }
    if let Some(from) = args.engine_check {
        return engine_check(args, from);
    }
    if args.info {
        let mut disc = peach_test::open_disc(&args.disc)?;
        println!("{}", peach_test::describe(&mut disc)?);
    }
    let mut saturn = peach_test::open(&args.disc)?;
    if let Some(c) = &args.cart {
        saturn.set_cart(match c.as_str() {
            "none" => peach_core::cart::CartKind::None,
            "1m" => peach_core::cart::CartKind::Ram1M,
            "4m" => peach_core::cart::CartKind::Ram4M,
            other => anyhow::bail!("--cart {other}: none, 1m or 4m"),
        });
    }
    if args.trace_io.is_some() {
        saturn.bus.io_trace = Some(Box::new(peach_core::io_trace::IoTrace { ram: args.trace_io_ram, ..Default::default() }));
    }
    if args.trace_cdb.is_some() {
        saturn.bus.cdb_trace = Some(Box::new(peach_core::cdb::Trace { smpc: args.trace_smpc, ..Default::default() }));
    }
    saturn.log_services = args.trace_services;
    let watch = match &args.watch {
        Some(w) => {
            let p: Vec<&str> = w.split(',').collect();
            anyhow::ensure!(p.len() >= 2, "--watch START,LEN[,FRAME]");
            let from: u32 = p.get(2).map(|f| f.parse()).transpose()?.unwrap_or(0);
            Some((u32::from_str_radix(p[0], 16)? & 0x07FF_FFFF, u32::from_str_radix(p[1], 16)?, from))
        }
        None => None,
    };
    if args.trace_dma {
        saturn.bus.dma_log = Some(Vec::new());
    }
    if let Some(t) = &args.trace_insns {
        saturn.insn_limit = t[0].parse()?;
        saturn.insns = Some(Default::default());
        saturn.insn_opcodes = args.trace_opcodes;
    }
    if let Some(p) = &args.load_state {
        let data = std::fs::read(p)?;
        saturn.load_state(&data).map_err(|e| anyhow::anyhow!("{}: {e}", p.display()))?;
        println!("loaded state {} at frame {}", p.display(), saturn.frame());
    }
    if let Some(data) = args.bup.as_ref().filter(|p| p.exists()).map(std::fs::read).transpose()? {
        for (w, d) in saturn.bus.backup.iter_mut().skip(1).step_by(2).zip(&data) {
            *w = *d;
        }
    }
    let presses = args.press.iter().map(|p| parse_press(p)).collect::<anyhow::Result<Vec<_>>>()?;
    let mut pcm = Vec::new();
    let mut last: Option<(u64, u32)> = None;
    let mut last_odd: Option<(u64, u32)> = None;
    let end = saturn.frame() as u32 + args.frames;
    for _ in 0..args.frames {
        let next = saturn.frame() as u32 + 1;
        if let Some((s, l, _)) = watch.filter(|w| w.2 <= next) {
            for c in saturn.cpu.iter_mut().filter(|c| c.watch.is_none()) {
                c.watch = Some((s, l, Vec::new()));
            }
            if saturn.bus.watch.is_none() {
                saturn.bus.watch = Some((s, l, Vec::new()));
            }
        }
        if saturn.bus.smpc.pads[0].is_some() {
            let held = presses.iter().filter(|(f, n, _)| (*f..*f + *n).contains(&next)).fold(0, |a, p| a | p.2);
            saturn.bus.smpc.pads[0] = Some(held);
        }
        if let (Some(from), Some(t)) = (args.trace_io, saturn.bus.io_trace.as_mut()) {
            t.on = next >= from;
        }
        saturn.run_frame();
        pcm.extend(saturn.drain_audio());
        let f = saturn.frame() as u32;
        if let (true, Some(dir)) = (args.png_at.contains(&f), &args.png_at_dir) {
            let pic = saturn.picture();
            let h = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
            peach_test::write_png(&dir.join(format!("f{f}.png")), pic.width, pic.height, &pic.rgba)?;
            println!("png frame {f} xxh3 {h:016x}");
        }
        if let Some(n) = args.hash_every.filter(|&n| n > 0 && f % n == 0) {
            let pic = saturn.picture();
            note_hash(&mut last, "frames", peach_test::frame_hash(pic.width, pic.height, &pic.rgba), f, n);
        }
        // the field after each sample: a title that changes its framebuffer every other field
        // shows a different picture in each
        if let Some(n) = args.hash_every.filter(|&n| args.hash_odd && n > 0 && f > n && (f - 1) % n == 0) {
            let pic = saturn.picture();
            note_hash(&mut last_odd, "odd frames", peach_test::frame_hash(pic.width, pic.height, &pic.rgba), f, n);
        }
    }
    if let Some((l, since)) = last {
        println!("frames {since}-{end}: {l:016x}");
    }
    if let Some((l, since)) = last_odd {
        println!("odd frames {since}-{}: {l:016x}", end - (end - 1) % args.hash_every.unwrap_or(1));
    }
    if let Some(p) = &args.bup {
        let data: Vec<u8> = saturn.bus.backup.iter().skip(1).step_by(2).copied().collect();
        std::fs::write(p, data)?;
    }
    if let Some(p) = &args.save_state {
        std::fs::write(p, saturn.save_state())?;
        println!("saved state {} at frame {}", p.display(), saturn.frame());
    }
    if let Some(p) = &args.wav {
        peach_test::write_wav(p, &pcm)?;
        println!("audio {} samples xxh3 {:016x}", pcm.len(), peach_test::pcm_hash(&pcm));
    }
    if let (Some(t), Some(v)) = (&args.trace_insns, &saturn.insns) {
        use std::io::Write;
        let mut out = std::io::BufWriter::new(std::fs::File::create(&t[1])?);
        for i in v {
            writeln!(out, "{i}")?;
        }
        out.flush()?;
        println!("insn trace: {} instructions to {}", v.len(), t[1]);
    }
    if let Some(t) = &saturn.bus.io_trace {
        for l in t.summary(40, 12) {
            println!("{l}");
        }
        if t.ram {
            println!("scu ist {:08X} ims {:08X}", saturn.bus.scu.ist, saturn.bus.scu.ims);
        }
    }
    if let (Some(p), Some(t)) = (&args.trace_cdb, &saturn.bus.cdb_trace) {
        write_cdb_trace(p, t)?;
    }
    if args.cpu {
        for (i, c) in saturn.cpu.iter().enumerate() {
            println!(
                "cpu {i}: pc {:08X} sr {:03X} pr {:08X} vbr {:08X} r15 {:08X} insns {} cycles {} r {:08X?}",
                c.pc, c.sr, c.pr, c.vbr, c.r[15], c.instructions, c.cycles, c.r
            );
        }
        let [r, w] = saturn.bus.backup_accesses;
        println!("backup window: reads {r} writes {w}");
        let [m, s] = saturn.bus.init_writes;
        println!("input captures signalled: to the master (SINIT) {m}, to the slave (MINIT) {s}");
        let calls: Vec<String> = saturn.dispatched.iter().enumerate().filter(|&(_, &n)| n > 0).map(|(i, n)| format!("{i:02X}h:{n}")).collect();
        println!("handlers called (dispatcher index: master 0-7Fh, slave 80h-FFh): {}", calls.join(" "));
        // interrupts taken with no handler (bios::FIRST_INTERRUPT_VECTOR): a storm shows here
        for (c, counts) in saturn.ignored.iter().enumerate() {
            let seen: Vec<String> = counts.iter().enumerate().filter(|&(_, &n)| n > 0).map(|(i, n)| format!("{:02X}h:{n}", i + 0x40)).collect();
            println!("default traps cpu {c}: total {} {}", counts.iter().sum::<u64>(), seen.join(" "));
        }
        // the SCSP's external input (CD-DA): EXTS0/1's EFSDL/EFPAN, slots 16 and 17's word 16h
        let scsp = &saturn.bus.sound.side.scsp;
        println!("scsp exts: slot 16 word 16h {:04X}, slot 17 {:04X}", scsp.slots[16].regs[11], scsp.slots[17].regs[11]);
        println!("scsp dsp: {}", scsp.dsp_usage());
        for l in &saturn.log {
            println!("log: {l}");
        }
        for l in saturn.bus.dma_log.iter().flatten() {
            println!("dma: {l}");
        }
    }
    if let Some(p) = &args.dump_vdp1 {
        std::fs::write(p, &saturn.bus.vdp1.vram)?;
    }
    if let Some(p) = &args.dump_vdp2 {
        let v2 = &saturn.bus.vdp2;
        std::fs::write(p, [&v2.vram[..], &v2.cram[..]].concat())?;
    }
    if let Some(p) = &args.dump_dsp {
        let words = saturn.bus.sound.side.scsp.dsp_program_words();
        std::fs::write(p, words.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>())?;
    }
    if args.vdp {
        let v1 = &saturn.bus.vdp1;
        println!(
            "vdp1: tvmr {:04X} fbcr {:04X} ptmr {:04X} ewdr {:04X} ewlr {:04X} ewrr {:04X} edsr {:04X} lopr {:04X} copr {:04X}",
            v1.tvmr, v1.fbcr, v1.ptmr, v1.ewdr, v1.ewlr, v1.ewrr, v1.edsr, v1.lopr, v1.copr
        );
        // the command list as VDP1 walks it (vdp1::draw::execute): CMDCTRL..CMDGRDA per table
        let rd = |a: usize| u16::from_be_bytes([v1.vram[a & 0x7FFFF], v1.vram[(a + 1) & 0x7FFFF]]);
        let (mut addr, mut ret) = (0usize, None);
        for _ in 0..256 {
            let w: Vec<String> = (0..15).map(|i| format!("{:04X}", rd(addr + 2 * i))).collect();
            println!("vdp1 cmd {addr:05X}: {}", w.join(" "));
            let ctrl = rd(addr);
            if ctrl & 0x8000 != 0 {
                break;
            }
            let (next, link) = (addr + 0x20, rd(addr + 2) as usize * 8);
            addr = match ctrl >> 12 & 3 {
                0 => next,
                1 => link,
                2 => {
                    ret = Some(next);
                    link
                }
                _ => ret.take().unwrap_or(next),
            } & 0x7FFFF;
        }
        let regs = &saturn.bus.vdp2.regs;
        let words: Vec<String> = (0..regs.len() / 2)
            .map(|i| (i * 2, u16::from_be_bytes([regs[2 * i], regs[2 * i + 1]])))
            .filter(|&(_, w)| w != 0)
            .map(|(a, w)| format!("{a:03X}:{w:04X}"))
            .collect();
        println!("vdp2: {}", words.join(" "));
    }
    for (i, c) in saturn.cpu.iter().enumerate() {
        if let Some((_, _, log)) = &c.watch {
            // writes first, so a polling loop's reads can't crowd them out; the first 4000 of each,
            // or with PEACH_WATCH_LAST=1 the last 4000 (what led up to the end of the run); PEACH_WATCH_MAX
            // sets another count
            let pick = |write: bool| -> Vec<&peach_core::sh2::Watched> {
                let all: Vec<_> = log.iter().filter(|w| w.write == write).collect();
                let max = std::env::var("PEACH_WATCH_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
                let n = all.len().min(max);
                if std::env::var("PEACH_WATCH_LAST").is_ok() { all[all.len() - n..].to_vec() } else { all[..n].to_vec() }
            };
            for w in pick(true).into_iter().chain(pick(false)) {
                let rw = match (w.dma, w.vector, w.write) {
                    (_, true, _) => "vector-read",
                    (false, _, true) => "write",
                    (false, _, false) => "read",
                    (true, _, true) => "dma-write",
                    (true, _, false) => "dma-read",
                };
                println!("watch cpu {i}: {} pc {:08X} {rw}{} {:08X} = {:0w$X}", w.cycles, w.pc, w.size * 8, w.addr, w.value, w = w.size as usize * 2);
            }
        }
    }
    // the SCU's DMA and its DSP's DMA, in the same columns ("watch scu -:", no PC: no CPU drives them)
    if let Some((_, _, log)) = &saturn.bus.watch {
        let pick = |write: bool| -> Vec<&peach_core::bus::BusWatched> {
            let all: Vec<_> = log.iter().filter(|w| w.write == write).collect();
            let max = std::env::var("PEACH_WATCH_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
            let n = all.len().min(max);
            if std::env::var("PEACH_WATCH_LAST").is_ok() { all[all.len() - n..].to_vec() } else { all[..n].to_vec() }
        };
        for w in pick(true).into_iter().chain(pick(false)) {
            let rw = if w.write { "write" } else { "read" };
            println!("watch scu -: {} pc -------- {}{rw}{} {:08X} = {:0v$X}", w.cycles, w.master.prefix(), w.size * 8, w.addr, w.value, v = w.size as usize * 2);
        }
    }
    if args.tty {
        match saturn.tty() {
            Some(t) => {
                print!("tty status {} heartbeat {}\n{}", t.status, t.heartbeat, t.text);
                if args.expect.is_none() && t.status == 2 {
                    return Ok(false);
                }
            }
            None => println!("tty: none"),
        }
    }
    let pic = saturn.picture();
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    println!("frame {} {}x{} xxh3 {hash:016x}", saturn.frame(), pic.width, pic.height);
    if let Some(p) = &args.png {
        peach_test::write_png(p, pic.width, pic.height, &pic.rgba)?;
    }
    if let Some(want) = &args.expect {
        let want = u64::from_str_radix(want.trim_start_matches("0x"), 16)?;
        if want != hash {
            eprintln!("expected {want:016x}, got {hash:016x}");
            return Ok(false);
        }
    }
    Ok(true)
}

/// --hash-every's sample `h` at frame `f`: prints the run that ends when the hash changes.
fn note_hash(last: &mut Option<(u64, u32)>, what: &str, h: u64, f: u32, n: u32) {
    match *last {
        Some((l, _)) if l == h => {}
        _ => {
            if let Some((l, since)) = *last {
                println!("{what} {since}-{}: {l:016x}", f - n);
            }
            *last = Some((h, f));
        }
    }
}

/// One --press: FRAME[+N]:BTN[+BTN...] -> (first frame, frames held, pad bits).
fn parse_press(s: &str) -> anyhow::Result<(u32, u32, u16)> {
    use peach_core::smpc::pad;
    let (when, buttons) = s.split_once(':').ok_or_else(|| anyhow::anyhow!("--press {s}: FRAME[+N]:BUTTONS"))?;
    let (f, n) = match when.split_once('+') {
        Some((f, n)) => (f.parse()?, n.parse()?),
        None => (when.parse()?, 6),
    };
    let mut bits = 0;
    for b in buttons.split('+') {
        bits |= match b.to_ascii_uppercase().as_str() {
            "A" => pad::A,
            "B" => pad::B,
            "C" => pad::C,
            "X" => pad::X,
            "Y" => pad::Y,
            "Z" => pad::Z,
            "L" => pad::L,
            "R" => pad::R,
            "START" => pad::START,
            "UP" => pad::UP,
            "DOWN" => pad::DOWN,
            "LEFT" => pad::LEFT,
            "RIGHT" => pad::RIGHT,
            other => anyhow::bail!("--press {s}: no button {other}"),
        };
    }
    Ok((f, n, bits))
}

/// The CD block trace as text: one line per access, a run of reads that return the same value
/// from the same PC folded into its first line with a count; then a summary per address.
fn write_cdb_trace(path: &std::path::Path, t: &peach_core::cdb::Trace) -> anyhow::Result<()> {
    use std::collections::BTreeMap;
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let same = |a: &peach_core::cdb::Access, b: &peach_core::cdb::Access| {
        !a.write && !b.write && (a.source, a.pc, a.addr, a.width, a.value) == (b.source, b.pc, b.addr, b.width, b.value)
    };
    let mut i = 0;
    while i < t.log.len() {
        let mut n = 1;
        while i + n < t.log.len() && same(&t.log[i], &t.log[i + n]) {
            n += 1;
        }
        if n > 1 {
            writeln!(out, "{} x{n}", t.log[i])?;
        } else {
            writeln!(out, "{}", t.log[i])?;
        }
        i += n;
    }
    out.flush()?;
    let mut by_addr: BTreeMap<(u32, u8), [u64; 2]> = BTreeMap::new();
    for a in &t.log {
        by_addr.entry((a.addr, a.width)).or_default()[a.write as usize] += 1;
    }
    println!("cdb trace: {} accesses ({} dropped) to {}", t.log.len(), t.dropped, path.display());
    for ((addr, width), [r, w]) in by_addr {
        println!("cdb {addr:08X}.{width} reads {r} writes {w}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_press;
    use peach_core::smpc::pad;

    #[test]
    fn presses_parse() {
        assert_eq!(parse_press("8700:START").unwrap(), (8700, 6, pad::START));
        assert_eq!(parse_press("10+2:a+down").unwrap(), (10, 2, pad::A | pad::DOWN));
        assert!(parse_press("10:Q").is_err());
        assert!(parse_press("START").is_err());
    }
}
