//! Peach: Fruit Basket No. 13, a Sega Saturn emulator. At M0 this is the headless runner:
//! `peach --headless --frames N [--dump out.png] <disc>` runs without a window and prints the
//! frame hash. The window, library, input, saves and audio arrive at M4 (`peach-prompt.md`).
//! Exit status: 0 ok, 2 error.

use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "peach", about = "Peach, a Sega Saturn emulator")]
struct Args {
    /// Run without a window (the only mode until M4).
    #[arg(long)]
    headless: bool,
    /// Frames to run headless.
    #[arg(long, default_value_t = 60)]
    frames: u32,
    /// Write the final picture as a PNG.
    #[arg(long)]
    dump: Option<PathBuf>,
    /// A disc image (.cue, .chd, .iso, .m3u).
    disc: PathBuf,
}

fn main() -> ExitCode {
    let args = Args::parse();
    if !args.headless {
        eprintln!("peach: the window arrives at M4; use --headless");
        return ExitCode::from(2);
    }
    match headless(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("peach: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn headless(args: &Args) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    let saturn = peach_test::run(&args.disc, args.frames)?;
    let secs = start.elapsed().as_secs_f64();
    let pic = saturn.picture();
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    let title = saturn.ip().map_or(String::new(), |h| h.title.clone());
    println!("{title}: {} frames in {secs:.3} s, {}x{} hash {hash:016x}", saturn.frame(), pic.width, pic.height);
    if let Some(p) = &args.dump {
        peach_test::write_png(p, pic.width, pic.height, &pic.rgba)?;
    }
    Ok(())
}
