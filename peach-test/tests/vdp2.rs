//! VDP2's test screen: `vdp2test` (tests/roms/vdp2test, ours) sets up the back screen and NBG0-NBG3;
//! these pixels follow from its setup (see the program's header comment), and the picture is
//! pinned as a golden after the contact-sheet review.

use peach_core::{Picture, Saturn};

fn boot() -> Saturn {
    let disc = peach_test::own_roms().join("vdp2test.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    // one more field with the display on
    s.run_frame();
    s
}

fn px(p: &Picture, x: usize, y: usize) -> [u8; 3] {
    let i = (y * p.width as usize + x) * 4;
    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
}

/// RGB555 widened as VDP2 outputs it (three 0 bits below each component).
fn c(r: u8, g: u8, b: u8) -> [u8; 3] {
    [r << 3, g << 3, b << 3]
}

#[test]
fn the_test_screen() {
    let s = boot();
    let p = s.picture();
    assert_eq!((p.width, p.height), (320, 224));
    let back = c(0, 0, 8);
    let red = c(31, 0, 0);
    let green = c(0, 31, 0);
    // NBG0's checkerboard over the back screen
    assert_eq!(px(&p, 0, 0), red);
    assert_eq!(px(&p, 8, 0), back);
    assert_eq!(px(&p, 8, 8), red);
    // NBG1's band (priority 4) over NBG0 (3): the gradient, color RAM 110h + dot
    assert_eq!(px(&p, 0, 40), c(0, 3, 31));
    assert_eq!(px(&p, 13, 40), c(0, 23, 11));
    assert_eq!(px(&p, 319, 95), c(0, 31, 3));
    // NBG2's 2x2 character at character (10, 5) over NBG1 (priority 5): its four cells
    assert_eq!(px(&p, 165, 85), c(31, 31, 0));
    assert_eq!(px(&p, 172, 85), c(0, 31, 31));
    assert_eq!(px(&p, 165, 93), c(31, 0, 31));
    assert_eq!(px(&p, 172, 93), c(31, 31, 31));
    assert_eq!(px(&p, 181, 85), c(0, 23, 11), "beside it NBG1 shows");
    // NBG3 (priority 2, scrolled 4 down) under NBG0's solid squares, over the back screen
    assert_eq!(px(&p, 8, 160), green);
    assert_eq!(px(&p, 0, 160), red);
    assert_eq!(px(&p, 16, 156), green, "row 20 starts at line 156");
    assert_eq!(px(&p, 16, 155), back);
    assert_eq!(px(&p, 16, 220), back);
    // the golden (approved 2026-10-18)
    let hash = peach_test::frame_hash(p.width, p.height, &p.rgba);
    assert_eq!(format!("{hash:016x}"), GOLDEN, "vdp2test's picture changed: new contact sheet");
}

const GOLDEN: &str = "02c441fb7b864ab8";

/// `spritetest`: VDP1's sprites in VDP2's priority order (see the program's header comment).
#[test]
fn sprites_sort_against_the_scroll_screens() {
    let disc = peach_test::own_roms().join("spritetest.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    s.run_frame();
    let p = s.picture();
    let (back, red) = (c(0, 0, 8), c(31, 0, 0));
    let (yellow, cyan, magenta) = (c(31, 31, 0), c(0, 31, 31), c(31, 0, 31));
    // A (priority 5) covers NBG0's red and transparent cells alike
    assert_eq!(px(&p, 44, 44), yellow);
    assert_eq!(px(&p, 52, 44), yellow);
    assert_eq!(px(&p, 119, 119), yellow);
    // B (priority 2) shows only through NBG0's transparent cells
    assert_eq!(px(&p, 164, 44), cyan, "cell (20, 5) is transparent");
    assert_eq!(px(&p, 172, 44), red, "cell (21, 5) is solid");
    // C: an RGB dot (SPCLMD = 1) at priority register 0
    assert_eq!(px(&p, 44, 144), magenta);
    // away from the sprites: NBG0 over the back screen, the 0000h erase is no sprite
    assert_eq!(px(&p, 300, 200), red);
    assert_eq!(px(&p, 308, 200), back);
    assert_eq!(px(&p, 120, 120), red, "just past A: cell (15, 15) is solid");
    assert_eq!(px(&p, 128, 120), back, "cell (16, 15) is transparent");
    golden(&p, "spritetest", "b9e9957e0375b84a");
}

/// `vdp2fx`: a transparency window, a color calculation window and a blend (see the program's
/// header comment). No golden yet: pixels only.
#[test]
fn windows_and_color_calculation() {
    let disc = peach_test::own_roms().join("vdp2fx.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    let p = s.picture();
    let (red, green) = (c(31, 0, 0), c(0, 31, 0));
    // red over green at ratio 15: (31 - 15) / 32 of each (p.238)
    let blend = [124, 124, 0];
    assert_eq!(px(&p, 0, 0), blend, "a solid NBG0 cell, blended");
    assert_eq!(px(&p, 8, 0), green, "a transparent NBG0 cell");
    assert_eq!(px(&p, 224, 0), blend);
    // W0 (dots 80-239, lines 56-167) makes NBG0 transparent inside, borders included
    assert_eq!(px(&p, 88, 56), green, "cell (11, 7) is solid, but inside W0");
    assert_eq!(px(&p, 80, 64), green, "cell (10, 8): the left border");
    assert_eq!(px(&p, 72, 72), blend, "cell (9, 9): just outside");
    assert_eq!(px(&p, 88, 168), blend, "cell (11, 21): below W0");
    // W1 (dots 240-319) turns color calculation off: NBG0's red alone
    assert_eq!(px(&p, 240, 0), red);
    assert_eq!(px(&p, 248, 8), red);
    assert_eq!(px(&p, 248, 0), green);
    golden(&p, "vdp2fx", "db7fbdb878134dc7");
}

/// `rastertest`: a register change mid-field shows from the next line (lines are drawn at their
/// own H-blank-in).
#[test]
fn a_mid_field_change_shows_from_the_next_line() {
    let disc = peach_test::own_roms().join("rastertest.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    let p = s.picture();
    let (blue, orange) = (c(0, 0, 24), c(31, 16, 0));
    assert_eq!(px(&p, 10, 0), blue);
    assert_eq!(px(&p, 10, 98), blue, "Timer 0 fires at the H-blank-in that ends line 98");
    assert_eq!(px(&p, 10, 99), orange);
    assert_eq!(px(&p, 300, 223), orange);
    golden(&p, "rastertest", "cb60785bfe0ac6ab");
}

/// `rotatetest`: RBG0 as a floor turned 30 degrees in perspective (per-line coefficients) and
/// NBG0 with line scroll above it (see the program's header comment). Pixels computed from the
/// program's setup, and the golden (contact sheet approved 2026-10-18).
#[test]
fn a_rotated_floor_and_line_scroll() {
    let disc = peach_test::own_roms().join("rotatetest.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    let p = s.picture();
    if let Ok(dir) = std::env::var("PEACH_VDP2_PNG") {
        peach_test::write_png(std::path::Path::new(&dir).join("rotatetest.png").as_path(), p.width, p.height, &p.rgba).unwrap();
    }
    assert_eq!((p.width, p.height), (320, 224));
    // NBG0 on lines 0-55, where RBG0's coefficients are transparent: dot x of line L shows the
    // stripe of map dot x + tri(L)
    let tri = |l: usize| if l % 16 < 8 { l % 16 } else { 16 - l % 16 };
    let (sky, sky2) = (c(12, 20, 31), c(28, 28, 31));
    for (x, l) in [(0, 0), (3, 3), (5, 8), (4, 12), (100, 30), (319, 55)] {
        let want = if (x + tri(l)) / 8 % 2 == 1 { sky2 } else { sky };
        assert_eq!(px(&p, x, l), want, "NBG0 at ({x}, {l})");
    }
    // RBG0 from line 56 (§6.1 p.147): k = (64 << 16) / (V - 48) as 16.16,
    // X = k(cos(H - 160) + 128) + 1024, Y = k((H - 160) / 2 - 256 cos) + 1024, cos = 887/1024;
    // a 32-dot checkerboard, yellow where X / 32 + Y / 32 is even. Dots within a dot of a
    // square's edge are skipped: the manual does not give the hardware's rounding
    let (yellow, grey) = (c(31, 24, 0), c(8, 8, 8));
    let cos = 887.0 / 1024.0;
    let near = |v: f64| {
        let m = v.rem_euclid(32.0);
        !(1.0..=31.0).contains(&m)
    };
    let mut checked = 0;
    for l in (56..224).step_by(3) {
        let k = ((64u32 << 16) / (l as u32 - 48)) as f64 / 65536.0;
        for h in (0..320).step_by(7) {
            let hc = h as f64 - 160.0;
            let x = k * (cos * hc + 128.0) + 1024.0;
            let y = k * (hc / 2.0 - 256.0 * cos) + 1024.0;
            if near(x) || near(y) {
                continue;
            }
            let odd = ((x / 32.0).floor() as i64 + (y / 32.0).floor() as i64) & 1 == 1;
            assert_eq!(px(&p, h, l), if odd { grey } else { yellow }, "RBG0 at ({h}, {l}): map ({x:.1}, {y:.1})");
            checked += 1;
        }
    }
    assert!(checked > 1000, "{checked} dots checked");
    golden(&p, "rotatetest", "3c652d59136332bc");
}

/// `vdp2zoom`: NBG0 reduced to a quarter across its 2 x 4-plane map (NBG2 hidden), NBG1 with
/// mosaic (see the program's header comment). Pixels computed from the setup, and the golden
/// (contact sheet approved 2026-10-18).
#[test]
fn quarter_reduction_and_mosaic() {
    let disc = peach_test::own_roms().join("vdp2zoom.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    let p = s.picture();
    if let Ok(dir) = std::env::var("PEACH_VDP2_PNG") {
        peach_test::write_png(std::path::Path::new(&dir).join("vdp2zoom.png").as_path(), p.width, p.height, &p.rgba).unwrap();
    }
    assert_eq!((p.width, p.height), (320, 224));
    let mut checked = 0;
    for y in 0..224 {
        for x in (0..320).step_by(3) {
            let want = if x - x % 5 < 160 {
                // NBG0: map dot 4x, cell column (4x / 8) & 7; map row 912 + y, page 0 above
                // row 1024 (NBG0's planes) and page 1 below (NBG2's)
                let k = ((4 * x / 8) & 7) as u8 + 1;
                if 912 + y < 1024 { c(4 * k - 1, 0, 0) } else { c(0, 4 * k - 1, 0) }
            } else {
                // NBG1 through the mosaic: the area's top-left dot (5 across, 4 down)
                let (mx, my) = (x - x % 5, y - y % 4);
                let k = ((mx % 8 + my % 8) & 7) as u8 + 1;
                c(31, 31, 4 * k - 1)
            };
            assert_eq!(px(&p, x, y), want, "({x}, {y})");
            checked += 1;
        }
    }
    assert!(checked > 20000);
    golden(&p, "vdp2zoom", "d5278ebe716bb932");
}

/// Double-density interlace: `vdp2ilace`'s woven 320 x 448 frame, every dot as its setup says
/// (see the program's header comment): the back screen's 448-line table, NBG0's cells over all
/// 448 lines, and W0's vertical range in field lines. The frame is the last two fields woven,
/// so once both fields have been drawn it is the same whichever field ends the frame.
#[test]
fn double_density_interlace() {
    let disc = peach_test::own_roms().join("vdp2ilace.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..60 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    s.run_frame();
    s.run_frame();
    let p = s.picture();
    assert_eq!((p.width, p.height), (320, 448));
    let red = c(31, 0, 0);
    for line in 0..448usize {
        let back = if line & 1 == 1 { c((line >> 4) as u8, 0, 8) } else { c(0, (line >> 4) as u8, 8) };
        for x in 0..320usize {
            let (cx, cy) = (x / 8, line / 8);
            let cell = cx == 0 || cx == 39 || cy == 0 || cy == 55 || cx == cy * 39 / 55;
            let window = (160..=319).contains(&x) && (50..=99).contains(&(line >> 1));
            let want = if cell && !window { red } else { back };
            assert_eq!(px(&p, x, line), want, "dot ({x}, {line})");
        }
    }
    // the next field (the other parity) ends a frame woven from the same two pictures
    s.run_frame();
    assert!(s.picture() == p, "the woven frame depends on the field that ends it");
    let hash = peach_test::frame_hash(p.width, p.height, &p.rgba);
    eprintln!("vdp2ilace: xxh3 {hash:016x}");
    if let Some(want) = ILACE_GOLDEN {
        assert_eq!(format!("{hash:016x}"), want, "vdp2ilace's picture changed: new contact sheet");
    }
}

/// vdp2ilace's woven frame (any frame from the second double-density field on), pinned after
/// the contact-sheet review (approved 2026-10-20).
const ILACE_GOLDEN: Option<&str> = Some("87f6718cd3fc5059");

/// The render worker gives the same pictures as drawing on the emulation thread, field after
/// field, including mid-field changes and the sprite layer.
#[test]
fn the_worker_draws_what_the_emulation_thread_draws() {
    for name in ["rastertest", "spritetest", "vdp2test", "vdp1test", "vdp2fx", "rotatetest", "vdp2zoom", "vdp2ilace"] {
        let disc = peach_test::own_roms().join(format!("{name}.cue"));
        let mut threaded = peach_test::open(&disc).unwrap();
        let mut here = peach_test::open(&disc).unwrap();
        here.without_worker();
        for f in 0..12 {
            threaded.run_frame();
            here.run_frame();
            assert!(threaded.picture() == here.picture(), "{name} frame {f}");
        }
    }
}

/// A pinned picture (contact sheets approved 2026-10-18).
fn golden(p: &Picture, name: &str, want: &str) {
    let hash = peach_test::frame_hash(p.width, p.height, &p.rgba);
    assert_eq!(format!("{hash:016x}"), want, "{name}'s picture changed: new contact sheet");
}
