//! The Peach mark, name and icons (`docs/branding/`, approved 2026-10-18), and the line drawings
//! (`peach-frontend/assets/drawings/`: the television of the Library and the grease-pencil ring
//! sized for the frontend's 256x192 picture, Fig's by way of Starfruit and Mango; the Saturn
//! control pad of Settings › Controls, Peach's own). The mark is a `ui::mark` sprite drawn from
//! the small mark (`assets/peach-sprite-16.svg`, from `logo/peach-mark-small.svg`: it is only
//! ever shown at 16 px a cell); the icons are embedded for the window (`icon::install`) and the
//! exe (`build.rs`).
//!
//! `docs/branding/README.txt`: red is only ever the seeds (here the stone: points, never a fill
//! of anything else); below 32 px the `-small` mark (one leaf, a bigger stone, heavier line); the
//! mark shows only where no game is (the app icon, the empty library), never over a game picture.

#![allow(dead_code)]

pub use crate::ui::mark::{SPRITE, Sprite, parse_mark};
use crate::ui::tokens::{self, Palette};
use std::sync::OnceLock;

/// basket-ui's day palette with its spot in Ink: the screens use this one, so the shared widgets
/// (section numerals, tabs, focus marks, destructive links) never draw red. Red is only ever the
/// seeds (`docs/branding/README.txt`): the stone of the mark, nothing else.
pub const PAPER: Palette = Palette { spot: tokens::PAPER.fg, ..tokens::PAPER };
/// The night palette, its spot in Cream.
#[allow(dead_code)]
pub const NIGHT: Palette = Palette { spot: tokens::NIGHT.fg, ..tokens::NIGHT };

pub const NAME: &str = "Peach";
pub const WORDMARK: &str = "PEACH";
pub const SERIES: &str = "Fruit Basket · No. 13";
/// The number in the pause panel's head.
pub const NUMBER: &str = "No.13";

pub const MARK_SVG: &str = include_str!("../assets/peach-sprite-16.svg");
pub const MARK_NIGHT_SVG: &str = include_str!("../assets/peach-sprite-16-night.svg");
/// `peach.ico`: 16 to 256 px entries.
pub const ICO: &[u8] = include_bytes!("../../docs/branding/icons/peach.ico");
pub const ICON_48_PNG: &[u8] = include_bytes!("../../docs/branding/icons/png/peach-icon-48.png");
pub const ICON_128_PNG: &[u8] = include_bytes!("../../docs/branding/icons/png/peach-icon-128.png");

/// The window icon (`icon::install`).
pub const ICON: crate::icon::Icon = crate::icon::Icon { ico: ICO, ico_name: "peach.ico", pngs: &[ICON_48_PNG, ICON_128_PNG], sprite: mark };

/// The control pad for the Settings Controls page, and the Library's television.
pub const CONTROLLER_CONTROLS: &str = include_str!("../assets/drawings/controller-controls.svg");
pub const TV_LIBRARY: &str = include_str!("../assets/drawings/tv-library.svg");
/// The Save states selection ring for a 256x192 frame, and its centre.
pub const PENCIL_RING: &str = include_str!("../assets/drawings/pencil-ring.svg");
pub const PENCIL_RING_CENTRE: (f32, f32) = (160.0, 142.0);

/// Where the Library's television shows the picture and where the disc's case stands.
pub const TV_PICTURE: (f32, f32) = (24.0, 72.0);
pub const TV_CASE: (f32, f32) = (77.0, 0.0);
/// Where the Library's television puts the Play and the Eject keycaps (beside its knobs).
pub const TV_KEYS: [(f32, f32); 2] = [(362.0, 101.0), (362.0, 155.0)];

