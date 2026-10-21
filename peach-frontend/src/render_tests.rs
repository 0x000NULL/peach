//! Review renders: `cargo test -p peach-frontend -- render` writes PNGs of every screen under
//! `target/ui-renders/` (or `PEACH_UI_RENDERS`; never committed: a real game's picture is game
//! art) to compare with the mocks by eye, checks that none is blank, and prints each one's hash
//! (`peach_test::frame_hash` of the canvas). A hash is pinned in [`GOLDENS`] only after its
//! contact sheet has been reviewed; until then it is pending (None) and only printed.
//!
//! The game window uses a real game only when asked: `PEACH_ROM=<disc>` (read only, nothing is
//! written beside it; never set on CI). Otherwise Peach's VDP2 test disc stands in. Every time
//! the screens show is fixed (the slots' and the backup RAM's), so the renders do not change from
//! one run to the next.

#![cfg(test)]

use crate::config::{SCREEN_H, SCREEN_W};
use crate::glue::Console;
use crate::screens::game::{GameScreen, Mode, View};
use crate::settings::ScreenFit;
use crate::slots::SlotSet;
use crate::ui::{Canvas, Fonts};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// The renders' hashes, pinned after the contact-sheet review; None = pending.
pub const GOLDENS: &[(&str, Option<u64>)] = &[
    ("01-library", Some(0xbfe60f3f635d997c)),
    ("01-library-960", Some(0xe0830316dcc499fc)),
    ("01-library-unreadable", Some(0x3f8ad9c2a4dce2c5)),
    ("01-library-empty", Some(0xdcc555ac2aa4da09)),
    ("01-library-empty-nofolder", Some(0x5616f0e8eabde344)),
    ("02-playing", Some(0x5901ae570bb3338e)),
    ("02-playing-960", Some(0x2666d9a48ec0bc1c)),
    ("02-playing-fill", Some(0xaaa296354fedb0b7)),
    ("02-paused", Some(0x59b378a8f084524c)),
    ("02-paused-960", Some(0x2cd575e21e3a45f1)),
    ("02-paused-noqueue", Some(0xbed381ae04c30bfc)),
    ("02-resume", Some(0x3c929d1e6ba1a65f)),
    ("03-save-states", Some(0x841c873a5da43d15)),
    ("03-save-states-dialog", Some(0x32304d628dbd59c6)),
    ("03-save-states-scrolled", Some(0x88c53530b60b29ba)),
    ("03-save-states-960", Some(0xf0ab8d1bb8a41795)),
    ("04-settings-controls", Some(0x1bd3cc535bc31041)),
    ("04-settings-system", Some(0xb97da21d19826edb)),
    ("04-settings-saves", Some(0x7aaaeacd411725b5)),
    ("04-settings-960-controls", Some(0x03ed8a67bd15c0c8)),
    ("04-settings-960-system", Some(0xfc0a4aea760521ba)),
    ("04-settings-rebind", Some(0xc5ea98d8777d899b)),
    ("04-settings-ports", Some(0x65bad8a030baec99)),
    ("04-settings-system-debug", Some(0x51e3957580535cb9)),
];

/// A fixed moment for the screens' times (2026-09-21, never "today").
pub fn fixed_time() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000)
}

/// Freezes the screens' "now" (basket-ui's test clock, this thread) at 2026-10-18 00:00 UTC, 27
/// days after `fixed_time`, and formats their times in UTC: without it they are local times
/// against the real clock, so a golden depends on the machine's time zone (Windows in Pacific
/// time drew other hours than the Linux runners) and on the year.
pub fn freeze_clock() {
    basket_ui::fmt::test_clock::freeze(1_792_281_600);
}

pub fn out_dir() -> PathBuf {
    let d = match std::env::var_os("PEACH_UI_RENDERS") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("target").join("ui-renders"),
    };
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 256x192 BGR555 test picture: diagonal colour bands that differ by `seed`.
pub fn test_frame(seed: u16) -> Vec<u16> {
    (0..SCREEN_W * SCREEN_H)
        .map(|i| {
            let (x, y) = ((i % SCREEN_W) as u16, (i / SCREEN_W) as u16);
            let r = (x / 8 + seed * 7) & 0x1F;
            let g = (y / 6 + seed * 3) & 0x1F;
            let b = ((x + y) / 14 + seed * 11) & 0x1F;
            r | g << 5 | b << 10
        })
        .collect()
}

/// The canvas's hash: `peach_test::frame_hash` of its RGBA.
pub fn canvas_hash(cv: &Canvas) -> u64 {
    peach_test::frame_hash(cv.width() as u32, cv.height() as u32, cv.pix.data())
}

