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