/// The paper mark, parsed once.
pub fn mark() -> &'static Sprite {
    static MARK: OnceLock<Sprite> = OnceLock::new();
    MARK.get_or_init(|| parse_mark(MARK_SVG))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::drawings::{self, Geometry};
    use crate::ui::mark::Px;
    use crate::ui::tokens::hex;

    #[test]
    fn the_sprite_is_a_halved_peach_with_its_stone() {
        let m = mark();
        assert!(m.count(Px::Ink) > 40, "the leaf, the stem and the fruit's outline");
        assert!(m.count(Px::Cream) > 80, "the flesh");
        // the stone: red only there, a small point in the flesh
        let red: Vec<usize> = (0..SPRITE * SPRITE).filter(|&i| m.px[i] == Px::Red).collect();
        assert!(!red.is_empty() && red.len() <= 6, "{} red cells", red.len());
        for &i in &red {
            let (x, y) = (i % SPRITE, i / SPRITE);
            for (ax, ay) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                assert!(matches!(m.at(ax, ay), Px::Cream | Px::Red), "the stone sits in the flesh at ({x}, {y})");
            }
        }
        // the leaf at the top right, nothing in the top-left corner
        assert!((9..13).all(|x| m.at(x, 0) == Px::Ink));
        assert!((0..2).all(|y| (0..4).all(|x| m.at(x, y) == Px::None)));
    }

    #[test]
    fn night_mark_keeps_the_stone() {
        let day = mark();
        let night = parse_mark(MARK_NIGHT_SVG);
        for i in 0..SPRITE * SPRITE {
            if day.px[i] == Px::Red {
                assert_eq!(night.px[i], Px::Red, "cell {i}");
            }
            if day.px[i] == Px::Ink {
                assert_eq!(night.px[i], Px::Ink, "the skin, cream on ink");
            }
        }
        assert_eq!(night.count(Px::Cream), 0, "the night body is clear");
        let tex = crate::pixels::mark_night(day);
        assert_eq!(tex.iter().filter(|t| **t == crate::pixels::RED).count(), day.count(Px::Red));
    }

    #[test]
    fn icon_bytes_are_an_ico_of_pngs() {
        assert_eq!(&ICO[0..4], &[0, 0, 1, 0]);
        let n = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
        assert!(n >= 4, "{n} entries");
        assert_eq!(&ICON_48_PNG[..4], b"\x89PNG");
        assert_eq!(&ICON_128_PNG[..4], b"\x89PNG");
        let buf = crate::icon::net_wm_icon(&ICON);
        assert_eq!((buf[0], buf[1]), (48, 48));
        let next = 2 + 48 * 48;
        assert_eq!((buf[next], buf[next + 1]), (128, 128));
    }

    #[test]
    fn controller_drawing_parses() {
        let d = drawings::parse(CONTROLLER_CONTROLS);
        assert_eq!((d.width, d.height), (504.0, 300.0));
        let dots: Vec<_> = d.shapes.iter().filter(|s| s.fill == Some(hex(0x1A1A1A))).collect();
        assert_eq!(dots.len(), 10, "one dot per leader");
        assert!(dots.iter().all(|s| s.stroke.is_none()));
        assert_eq!(d.shapes.iter().filter(|s| s.stroke_width == 1.0).count(), 10, "ten leaders");
        let body = d.shapes.iter().find(|s| matches!(s.geom, Geometry::Path(_)) && s.fill == Some(PAPER.bg)).expect("the body");
        let Geometry::Path(segs) = &body.geom else { unreachable!() };
        assert!(segs.len() > 8, "the body outline parsed whole");
        // every leader ends on its keycap row: x 126 on the left, 378 on the right
        for s in d.shapes.iter().filter(|s| s.stroke_width == 1.0) {
            let Geometry::Path(segs) = &s.geom else { panic!("a leader is a path") };
            let Some(drawings::Seg::Line(x, y)) = segs.last().copied() else { panic!("a leader ends in a line") };
            assert!(x == 126.0 || x == 378.0, "{x}");
            assert!(((y - 31.0) % 36.0).abs() < 1e-3 || (y - 157.0).abs() < 1e-3, "{y}: a row's middle");
        }
    }

    #[test]
    fn tv_drawing_parses_and_holds_the_picture() {
        let d = drawings::parse(TV_LIBRARY);
        assert_eq!((d.width, d.height), (436.0, 288.0));
        let ring = d.shapes.iter().find(|s| s.stroke_width == 3.0).expect("the selection ring");
        assert_eq!(ring.stroke, Some(hex(0x1A1A1A)), "in ink: red is only the seeds");
        assert_eq!(ring.stroke_width, 3.0);
        // the bezel surrounds the 256x192 picture, the set hides the case below y=56
        let Geometry::Rect { x, y, w, h, .. } = d.shapes[1].geom else { panic!("bezel") };
        let (px, py) = TV_PICTURE;
        assert!(x < px && y < py && x + w > px + 256.0 && y + h > py + 192.0);
        let Geometry::Rect { x: bx, y: by, w: bw, .. } = d.shapes[0].geom else { panic!("the set") };
        let (cx, _) = TV_CASE;
        assert!(by == 56.0 && bx < cx && bx + bw > cx + 150.0);
        let r = drawings::parse(PENCIL_RING);
        assert_eq!(r.shapes.len(), 1);
        assert_eq!(r.shapes[0].stroke_width, 3.5);
    }

    #[test]
    fn drawings_render() {
        use crate::ui::{Canvas, Fonts};
        let mut c = Canvas::new(520, 380, Fonts::new());
        c.clear(PAPER.bg);
        for svg in [CONTROLLER_CONTROLS, TV_LIBRARY, PENCIL_RING] {
            c.drawing(&drawings::parse(svg), 0.0, 0.0);
        }
        let ink = (0..520).flat_map(|x| (0..380).map(move |y| (x, y))).filter(|&(x, y)| c.pixel(x, y) != PAPER.bg).count();
        assert!(ink > 1000);
    }

    /// Red is only ever the seeds: the sprites' stone, and no drawing, palette or screen.
    #[test]
    fn red_is_only_the_seeds() {
        let reds = ["C8322A", "E5483C", "D03828"];
        for (name, svg) in [("controls", CONTROLLER_CONTROLS), ("tv", TV_LIBRARY), ("ring", PENCIL_RING)] {
            assert!(reds.iter().all(|r| !svg.to_uppercase().contains(r)), "{name} draws red");
        }
        let red = [hex(0xC8322A), hex(0xE5483C), hex(0xD03828)];
        assert!(!red.contains(&PAPER.spot) && !red.contains(&NIGHT.spot));
        for (name, src) in [
            ("game", include_str!("screens/game.rs")),
            ("library", include_str!("screens/library.rs")),
            ("settings", include_str!("screens/settings.rs")),
            ("states", include_str!("screens/states.rs")),
        ] {
            assert!(reds.iter().all(|r| !src.to_uppercase().contains(&format!("0X{r}"))), "{name} names a seed colour");
            assert!(!src.contains("ui::tokens::{PAPER") && !src.contains("tokens::PAPER"), "{name} uses basket's red-spot palette");
            assert!(!src.contains("pixel_text"), "{name} draws the pixel face");
        }
    }
}
