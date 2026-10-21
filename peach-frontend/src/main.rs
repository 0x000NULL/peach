//! Peach: Fruit Basket No. 13, a Sega Saturn emulator. The desktop player for peach-core: minifb
//! window, cpal audio, gilrs gamepads, the software picture (VDP1 and VDP2 on the CPU) scaled into
//! a fixed 4:3 rectangle, and the GUI of the Fruit Basket emulators (library, the game window with
//! its pause panel, save states, settings) on the shared `fruit-basket` crates, ported from
//! Mango's (itself Starfruit's).
//!
//! Layout: `app` (screens and the game session), `runner` (the frame queue: emulation on its own
//! thread up to 2 fields ahead of the display), `ui` (basket-ui: window-resolution rendering),
//! `window` (minifb, input snapshot, full screen), `input` (the two control ports: the Saturn pad
//! or the analog device, which ports are plugged in), `glue` (peach-core behind the generic traits: the
//! 4:3 picture, compressed save states, the region), `bup` (the backup RAM's file), `sound` (the
//! SCSP's 44.1 kHz to the output's rate), `pixels` (BGR555 and the brand marks), `debug_ui`
//! (hotkeys, register dump, screenshots, title bar), `config` (CLI + constants).
//!
//! `--headless --frames N [--dump out.png] <disc>` runs without a window and prints
//! `<title>: <N> frames in <secs> s, <w>x<h> hash <hash>` (peach-test's run, frame_hash and
//! write_png). Exit status: 0 ok, 2 error.
//!
//! Default keys (port 1, Plum's layout): Z=A X=B C=C A=X S=Y D=Z Q=L W=R Enter=START, the arrows the
//! D-pad (on the analog device they push the stick; Left Shift: half way). Esc pause; F5 save state; F7 load state; Tab
//! fast forward; F11 full screen; F2 save states; F4 reset; F6 write the backup RAM now; N field
//! step (paused); F10 dump registers; F12 screenshot. Gamepad by position (Plum's and CORE-ABI
//! v1.8's): West=A South=B East=C, left bumper=X North=Y right bumper=Z, the triggers L and R (the
//! right one analog on the analog device), the left stick the D-pad (the analog stick on the
//! analog device), D-pad, Start. Keys and pad
//! buttons are rebindable in Settings.
//!
//! Two players: the keyboard and the first gamepad are player 1, the second gamepad player 2
//! (`gamepad_ports` in the settings file pins pads to players by gilrs UUID); a pad is plugged
//! into port 2 while a gamepad is assigned to it and the port's type (Settings) is not None.
//!
//! The backup RAM is `<data dir>/peach/internal.bup` (`%APPDATA%\peach` on Windows), one for every
//! game. Nothing is written beside the discs but the save states the launcher contract names there
//! (`<stem>.sN.state`/`.png`). Loading a state never takes the backup RAM back in time.

mod affinity;
mod app;
mod brand;
mod bup;
mod config;
mod debug_ui;
mod glue;
mod input;
mod pixels;
mod render_tests;
mod runner;
mod screens;
mod settings;
mod sound;
mod window;

// the generic half of the frontend (fruit-basket), under the module names Crabapple uses
use basket_app::{audio, icon, library, pacing, prefs, saves, slots};
use basket_ui as ui;

use anyhow::{Result, anyhow};
use clap::{CommandFactory, FromArgMatches};
use config::Cli;
use std::process::ExitCode;
use std::time::Instant;

/// macOS: ask the scheduler for the performance cores. The emulation runs on this thread (and
/// the frame queue's), and at the default QoS it can be parked on an efficiency core or preempted
/// for tens of milliseconds.
#[cfg(target_os = "macos")]
fn performance_cores() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    // SAFETY: plain FFI call on the current thread with constant arguments.
    let r = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    if r != 0 {
        eprintln!("warning: could not raise the thread's QoS ({r})");
    }
}

