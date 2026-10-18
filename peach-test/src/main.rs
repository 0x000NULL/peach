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
    let saturn = peach_test::run(&args.disc, args.frames)?;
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
