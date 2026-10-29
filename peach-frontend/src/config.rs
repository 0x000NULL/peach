//! Command line and fixed tuning constants.

use clap::Parser;
use std::path::PathBuf;
use std::time::Duration;

/// The product name: window title, settings header, docs.
pub const APP_NAME: &str = "Peach";

/// The frontend's picture for slots, thumbnails and the library: the Saturn picture filled into a
/// fixed 4:3 256x192, whatever the display mode (`glue::Console::picture`). The game window shows
/// the picture itself, scaled nearest-neighbour into a fixed 4:3 rectangle (`screens::game`).
pub const SCREEN_W: usize = crate::glue::PIC_W;
pub const SCREEN_H: usize = crate::glue::PIC_H;
pub const SCREEN: crate::ui::Screen = crate::ui::Screen { w: SCREEN_W as u32, h: SCREEN_H as u32 };

/// One field of emulated time: 263 lines of 1708 clocks at 26.8741 MHz (the 320 mode), which is
/// also 263 x 1820 at 28.6364 MHz (the 352 mode): the same 16.715 ms either way.
pub const FIELD_SECS: f64 =
    (peach_core::vdp2::LINES_NTSC as u64 * peach_core::vdp2::LINE_CYCLES_320) as f64 / peach_core::CLOCK_320_NTSC as f64;

/// The display's field rate: about 59.83 Hz. `Saturn::run_frame` runs one field, so this is also
/// the emulated frame rate. Through peach-ffi (CORE-ABI v1.8) the machine is always NTSC, so a
/// European disc changes the SMPC's area, not the timing (the core's PAL machine waits on a new
/// ABI revision).
pub fn fps() -> f64 {
    1.0 / FIELD_SECS
}

/// One field of wall time.
pub fn frame_period() -> Duration {
    Duration::from_secs_f64(FIELD_SECS)
}

/// The audio rate the output runs at; the SCSP's 44.1 kHz is resampled to it (`sound`).
pub const AUDIO_RATE: u32 = 48_000;
/// The SCSP's output rate (`Saturn::drain_audio`).
pub const SCSP_RATE: f64 = 44_100.0;

/// Audio ring buffer capacity (0.25 s); audio-clocked pacing keeps it near 0.05 s.
pub const AUDIO_BUFFERING: crate::audio::Buffering = crate::audio::Buffering { ring_secs: 0.25, target_secs: 0.05 };
/// Maximum relative speed adjustment applied by audio-clocked pacing (+-2%).
pub const AUDIO_PACE_MAX_ADJUST: f64 = 0.02;

/// Title bar refresh interval.
pub const TITLE_REFRESH: Duration = Duration::from_millis(500);
/// Minimum interval between window presents while fast-forwarding.
pub const FAST_FORWARD_PRESENT: Duration = Duration::from_millis(16);

#[derive(Parser, Debug, Clone)]
#[command(name = "peach", about = "Peach, a Sega Saturn emulator (Fruit Basket No. 13)", version)]
pub struct Cli {
    /// A disc image (.cue, .chd, .iso, or an .m3u playlist). Without it the library opens.
    #[arg(value_name = "DISC")]
    pub rom: Option<PathBuf>,
    /// The console's region for this run: auto (the disc's IP.BIN area codes), j, u or e
    /// (default: Settings › System).
    #[arg(long, value_enum)]
    pub region: Option<crate::glue::Region>,
    /// Fixed picture scale (240 lines * N, 4:3) and a window that fits it exactly; default: the
    /// 1280x800 design size with the largest whole-number picture that fits.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=10))]
    pub window_scale: Option<u32>,
    /// Start the game from save-state slot N (1-8); an empty or unreadable slot boots normally.
    #[arg(long, value_name = "N", requires = "rom", value_parser = clap::value_parser!(u8).range(1..=8))]
    pub slot: Option<u8>,
    /// Start the game from power-on, without the resume point. The resume point is kept;
    /// quitting this run replaces it as usual.
    #[arg(long, requires = "rom")]
    pub no_resume: bool,
    /// Borderless window covering the display, for this run only (nothing is saved).
    #[arg(long, conflicts_with = "window_scale")]
    pub fullscreen: bool,
    /// The pause menu's Quit exits the program (code 0) instead of returning to the library.
    #[arg(long)]
    pub exit_on_quit: bool,
    /// Extra library folder (repeatable). The folder of a disc given on the command line is
    /// always included.
    #[arg(long, value_name = "DIR")]
    pub library: Vec<PathBuf>,
    /// Do not open an audio device; pacing uses the wall clock only.
    #[arg(long)]
    pub no_audio: bool,
    /// Open the audio device but output silence.
    #[arg(long)]
    pub mute: bool,
    /// Disable frame pacing: run as fast as the host allows.
    #[arg(long)]
    pub fullspeed: bool,
    /// Quit after N emulated fields (automated smoke tests).
    #[arg(long, hide = true, value_name = "N")]
    pub exit_after: Option<u64>,
    /// Run without a window: `--frames` fields, then print the title, the time and the frame
    /// hash (peach-test's).
    #[arg(long)]
    pub headless: bool,
    /// Fields to run headless.
    #[arg(long, default_value_t = 60)]
    pub frames: u32,
    /// Headless: write the picture of the last field as a PNG at its own size.
    #[arg(long, value_name = "PNG")]
    pub dump: Option<PathBuf>,
}

