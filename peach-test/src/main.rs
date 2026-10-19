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
    /// Write the last N instructions run (both CPUs, with their registers) to FILE.
    #[arg(long, num_args = 2, value_names = ["N", "FILE"])]
    trace_insns: Option<Vec<String>>,
    /// With --trace-cdb, also trace the SMPC's registers.
    #[arg(long)]
    trace_smpc: bool,
    /// Log every BIOS service call (shown with --cpu).
    #[arg(long)]
    trace_services: bool,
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

fn run(args: &Args) -> anyhow::Result<bool> {
    if args.info {
        let mut disc = peach_test::open_disc(&args.disc)?;
        println!("{}", peach_test::describe(&mut disc)?);
    }
    let mut saturn = peach_test::open(&args.disc)?;
    if args.trace_cdb.is_some() {
        saturn.bus.cdb_trace = Some(Box::new(peach_core::cdb::Trace { smpc: args.trace_smpc, ..Default::default() }));
    }
    saturn.log_services = args.trace_services;
    if let Some(t) = &args.trace_insns {
        saturn.insn_limit = t[0].parse()?;
        saturn.insns = Some(Default::default());
    }
    let mut pcm = Vec::new();
    for _ in 0..args.frames {
        saturn.run_frame();
        pcm.extend(saturn.drain_audio());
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
        for l in &saturn.log {
            println!("log: {l}");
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