fn main() -> ExitCode {
    // Before any thread exists: every thread started later inherits it.
    let cpus = affinity::describe(affinity::pin());
    eprintln!("peach: {cpus}");
    #[cfg(target_os = "macos")]
    performance_cores();
    // `--version` shows the CPU choice too (a bug report's first line).
    let version: &'static str = Box::leak(format!("{} ({cpus})", env!("CARGO_PKG_VERSION")).into_boxed_str());
    let cli = match Cli::from_arg_matches(&Cli::command().version(version).get_matches()) {
        Ok(c) => c,
        Err(e) => e.exit(),
    };
    let r = if cli.headless { headless(&cli) } else { run(&cli) };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("peach: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `--headless`: run the disc for `--frames` fields with no input, print the title, the time and
/// the frame hash, optionally dump the picture.
fn headless(cli: &Cli) -> Result<()> {
    let disc = cli.rom.as_ref().ok_or_else(|| anyhow!("--headless needs a disc image"))?;
    let start = Instant::now();
    let saturn = if cli.region.is_some_and(|r| r.area().is_some()) {
        // the region asked for, set at boot as a game session does
        let mut c = glue::Console::open_with(disc, glue::Options { region: cli.region.unwrap_or_default(), ..glue::Options::standard() })?;
        for _ in 0..cli.frames {
            c.saturn.run_frame();
        }
        c.saturn
    } else {
        peach_test::run(disc, cli.frames)?
    };
    let secs = start.elapsed().as_secs_f64();
    let pic = saturn.picture();
    let hash = peach_test::frame_hash(pic.width, pic.height, &pic.rgba);
    let title = saturn.ip().map_or(String::new(), |h| h.title.clone());
    println!("{title}: {} frames in {secs:.3} s, {}x{} hash {hash:016x}", saturn.frame(), pic.width, pic.height);
    if let Some(p) = &cli.dump {
        peach_test::write_png(p, pic.width, pic.height, &pic.rgba)?;
    }
    Ok(())
}

/// The windowed player.
fn run(cli: &Cli) -> Result<()> {
    let mut app = app::App::new(cli)?;
    let (w, h) = app.initial_window_size();
    let title = match &app.session {
        Some(s) => s.title(),
        None => config::APP_NAME.to_string(),
    };
    if app.session.is_none() {
        println!("library: {} folder(s)", app.library.folders().len());
    }
    let mut video = if cli.fullscreen { window::Video::new_fullscreen(&title, w, h)? } else { window::Video::new(&title, w, h)? };
    video.set_brand_icon(app::App::cache_dir().as_deref());
    let (vw, vh) = video.size();
    println!("window: {vw}x{vh}{}", if cli.fullscreen { " (fullscreen)" } else { "" });
    let mut pads = basket_app::pads::Gamepads::new(app.settings.ports());
    let mut watch = crate::input::PadWatch::new(app.settings.ports());

    while video.is_open() && !app.quit {
        let polls = pads.poll_ports(&[&app.padmap; crate::input::PORTS]);
        for port in 0..crate::input::PORTS {
            app.pad_axes[port] = pads.axes(port);
            app.pad_masks[port] = polls.get(port).map(|p| p.mask).unwrap_or(0);
        }
        app.pad_watch = watch.poll();
        let input = video.gather_input(&app.keymap, &polls, Instant::now());
        app.update(&input, &video)?;
        if app.quit {
            break;
        }
        if app.fullscreen_request {
            app.fullscreen_request = false;
            let on = !video.is_fullscreen();
            if let Err(e) = video.set_fullscreen(on) {
                eprintln!("full screen: {e:#}");
            }
        }
        if app.settings_dirty {
            app.apply_settings();
            pads.set_ports(app.settings.ports());
            watch.set_ports(app.settings.ports());
        }
        app.render(&mut video)?;
        app.pace();
    }
    let size = video.windowed_size();
    app.shutdown(size);
    Ok(())
}