impl Cli {
    /// The command-line game picks up where the last session quit: not when it starts from a
    /// slot, nor with `--no-resume`.
    pub fn offers_resume(&self) -> bool {
        self.slot.is_none() && !self.no_resume
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glue::Region;

    #[test]
    fn fps_is_the_field_rate() {
        assert!((fps() - 59.826).abs() < 1e-3, "{}", fps());
        let wide = (peach_core::vdp2::LINES_NTSC as u64 * peach_core::vdp2::LINE_CYCLES_352) as f64 / peach_core::CLOCK_352_NTSC as f64;
        assert!((wide - FIELD_SECS).abs() < 1e-6, "the 352 mode's field is as long");
        assert!((frame_period().as_secs_f64() - FIELD_SECS).abs() < 1e-9);
        assert_eq!(SCREEN, crate::ui::Screen { w: 256, h: 192 });
    }

    #[test]
    fn slot_flag_needs_a_disc_and_a_slot_in_range() {
        let cli = Cli::try_parse_from(["peach", "--slot", "3", "game.cue"]).unwrap();
        assert_eq!(cli.slot, Some(3));
        assert_eq!(Cli::try_parse_from(["peach", "game.cue"]).unwrap().slot, None);
        // Slot 9 is the resume point: the launcher can never ask for it.
        for bad in ["0", "9", "x"] {
            assert!(Cli::try_parse_from(["peach", "--slot", bad, "game.cue"]).is_err(), "--slot {bad}");
        }
        assert!(Cli::try_parse_from(["peach", "--slot", "2"]).is_err());
    }

    #[test]
    fn no_resume_needs_a_disc_and_turns_the_resume_offer_off() {
        assert!(Cli::try_parse_from(["peach", "game.cue"]).unwrap().offers_resume());
        let cli = Cli::try_parse_from(["peach", "game.cue", "--no-resume"]).unwrap();
        assert!(cli.no_resume && !cli.offers_resume());
        assert!(!Cli::try_parse_from(["peach", "--slot", "2", "game.cue"]).unwrap().offers_resume());
        let cli = Cli::try_parse_from(["peach", "game.cue", "--no-resume", "--fullscreen", "--exit-on-quit"]).unwrap();
        assert!(cli.fullscreen && cli.exit_on_quit && !cli.offers_resume());
        assert!(Cli::try_parse_from(["peach", "--no-resume"]).is_err());
    }

    #[test]
    fn couch_flags_parse() {
        let cli = Cli::try_parse_from(["peach", "game.cue", "--fullscreen", "--exit-on-quit", "--slot", "1"]).unwrap();
        assert!(cli.fullscreen && cli.exit_on_quit);
        assert!(Cli::try_parse_from(["peach", "game.cue", "--fullscreen", "--window-scale", "3"]).is_err());
    }

    #[test]
    fn region_flag_parses() {
        assert_eq!(Cli::try_parse_from(["peach", "game.cue"]).unwrap().region, None);
        for (arg, want) in [("auto", Region::Auto), ("j", Region::J), ("u", Region::U), ("e", Region::E)] {
            assert_eq!(Cli::try_parse_from(["peach", "--region", arg, "game.cue"]).unwrap().region, Some(want), "{arg}");
        }
        assert!(Cli::try_parse_from(["peach", "--region", "x", "game.cue"]).is_err());
    }

    #[test]
    fn headless_command_line_parses() {
        let c = Cli::parse_from(["peach", "--headless", "--frames", "120", "--dump", "out.png", "game.cue"]);
        assert!(c.headless);
        assert_eq!(c.frames, 120);
        assert_eq!(c.dump, Some(PathBuf::from("out.png")));
        assert_eq!(c.rom, Some(PathBuf::from("game.cue")));
        assert_eq!(Cli::parse_from(["peach", "--headless", "game.cue"]).frames, 60);
    }
}
