//! VDP1's command list through our own program (tests/roms/vdp1test): it draws every part at
//! each frame change and waits for the end bit; here the displayed framebuffer is checked pixel
//! by pixel against the rules in `peach-core/src/vdp1/draw.rs`. The colors and patterns are
//! the program's.

use peach_core::Saturn;

const BG: u16 = 0x9084;
const RED: u16 = 0x801F;
const GREEN: u16 = 0x83E0;
const BLUE: u16 = 0xFC00;
const WHITE: u16 = 0xFFFF;
const GREY: u16 = 0xC210;

fn rgb_pat(x: u16, y: u16) -> u16 {
    0x8000 | (2 * x) | (4 * y) << 5 | (x + y) << 10
}

fn average(a: u16, b: u16) -> u16 {
    let ch = |s: u16| (((a >> s & 31) + (b >> s & 31)) >> 1) << s;
    0x8000 | ch(0) | ch(5) | ch(10)
}

fn run() -> Saturn {
    let disc = peach_test::own_roms().join("vdp1test.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    // two more frame changes: the displayed buffer is a whole drawing over the erased background
    s.run_frame();
    s.run_frame();
    s
}

fn px(s: &Saturn, x: usize, y: usize) -> u16 {
    let fb = s.bus.vdp1.display();
    let i = 2 * (y * 512 + x);
    u16::from_be_bytes([fb[i], fb[i + 1]])
}

#[test]
fn vdp1test_draws_every_part() {
    let s = run();
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);

    // background (erase/write) and the polygon under the half-transparent one
    assert_eq!(px(&s, 300, 200), BG);
    assert_eq!(px(&s, 10, 10), RED);
    assert_eq!(px(&s, 35, 25), average(BLUE, RED), "half-transparent over the polygon");
    assert_eq!(px(&s, 65, 35), average(BLUE, BG), "half-transparent over the background");
    // normal sprites in four color modes
    assert_eq!((px(&s, 60, 10), px(&s, 75, 17)), (rgb_pat(0, 0), rgb_pat(15, 7)));
    assert_eq!((px(&s, 90, 10), px(&s, 91, 10), px(&s, 105, 17)), (0x0101, 0x0102, 0x0100 | (22 % 14 + 1)));
    let lut = |i: u16| 0x8000 | i << 10 | (15 - i);
    assert_eq!((px(&s, 120, 10), px(&s, 121, 10)), (lut(1), lut(2)));
    assert_eq!((px(&s, 140, 10), px(&s, 141, 11)), (0x0280, 0x0289));
    // scaled: twice the character
    assert_eq!((px(&s, 60, 40), px(&s, 62, 40), px(&s, 91, 55)), (rgb_pat(0, 0), rgb_pat(1, 0), rgb_pat(15, 7)));
    // distorted: vertex A carries texel (0, 0)
    assert_eq!(px(&s, 200, 10), rgb_pat(0, 0));
    // line and polyline
    assert_eq!((px(&s, 10, 60), px(&s, 100, 90)), (WHITE, WHITE));
    assert_eq!((px(&s, 110, 60), px(&s, 150, 90), px(&s, 130, 75)), (GREEN, GREEN, BG));
    // Gouraud: A neutral, B red +0Fh, D blue +0Fh
    assert_eq!(px(&s, 10, 100), GREY);
    assert_eq!(px(&s, 73, 100), (GREY & !31) | 31);
    assert_eq!(px(&s, 10, 163), (GREY & !(31 << 10)) | 31 << 10);
    // user clipping, inside mode
    assert_eq!((px(&s, 200, 100), px(&s, 239, 139)), (BLUE, BLUE));
    assert_eq!((px(&s, 199, 100), px(&s, 240, 139), px(&s, 180, 80)), (BG, BG, BG));

    let (w, h) = (320usize, 224usize);
    let mut rgba = vec![0u8; w * h * 4];
    {
        for y in 0..h {
            for x in 0..w {
                let c = px(&s, x, y);
                let o = 4 * (y * w + x);
                let (r, g, b) = if c & 0x8000 != 0 {
                    let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
                    (e(c), e(c >> 5), e(c >> 10))
                } else {
                    // a color bank code: shown as grey by its low byte
                    let v = c as u8;
                    (v, v, v)
                };
                rgba[o..o + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    if let Ok(dir) = std::env::var("PEACH_VDP1_PNG") {
        peach_test::write_png(std::path::Path::new(&dir).join("vdp1test.png").as_path(), w as u32, h as u32, &rgba).unwrap();
    }
    // the golden: the displayed framebuffer's 320 x 224 as the contact sheet showed it
    // (approved 2026-10-18)
    let hash = peach_test::frame_hash(w as u32, h as u32, &rgba);
    assert_eq!(format!("{hash:016x}"), GOLDEN, "vdp1test's picture changed: new contact sheet");
}

const GOLDEN: &str = "2af0a197e70cd5fc";

/// vdp1cover's shapes (tests/roms/vdp1cover/main.c): the vertices A, B, C, D and the color.
const COVER_SHAPES: [([(i32, i32); 4], u16); 11] = [
    ([(10, 10), (60, 14), (55, 70), (8, 50)], 0x801F),
    ([(80, 10), (140, 40), (100, 30), (80, 80)], 0x83E0),
    ([(160, 10), (220, 70), (220, 10), (160, 70)], 0xFC00),
    ([(240, 10), (300, 10), (270, 60), (270, 60)], 0x83FF),
    ([(10, 100), (10, 100), (70, 130), (70, 130)], 0xFFE0),
    ([(90, 100), (90, 100), (90, 100), (90, 100)], 0xFC1F),
    ([(110, 95), (112, 95), (140, 200), (138, 200)], 0xC210),
    ([(160, 100), (300, 102), (300, 103), (160, 101)], 0xFFFF),
    ([(-20, 140), (25, 150), (30, 175), (-10, 180)], 0xA94A),
    ([(160, 115), (280, 125), (270, 195), (165, 190)], 0x8210),
    ([(290, 200), (340, 210), (330, 240), (280, 232)], 0xC01F),
];

/// docs/VDP1.md's rule, from that text alone: the pixels a quadrangle covers, before clipping.
fn written_rule(q: [(i32, i32); 4]) -> std::collections::HashSet<(i32, i32)> {
    // `p + (q - p)·k/m`, each coordinate rounded half up, as an exact rational
    fn point(p: (i32, i32), q: (i32, i32), k: i64, m: i64) -> (i32, i32) {
        if m == 0 {
            return p;
        }
        let round = |a: i32, b: i32| (2 * (a as i64 * m + (b - a) as i64 * k) + m).div_euclid(2 * m) as i32;
        (round(p.0, q.0), round(p.1, q.1))
    }
    let steps = |p: (i32, i32), q: (i32, i32)| ((q.0 - p.0).abs().max((q.1 - p.1).abs())) as i64;
    let [a, b, c, d] = q;
    let n = steps(a, d).max(steps(b, c)) + 1;
    let mut cover = std::collections::HashSet::new();
    for i in 0..n {
        let (l, r) = (point(a, d, i, n - 1), point(b, c, i, n - 1));
        let m = steps(l, r);
        let mut last: Option<(i32, i32)> = None;
        for k in 0..=m {
            let p = point(l, r, k, m);
            if let Some(o) = last
                && o.0 != p.0
                && o.1 != p.1
            {
                cover.insert((p.0, o.1));
            }
            cover.insert(p);
            last = Some(p);
        }
    }
    cover
}

/// vdp1cover: every distorted sprite covers exactly the written rule's pixels inside the
/// program's 320 x 224 system clip, through the program's own command list.
#[test]
fn vdp1cover_matches_the_written_rule() {
    let disc = peach_test::own_roms().join("vdp1cover.cue");
    let mut s = peach_test::open(&disc).unwrap();
    for _ in 0..30 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
    }
    s.run_frame();
    s.run_frame();
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    let (w, h) = (320usize, 224usize);
    for (q, color) in COVER_SHAPES {
        let want: std::collections::HashSet<(i32, i32)> =
            written_rule(q).into_iter().filter(|&(x, y)| (0..w as i32).contains(&x) && (0..h as i32).contains(&y)).collect();
        assert!(!want.is_empty(), "{q:?} has pixels on screen");
        for y in 0..h {
            for x in 0..w {
                let drawn = px(&s, x, y) == color;
                assert_eq!(drawn, want.contains(&(x as i32, y as i32)), "{q:?} ({color:04X}): pixel {x},{y}");
            }
        }
    }
    // the rest is the erased background
    let shapes: std::collections::HashSet<u16> = COVER_SHAPES.iter().map(|s| s.1).collect();
    for y in 0..h {
        for x in 0..w {
            let c = px(&s, x, y);
            assert!(c == BG || shapes.contains(&c), "pixel {x},{y} is {c:04X}");
        }
    }
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let c = px(&s, x, y);
            let e = |v: u16| ((v & 31) << 3 | (v & 31) >> 2) as u8;
            rgba[4 * (y * w + x)..4 * (y * w + x) + 4].copy_from_slice(&[e(c), e(c >> 5), e(c >> 10), 255]);
        }
    }
    if let Ok(dir) = std::env::var("PEACH_VDP1_PNG") {
        peach_test::write_png(std::path::Path::new(&dir).join("vdp1cover.png").as_path(), w as u32, h as u32, &rgba).unwrap();
    }
    let hash = peach_test::frame_hash(w as u32, h as u32, &rgba);
    eprintln!("vdp1cover: xxh3 {hash:016x}");
    if let Some(want) = COVER_GOLDEN {
        assert_eq!(format!("{hash:016x}"), want, "vdp1cover's picture changed: new contact sheet");
    }
}

/// Pinned after the contact-sheet review (approved 2026-10-20).
const COVER_GOLDEN: Option<&str> = Some("3205aa7fb7e29286");

/// vdp1fb's three modes (tests/roms/vdp1fb/main.c), field by field: what each field shows
/// (the program's phase, then the lit slot, if exactly one polygon is whole and alone).
fn vdp1fb_fields(sync: peach_core::Sync) -> Vec<(u32, Option<usize>)> {
    let disc = peach_test::own_roms().join("vdp1fb.cue");
    let mut s = peach_test::open(&disc).unwrap();
    s.sync = sync;
    let mut fields = Vec::new();
    for _ in 0..300 {
        s.run_frame();
        if s.tty().is_some_and(|t| t.status != 0) {
            break;
        }
        let w = &s.bus.wram_h;
        let phase = u32::from_be_bytes(w[0xF_F800..0xF_F804].try_into().unwrap());
        let p = s.shown();
        let red = |x: usize, y: usize| {
            let i = (y * p.width as usize + x) * 4;
            p.rgba[i..i + 3] == [31 << 3, 0, 0]
        };
        let count = (0..p.height as usize).flat_map(|y| (0..p.width as usize).map(move |x| (x, y))).filter(|&(x, y)| red(x, y)).count();
        let lit: Vec<usize> = (0..3).filter(|&k| red(40 + 100 * k + 20, 100)).collect();
        fields.push((phase, (count == 40 * 40 && lit.len() == 1).then(|| lit[0])));
    }
    let tty = s.tty().unwrap_or_else(|| panic!("no TTY; log: {:?}", s.log));
    assert_eq!(tty.status, 1, "{}", tty.text);
    fields
}

/// Each phase's steady fields (its first 4 and its last are skipped: the changes between modes)
/// show one whole polygon, each drawing in the slot after the last; a drawing shows for `run`
/// fields (1-cycle and erase & change: 1; manual change then erase: 2, the frame's both fields).
/// Under both schedules.
#[test]
fn vdp1fb_every_field_shows_its_drawing() {
    for sync in [peach_core::Sync::Exact, peach_core::Sync::Slices(64)] {
        vdp1fb_check(&vdp1fb_fields(sync));
    }
}

fn vdp1fb_check(fields: &[(u32, Option<usize>)]) {
    for (phase, run) in [(1, 1), (2, 1), (3, 2)] {
        let f: Vec<Option<usize>> = fields.iter().filter(|x| x.0 == phase).map(|x| x.1).collect();
        assert!(f.len() > 8, "phase {phase}: {} fields", f.len());
        let steady = &f[4..f.len() - 1];
        let slots: Vec<usize> = steady
            .iter()
            .enumerate()
            .map(|(i, s)| s.unwrap_or_else(|| panic!("phase {phase}, steady field {i}: not one whole polygon alone ({steady:?})")))
            .collect();
        // runs of the same slot, the first and last cut short by the window
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for s in slots {
            match runs.last_mut() {
                Some((l, n)) if *l == s => *n += 1,
                _ => runs.push((s, 1)),
            }
        }
        for w in runs.windows(2) {
            assert_eq!(w[1].0, (w[0].0 + 1) % 3, "phase {phase}: slot {} after {} ({runs:?})", w[1].0, w[0].0);
        }
        for r in &runs[1..runs.len() - 1] {
            assert_eq!(r.1, run, "phase {phase}: a drawing shown for {} fields, not {run} ({runs:?})", r.1);
        }
    }
}