/// Write `cv` as `<out_dir>/<name>.png`, check it is not blank (many colours, and no colour
/// covering nearly everything), print its hash, and check it against its golden once pinned.
pub fn save_and_check(name: &str, cv: &Canvas) {
    let path = out_dir().join(format!("{name}.png"));
    cv.save_png(&path).unwrap();
    let (w, h) = (cv.width() as u32, cv.height() as u32);
    let mut counts = std::collections::HashMap::new();
    for y in (0..h).step_by(3) {
        for x in (0..w).step_by(3) {
            *counts.entry(cv.pixel(x, y)).or_insert(0usize) += 1;
        }
    }
    let total: usize = counts.values().sum();
    let top = counts.values().copied().max().unwrap_or(0);
    assert!(counts.len() > 8, "{name}: only {} colours", counts.len());
    assert!(top * 100 < total * 98, "{name}: one colour covers {top} of {total} samples");
    let hash = canvas_hash(cv);
    let golden = GOLDENS.iter().find(|(n, _)| *n == name);
    assert!(golden.is_some(), "{name}: not in GOLDENS");
    match golden.and_then(|(_, g)| *g) {
        Some(want) => assert_eq!(hash, want, "{name}: the render changed ({hash:016x}): new contact sheet"),
        None => println!("render {name} {hash:016x} (pending) {}", path.display()),
    }
}

/// The game to show: `PEACH_ROM` when set, else the VDP2 test disc, run for `frames`.
pub fn sample_game(frames: u32) -> (Console, String) {
    let candidates: Vec<PathBuf> = std::env::var_os("PEACH_ROM").map(PathBuf::from).into_iter().collect();
    for p in candidates {
        if let Ok(mut c) = Console::open(&p) {
            for _ in 0..frames {
                c.run_frame();
            }
            return (c, crate::app::game_title(&p));
        }
    }
    let mut c = crate::glue::tests::console();
    for _ in 0..frames.min(40) {
        c.run_frame();
    }
    (c, "VDP2 Test".to_string())
}

pub fn slots_with_two() -> SlotSet {
    let mut set = SlotSet { slots: vec![None; 8] };
    for (n, seed, ago) in [(1u8, 0u16, 600u64), (2, 3, 3 * 86_400)] {
        set.set(crate::slots::SlotMeta {
            slot: n,
            path: PathBuf::from(format!("game.s{n}.state")),
            frame: 1000 * n as u64,
            saved_at: fixed_time() - Duration::from_secs(ago),
            play_secs: 60,
            core_ver: crate::glue::STATE_VERSION,
            emulator: "test".into(),
            size: 1,
            frame_full: test_frame(seed),
            broken: None,
        });
    }
    set
}

/// The game window's faces, at the 1280x800 design size and the 960x640 minimum.
#[test]
fn render_game_window() {
    let (c, title) = sample_game(600);
    let slots = slots_with_two();
    let mut s = GameScreen::new();
    let mut cv = Canvas::new(1280, 800, Fonts::new());
    let shots: [(&str, Mode, ScreenFit, bool); 5] = [
        ("02-playing", Mode::Playing, ScreenFit::Integer, true),
        ("02-playing-fill", Mode::Playing, ScreenFit::Fill, true),
        ("02-paused", Mode::Paused, ScreenFit::Integer, true),
        ("02-paused-noqueue", Mode::Paused, ScreenFit::Integer, false),
        ("02-resume", Mode::Resume, ScreenFit::Integer, true),
    ];
    let resume: Vec<u32> = crate::pixels::bgr555_frame_0rgb(&test_frame(9));
    for (name, mode, fit, queue) in shots {
        s.mode = mode.clone();
        let (f, fw, fh) = c.frame();
        let (p, w, h) = if mode == Mode::Resume { (&resume[..], SCREEN_W, SCREEN_H) } else { (f, fw, fh) };
        let view = View {
            pic: p,
            pic_w: w,
            pic_h: h,
            game: &title,
            fps: 59.83,
            queue,
            slots: &slots,
            slot: 1,
            fast: false,
            ff_label: "2×",
            fit,
            fixed_scale: None,
            save_written: Some(fixed_time()),
            toast: None,
            fullscreen: false,
        };
        s.render(&mut cv, &view);
        save_and_check(name, &cv);
        if name == "02-paused" || name == "02-playing" {
            let mut small = Canvas::new(960, 640, Fonts::new());
            s.render(&mut small, &view);
            save_and_check(&format!("{name}-960"), &small);
        }
    }
}
