//! The VDP2 renderer (VDP2 User's Manual ST-058; printed page numbers below): the normal scroll
//! screens NBG0-NBG3, the sprite layer from the displayed VDP1 framebuffer, the back screen,
//! priorities, color RAM and color offset, into the displayed picture.
//!
//! Done: TVMD DISP/BDCLMD (p16); the back screen, one color or one per line (§7.2 pp.175-177);
//! NBG0-NBG3 in cell format (§4.2-4.8 pp.50-92: 1x1/2x2 characters, every color count each
//! screen takes, 1-word pattern names with the supplement data and both supplement modes,
//! 2-word pattern names, flips, plane sizes, map registers and offsets); NBG0/NBG1 in bitmap
//! format (§4.9 pp.93-113); scroll values with NBG0/NBG1's fractions and coordinate
//! increments (§5.1-5.2 pp.122-129); BGON's enables and transparency codes (§4.1 pp.48-49,
//! §4.3 p.57); the screens that cannot be shown beside a deep NBG0/NBG1 (p.61); color RAM
//! modes 0-2 and the color RAM address offsets (§3.4 pp.43-46, §10 pp.214-219); priority
//! numbers with equal-priority order and the special priority modes (§11.1-11.2 pp.224-229);
//! the sprite layer: sprite types 0-F, palette and RGB pixels, the sprite priority and color
//! RAM offset registers (§9 pp.200-212); color offset A/B (§13 pp.250-254); windows: W0/W1
//! rectangles, line windows, the sprite window, inside/outside, AND/OR, the per-screen
//! transparency windows and the color calculation window (§8 pp.180-197); color calculation:
//! ratio and add modes, the ratio from the top or the second image, per-screen enables and
//! ratios, special color calculation modes 0-3, the sprite conditions (SPCCCS/SPCCN) and ratio
//! registers, extended color calculation, gradation, the color RAM limits outside normal mode
//! (§12 pp.234-247, §9.2 pp.204-207); the line color screen inserted as the second image
//! (§7.1 pp.172-174, §11.3 pp.230-231); normal shadow, MSB shadow (sprite and transparent
//! shadow) (§14 pp.256-260).
//!
//! Not yet (later milestones): RBG0/RBG1 rotation (and so the rotation parameter window and
//! RBG0's window, color calculation, shadow and gradation bits), line and vertical cell scroll,
//! NBG0/NBG1's quarter-reduction map layout, mosaic, external input, interlace (window
//! vertical coordinates are lines), VRAM cycle-pattern restrictions (every screen reads VRAM
//! freely here), the 8 Mbit VRAM.
//!
//! Choices where the manual is ambiguous are marked "Choice" and listed in CLEAN-ROOM.

use super::Vdp2;
use crate::Picture;

/// The VDP1 framebuffer being displayed, as VDP2's sprite layer sees it.
pub struct SpriteLayer<'a> {
    /// Big-endian pixels, `width` a line.
    pub fb: &'a [u8],
    pub width: usize,
    /// 8 bits a pixel (else 16).
    pub eight_bit: bool,
}

/// Register offsets (§16 register map, pp.297-310).
mod reg {
    pub const TVMD: usize = 0x00;
    pub const RAMCTL: usize = 0x0E;
    pub const BGON: usize = 0x20;
    pub const SFSEL: usize = 0x24;
    pub const SFCODE: usize = 0x26;
    pub const CHCTLA: usize = 0x28;
    pub const CHCTLB: usize = 0x2A;
    pub const BMPNA: usize = 0x2C;
    pub const PNCN0: usize = 0x30;
    pub const PLSZ: usize = 0x3A;
    pub const MPOFN: usize = 0x3C;
    pub const MPABN0: usize = 0x40;
    pub const SCXIN0: usize = 0x70;
    pub const SCXIN1: usize = 0x80;
    pub const SCXN2: usize = 0x90;
    pub const LCTAU: usize = 0xA8;
    pub const LCTAL: usize = 0xAA;
    pub const BKTAU: usize = 0xAC;
    pub const BKTAL: usize = 0xAE;
    pub const WPSX0: usize = 0xC0;
    pub const WCTLA: usize = 0xD0;
    #[cfg(test)]
    pub const WCTLC: usize = 0xD4;
    #[cfg(test)]
    pub const WCTLD: usize = 0xD6;
    pub const LWTA0U: usize = 0xD8;
    pub const SPCTL: usize = 0xE0;
    pub const SDCTL: usize = 0xE2;
    pub const CRAOFA: usize = 0xE4;
    pub const CRAOFB: usize = 0xE6;
    pub const LNCLEN: usize = 0xE8;
    pub const SFPRMD: usize = 0xEA;
    pub const CCCTL: usize = 0xEC;
    pub const SFCCMD: usize = 0xEE;
    pub const PRISA: usize = 0xF0;
    pub const PRINA: usize = 0xF8;
    pub const PRINB: usize = 0xFA;
    pub const CCRSA: usize = 0x100;
    pub const CCRNA: usize = 0x108;
    pub const CCRLB: usize = 0x10E;
    pub const CLOFEN: usize = 0x110;
    pub const CLOFSL: usize = 0x112;
    pub const COAR: usize = 0x114;
}

/// The layers in equal-priority order, highest first (Table 11.1, p.225), and their bit in
/// CLOFEN/CLOFSL (p.251-252).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Layer {
    Sprite,
    Nbg(usize),
    Back,
    /// The line color screen (only ever a second image, §11.3).
    LineColor,
}

impl Layer {
    fn offset_bit(self) -> u32 {
        match self {
            Layer::Nbg(n) => n as u32,
            Layer::Back => 5,
            Layer::Sprite => 6,
            // the line color screen has no color offset bit; never a top image anyway
            Layer::LineColor => 31,
        }
    }
}

/// One layer's dot: its color and priority number (1-7; 0 never reaches here, it is
/// transparent), and what color calculation needs of it.
#[derive(Clone, Copy)]
struct Dot {
    rgb: [u8; 3],
    prio: u8,
    /// The dot passes its screen's special color calculation condition (§12.3, Table 12.3) or,
    /// for a sprite, the SPCCCS condition (p.207). The screen's own enable bit is separate.
    cc: bool,
    /// The dot's color calculation ratio (0-31: top 31-r : second r+1, p.212, p.244).
    ratio: u8,
    /// RGB format (else palette format), for Tables 12.1 and 12.2.
    rgb_format: bool,
}

/// Bits per dot for a color-count code (Table 4.1, p.53): 0 = 16 colors, 1 = 256, 2 = 2048,
/// 3 = 32,768 (RGB), 4 = 16,770,000 (RGB).
fn dot_bits(colors: u16) -> usize {
    match colors {
        0 => 4,
        1 => 8,
        2 | 3 => 16,
        _ => 32,
    }
}

/// Color RAM, read in its mode (§3.4 pp.43-46).
struct Cram<'a> {
    cram: &'a [u8],
    mode: u16,
}

impl Cram<'_> {
    /// The color at an 11-bit color RAM address. In modes 0 and 2 the address's MSB is ignored
    /// (p.214); mode 0 holds 1024 16-bit colors (written to both halves, p.46), mode 1 2048,
    /// mode 2 1024 32-bit colors.
    fn color(&self, addr: u32) -> [u8; 3] {
        match self.mode {
            2 | 3 => {
                let i = (addr & 0x3FF) as usize * 4;
                [self.cram[i + 3], self.cram[i + 2], self.cram[i + 1]]
            }
            m => {
                let mask = if m == 0 { 0x3FF } else { 0x7FF };
                let i = (addr & mask) as usize * 2;
                rgb15(u16::from_be_bytes([self.cram[i], self.cram[i + 1]]))
            }
        }
    }

    /// The color data's MSB at an address (bit 15 of a 16-bit color, bit 31 of a 32-bit one),
    /// for the MSB conditions of color calculation (p.205, Table 12.3).
    fn msb(&self, addr: u32) -> bool {
        match self.mode {
            2 | 3 => self.cram[(addr & 0x3FF) as usize * 4] & 0x80 != 0,
            m => {
                let mask = if m == 0 { 0x3FF } else { 0x7FF };
                self.cram[(addr & mask) as usize * 2] & 0x80 != 0
            }
        }
    }
}

/// A 15-bit color (B 14-10, G 9-5, R 4-0) widened with three 0 bits (p.43, Fig 10.5).
fn rgb15(c: u16) -> [u8; 3] {
    [((c & 0x1F) << 3) as u8, ((c >> 5 & 0x1F) << 3) as u8, ((c >> 10 & 0x1F) << 3) as u8]
}

/// A 24-bit color (B 23-16, G 15-8, R 7-0, Fig 10.6).
fn rgb24(c: u32) -> [u8; 3] {
    [c as u8, (c >> 8) as u8, (c >> 16) as u8]
}

/// What a pattern name word (or pair) says (§4.6 pp.69-75).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PatternName {
    character: u32,
    palette: u32,
    vflip: bool,
    hflip: bool,
    /// The special priority bit.
    pr: bool,
    /// The special color calculation bit (Fig 4.9: bit 28; 1 word: the supplement data's bit 8,
    /// Fig 4.10).
    cc: bool,
}

/// Decodes pattern name data. `two_word` is PNB = 0; `pncn` the pattern name control register
/// (its supplement data); `wide` 2x2-cell characters; `sixteen` 16-color characters (Table
/// 4.6, Figs 4.9-4.10, pp.69-73).
fn decode_pattern_name(data: u32, two_word: bool, pncn: u16, wide: bool, sixteen: bool) -> PatternName {
    if two_word {
        return PatternName {
            character: data & 0x7FFF,
            palette: data >> 16 & 0x7F,
            vflip: data & 0x8000_0000 != 0,
            hflip: data & 0x4000_0000 != 0,
            pr: data & 0x2000_0000 != 0,
            cc: data & 0x1000_0000 != 0,
        };
    }
    let w = data as u16 as u32;
    let mode1 = pncn & 0x4000 != 0;
    let scn = (pncn & 0x1F) as u32;
    let palette = if sixteen {
        (w >> 12 & 0xF) | ((pncn as u32 >> 5 & 7) << 4)
    } else {
        // 256 colors and up: palette bits 6-4 in bits 14-12 (bit 15 ignored)
        (w >> 12 & 7) << 4
    };
    let (character, flips) = match (wide, mode1) {
        // 1x1, mode 0: bits 9-0, supplement bits 4-0 are character bits 14-10
        (false, false) => (w & 0x3FF | scn << 10, true),
        // 1x1, mode 1: bits 11-0, supplement bits 4-2 are 14-12
        (false, true) => (w & 0xFFF | (scn >> 2) << 12, false),
        // 2x2, mode 0: bits 9-0 are 11-2; supplement bits 4-2 are 14-12, bits 1-0 are 1-0
        (true, false) => ((w & 0x3FF) << 2 | (scn >> 2) << 12 | scn & 3, true),
        // 2x2, mode 1: bits 11-0 are 13-2; supplement bit 4 is 14, bits 1-0 are 1-0
        (true, true) => ((w & 0xFFF) << 2 | (scn >> 4) << 14 | scn & 3, false),
    };
    PatternName {
        character,
        palette,
        vflip: flips && w & 0x800 != 0,
        hflip: flips && w & 0x400 != 0,
        pr: pncn & 0x200 != 0,
        cc: pncn & 0x100 != 0,
    }
}

/// One normal scroll screen's settings, read from the registers.
struct Screen {
    n: usize,
    /// Color-count code (Table 4.1).
    colors: u16,
    bitmap: bool,
    /// Bitmap size code (p.62) or, for cells, 2x2-cell characters.
    bitmap_size: u16,
    wide: bool,
    pncn: u16,
    /// Plane size code (p.80).
    plane: u16,
    map_offset: u32,
    /// The four planes' map registers (A, B, C, D).
    maps: [u32; 4],
    /// Scroll and increment, 8 fractional bits.
    sx: u32,
    sy: u32,
    ix: u32,
    iy: u32,
    transparent_code: bool,
    prio: u8,
    /// Special priority mode (p.229).
    sprm: u16,
    sfcode: u8,
    cram_offset: u32,
    bmp_palette: u32,
    bmp_pr: bool,
    /// The bitmap's special color calculation bit (BMPNA, p.111).
    bmp_cc: bool,
    /// Special color calculation mode (SFCCMD, p.247).
    sccm: u16,
    /// Color calculation ratio (CCRNA/CCRNB, p.243).
    ratio: u8,
}

/// A screen's dot before its color: (dot code, palette, special priority bit, special color
/// calculation bit).
type Code = (u32, u32, bool, bool);

impl Screen {
    fn read(v: &Vdp2, n: usize) -> Screen {
        let chctla = v.reg16(reg::CHCTLA);
        let chctlb = v.reg16(reg::CHCTLB);
        let (colors, bitmap, bitmap_size, wide) = match n {
            0 => (chctla >> 4 & 7, chctla & 2 != 0, chctla >> 2 & 3, chctla & 1 != 0),
            1 => (chctla >> 12 & 3, chctla & 0x200 != 0, chctla >> 10 & 3, chctla & 0x100 != 0),
            2 => (chctlb >> 1 & 1, false, 0, chctlb & 1 != 0),
            _ => (chctlb >> 5 & 1, false, 0, chctlb & 0x10 != 0),
        };
        let (sx, sy, ix, iy) = match n {
            0 | 1 => {
                let b = if n == 0 { reg::SCXIN0 } else { reg::SCXIN1 };
                let fixed = |i: usize, int_mask: u16| ((v.reg16(b + i) & int_mask) as u32) << 8 | (v.reg16(b + i + 2) >> 8) as u32;
                (fixed(0, 0x7FF), fixed(4, 0x7FF), fixed(8, 7), fixed(12, 7))
            }
            // NBG2/NBG3: integer scroll, increments fixed at 1 (p.128)
            _ => {
                let b = reg::SCXN2 + 4 * (n - 2);
                (((v.reg16(b) & 0x7FF) as u32) << 8, ((v.reg16(b + 2) & 0x7FF) as u32) << 8, 0x100, 0x100)
            }
        };
        let prin = v.reg16(if n < 2 { reg::PRINA } else { reg::PRINB });
        let craofa = v.reg16(reg::CRAOFA);
        let bmpna = v.reg16(reg::BMPNA) >> (8 * n.min(1)) as u16;
        let sfcode = v.reg16(reg::SFCODE);
        Screen {
            n,
            colors,
            bitmap,
            bitmap_size,
            wide,
            pncn: v.reg16(reg::PNCN0 + 2 * n),
            plane: v.reg16(reg::PLSZ) >> (2 * n) & 3,
            map_offset: (v.reg16(reg::MPOFN) >> (4 * n) & 7) as u32,
            maps: {
                let ab = v.reg16(reg::MPABN0 + 4 * n);
                let cd = v.reg16(reg::MPABN0 + 4 * n + 2);
                [(ab & 0x3F) as u32, (ab >> 8 & 0x3F) as u32, (cd & 0x3F) as u32, (cd >> 8 & 0x3F) as u32]
            },
            sx,
            sy,
            ix,
            iy,
            transparent_code: v.reg16(reg::BGON) & (0x100 << n) == 0,
            prio: (prin >> (8 * (n & 1)) & 7) as u8,
            sprm: v.reg16(reg::SFPRMD) >> (2 * n) & 3,
            sfcode: if v.reg16(reg::SFSEL) >> n & 1 != 0 { (sfcode >> 8) as u8 } else { sfcode as u8 },
            cram_offset: (craofa >> (4 * n) & 7) as u32,
            bmp_palette: (bmpna & 7) as u32,
            bmp_pr: bmpna & 0x20 != 0,
            bmp_cc: bmpna & 0x10 != 0,
            sccm: v.reg16(reg::SFCCMD) >> (2 * n) & 3,
            ratio: (v.reg16(reg::CCRNA + 2 * (n >> 1)) >> (8 * (n & 1)) & 0x1F) as u8,
        }
    }

    fn rgb(&self) -> bool {
        self.colors >= 3
    }

    /// The dot at display position (x, line), or None where transparent.
    fn dot(&self, v: &Vdp2, cram: &Cram, x: u32, line: u32) -> Option<Dot> {
        // display coordinate = increment * counter + scroll, the fraction discarded (p.126)
        let dx = (self.ix * x + self.sx) >> 8;
        let dy = (self.iy * line + self.sy) >> 8;
        let (code, palette, pr, cc) = if self.bitmap { self.bitmap_code(v, dx, dy) } else { self.cell_code(v, dx, dy) };
        // transparency codes (Table 4.3, p.58)
        let bits = dot_bits(self.colors);
        let transparent = match self.colors {
            0..=2 => code & ((1 << bits.min(11)) - 1) == 0,
            _ => code & (1 << (bits - 1)) == 0,
        };
        if transparent && self.transparent_code {
            return None;
        }
        // priority: the register, its LSB replaced per the special priority mode (p.228)
        let lsb = match self.sprm {
            0 => self.prio & 1,
            1 => pr as u8,
            _ => (pr && !self.rgb() && self.sfcode >> ((code & 0xF) >> 1) & 1 != 0) as u8,
        };
        let prio = self.prio & 6 | lsb;
        if prio == 0 {
            return None;
        }
        // the special color calculation condition (Table 12.3, p.246)
        let special = |msb: bool| match self.sccm {
            0 => true,
            1 => cc,
            2 => cc && !self.rgb() && self.sfcode >> ((code & 0xF) >> 1) & 1 != 0,
            _ => msb,
        };
        let (rgb, cc) = match self.colors {
            3 => (rgb15(code as u16), special(true)),
            4 => (rgb24(code), special(true)),
            c => {
                // 11-bit dot color data: palette and dot code (Fig 10.3, p.216), plus the
                // screen's color RAM offset on the top 3 bits (Fig 10.4)
                let dot = match c {
                    0 => palette << 4 | code & 0xF,
                    1 => (palette >> 4) << 8 | code & 0xFF,
                    _ => code & 0x7FF,
                };
                let addr = dot + (self.cram_offset << 8);
                (cram.color(addr), special(cram.msb(addr)))
            }
        };
        Some(Dot { rgb, prio, cc, ratio: self.ratio, rgb_format: self.rgb() })
    }

    /// A bitmap dot: (dot code, palette, special priority bit) (§4.9 pp.93-113). The bitmap is
    /// at the map offset * 20000h (p.86) and repeats past its size (p.114).
    fn bitmap_code(&self, v: &Vdp2, x: u32, y: u32) -> Code {
        let w = if self.bitmap_size & 2 != 0 { 1024 } else { 512 };
        let h = if self.bitmap_size & 1 != 0 { 512 } else { 256 };
        let (x, y) = (x % w, y % h);
        let bits = dot_bits(self.colors) as u32;
        let base = self.map_offset * 0x2_0000;
        let bit = (y * w + x) * bits;
        let code = fetch(v, base + bit / 8, bits, bit % 8);
        // the bitmap palette number register gives palette bits 6-4 (Fig 4.18, p.111)
        (code, self.bmp_palette << 4, self.bmp_pr, self.bmp_cc)
    }

    /// A cell-format dot.
    fn cell_code(&self, v: &Vdp2, x: u32, y: u32) -> Code {
        let (pw, ph) = match self.plane {
            0 => (1, 1),
            1 => (2, 1),
            // 10b is not allowed (p.80): taken as 2x2
            _ => (2, 2),
        };
        // a page is 64x64 cells; a map 2x2 planes; the map repeats (Table 4.12, p.114)
        let (x, y) = (x % (2 * pw * 512), y % (2 * ph * 512));
        let plane = (y / (ph * 512)) * 2 + x / (pw * 512);
        let (px, py) = (x % (pw * 512), y % (ph * 512));
        let page = (py / 512) * pw + px / 512;
        let (cx, cy) = (px % 512 / 8, py % 512 / 8);
        let two_word = self.pncn & 0x8000 == 0;
        let pn_bytes = if two_word { 4 } else { 2 };
        let chars_per_row = if self.wide { 32 } else { 64 };
        let page_bytes = chars_per_row * chars_per_row * pn_bytes;
        // the map register value (map offset on top, Fig 4.14) in page units, the plane's low
        // bits cleared for planes of 2 and 4 pages (Table 4.8, p.83); 4 Mbit of VRAM drops the
        // top bit (the address wraps in 512 KB)
        let value = self.map_offset << 6 | self.maps[plane as usize];
        let value = value & (0x10_0000 / page_bytes - 1) & !(pw * ph - 1);
        let (col, row) = if self.wide { (cx / 2, cy / 2) } else { (cx, cy) };
        let addr = value * page_bytes + page * page_bytes + (row * chars_per_row + col) * pn_bytes;
        let data = if two_word { read32(v, addr) } else { read16(v, addr) as u32 };
        let name = decode_pattern_name(data, two_word, self.pncn, self.wide, self.colors == 0);
        // the cell within a 2x2 character, swapped by the flips (Fig 4.7, Fig 4.12)
        let (mut sx, mut sy) = (cx & 1, cy & 1);
        if !self.wide {
            sx = 0;
            sy = 0;
        }
        if name.hflip {
            sx ^= self.wide as u32;
        }
        if name.vflip {
            sy ^= self.wide as u32;
        }
        let cell = sy * 2 + sx;
        let (mut dx, mut dy) = (x % 8, y % 8);
        if name.hflip {
            dx = 7 - dx;
        }
        if name.vflip {
            dy = 7 - dy;
        }
        let bits = dot_bits(self.colors) as u32;
        let cell_bytes = 8 * bits;
        let bit = (dy * 8 + dx) * bits;
        // character patterns sit on 20h boundaries (p.74)
        let addr = name.character * 0x20 + cell * cell_bytes + bit / 8;
        (fetch(v, addr, bits, bit % 8), name.palette, name.pr, name.cc)
    }
}

fn read16(v: &Vdp2, a: u32) -> u16 {
    let a = a as usize & (v.vram.len() - 1) & !1;
    u16::from_be_bytes([v.vram[a], v.vram[a + 1]])
}

fn read32(v: &Vdp2, a: u32) -> u32 {
    (read16(v, a) as u32) << 16 | read16(v, a + 2) as u32
}

/// A dot of `bits` bits at byte `a` (4-bit dots: the high nibble first, Fig 4.5 p.54).
fn fetch(v: &Vdp2, a: u32, bits: u32, bit: u32) -> u32 {
    let byte = |a: u32| v.vram[a as usize & (v.vram.len() - 1)] as u32;
    match bits {
        4 => byte(a) >> (4 - bit) & 0xF,
        8 => byte(a),
        16 => read16(v, a) as u32,
        _ => read32(v, a),
    }
}

/// Sprite types (Fig 9.1, pp.201-202; Fig 10.1 p.215): the priority bits (shift, count), the
/// color-calculation-ratio bits (shift, count), the dot color bits.
const SPRITE_TYPES: [(u32, u32, u32, u32, u32); 16] = [
    (14, 2, 11, 3, 11),
    (13, 3, 11, 2, 11),
    (14, 1, 11, 3, 11),
    (13, 2, 11, 2, 11),
    (13, 2, 10, 3, 10),
    (12, 3, 11, 1, 11),
    (12, 3, 10, 2, 10),
    (12, 3, 9, 3, 9),
    (7, 1, 0, 0, 7),
    (7, 1, 6, 1, 6),
    (6, 2, 0, 0, 6),
    (0, 0, 6, 2, 6),
    // C-F: the priority/ratio bits are shared with dot color bits 7 and 6 (Table 9.1)
    (7, 1, 0, 0, 8),
    (7, 1, 6, 1, 8),
    (6, 2, 0, 0, 8),
    (0, 0, 6, 2, 8),
];

fn bits_at(v: u32, shift: u32, count: u32) -> u32 {
    v >> shift & ((1 << count) - 1)
}

/// What a sprite dot does besides showing (§14 pp.256-260).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shade {
    None,
    /// A shadow sprite (normal or transparent shadow): not shown itself; the image under it is
    /// shown halved when the sprite's priority is the highest.
    Shadow,
    /// A sprite shadow (MSB shadow with color data): the sprite is shown halved.
    Itself,
}

/// The sprite dot at (x, line) (§9 pp.200-212) and its shade, and whether (x, line) is inside
/// the sprite window (§8.4 pp.190-191).
fn sprite_dot(v: &Vdp2, sprite: &SpriteLayer, cram: &Cram, x: usize, line: usize) -> (Option<(Dot, Shade)>, bool) {
    let spctl = v.reg16(reg::SPCTL);
    let raw = if sprite.eight_bit {
        sprite.fb.get(line * sprite.width + x).map(|&b| b as u32)
    } else {
        let i = (line * sprite.width + x) * 2;
        sprite.fb.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32)
    };
    // a dot whose bits are all 0 is transparent to VDP2 (VDP1 User's Manual p.22)
    let Some(raw) = raw.filter(|&r| r != 0) else {
        return (None, false);
    };
    let prio_reg = |r: u32| (v.reg16(reg::PRISA + 2 * (r as usize >> 1)) >> (8 * (r & 1)) & 7) as u8;
    // Table 9.3, p.206; Choice: with fewer ratio bits the missing upper bits read 0, as for
    // the priority bits
    let ratio_reg = |r: u32| (v.reg16(reg::CCRSA + 2 * (r as usize >> 1)) >> (8 * (r & 1)) & 0x1F) as u8;
    // the color calculation condition (SPCCCS/SPCCN, p.205, p.207); Choice: "color data MSB"
    // is the color RAM color's MSB for palette dots, as in Table 12.3
    let spccn = (spctl >> 8 & 7) as u8;
    let condition = |prio: u8, msb: bool| match spctl >> 12 & 3 {
        0 => prio <= spccn,
        1 => prio == spccn,
        2 => prio >= spccn,
        _ => msb,
    };
    // RGB dots are told apart by bit 15 only with SPCLMD = 1 (p.203, p.207); they use priority
    // and ratio register 0, and SPCCCS 3 always calculates
    if !sprite.eight_bit && spctl & 0x20 != 0 && raw & 0x8000 != 0 {
        let prio = prio_reg(0);
        let dot = Dot { rgb: rgb15(raw as u16), prio, cc: condition(prio, true), ratio: ratio_reg(0), rgb_format: true };
        return ((prio != 0).then_some((dot, Shade::None)), false);
    }
    // Choice: an 8-bit framebuffer with a 16-bit type (0-7) reads as the matching 8-bit type
    let ty = (spctl & 0xF) as usize | if sprite.eight_bit { 8 } else { 0 };
    let (ps, pc, cs, cn, db) = SPRITE_TYPES[ty];
    // types 2-7 leave bit 15 free: the sprite window bit with SPWINEN (p.190), else the MSB
    // shadow bit (p.258)
    let msb = (2..=7).contains(&ty) && raw & 0x8000 != 0;
    let window = msb && spctl & 0x10 != 0;
    let dot = raw & ((1 << db) - 1);
    let shade = if dot == (1 << db) - 2 {
        // normal shadow: every dot color bit 1 but the LSB (p.257); it takes precedence
        Shade::Shadow
    } else if msb && raw & 0x7FFF == 0 {
        // Choice: a sprite window dot with nothing else set only marks the window; without
        // the window it is a transparent shadow with TPSDSL, else transparent (p.258)
        if window || v.reg16(reg::SDCTL) & 0x100 == 0 {
            return (None, window);
        }
        Shade::Shadow
    } else if msb && !window {
        Shade::Itself
    } else {
        Shade::None
    };
    let prio = prio_reg(bits_at(raw, ps, pc));
    if prio == 0 {
        return (None, window);
    }
    let offset = (v.reg16(reg::CRAOFB) >> 4 & 7) as u32;
    let addr = dot + (offset << 8);
    let dot =
        Dot { rgb: cram.color(addr), prio, cc: condition(prio, cram.msb(addr)), ratio: ratio_reg(bits_at(raw, cs, cn)), rgb_format: false };
    (Some((dot, shade)), window)
}

/// One window's dots on a line (inclusive), empty when `lo > hi` (§8.2-8.3 pp.182-189).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    lo: i32,
    hi: i32,
}

impl Span {
    const EMPTY: Span = Span { lo: 1, hi: 0 };

    fn contains(self, x: i32) -> bool {
        self.lo <= x && x <= self.hi
    }
}

/// A horizontal window coordinate in display dots (Table 8.1, p.183): normal modes use bits
/// 9-1, hi-res bits 9-0, exclusive normal bits 8-0, exclusive hi-res bits 8-0 in 2-dot units.
fn window_h(r: u16, hreso: u16, end: bool) -> i32 {
    match hreso {
        0 | 1 => (r >> 1 & 0x1FF) as i32,
        2 | 3 => (r & 0x3FF) as i32,
        4 | 5 => (r & 0x1FF) as i32,
        // Choice: an end coordinate in 2-dot units covers both dots
        _ => ((r & 0x1FF) as i32) << 1 | end as i32,
    }
}

/// Window 0 and 1 on `line`: the rectangle, or with the line window enable the line window
/// table's horizontal span inside the rectangle's vertical range (pp.182-189).
fn window_spans(v: &Vdp2, line: u32, hreso: u16) -> [Span; 2] {
    let mut spans = [Span::EMPTY; 2];
    for (w, span) in spans.iter_mut().enumerate() {
        let r = |i: usize| v.reg16(reg::WPSX0 + 8 * w + 2 * i);
        // Choice: vertical coordinates are lines (non-interlace), 9 bits
        let (sy, ey) = ((r(1) & 0x1FF) as u32, (r(3) & 0x1FF) as u32);
        // a start past the end puts the whole line outside (p.185)
        if line < sy || line > ey {
            continue;
        }
        let lwtau = v.reg16(reg::LWTA0U + 4 * w);
        let (sx, ex) = if lwtau & 0x8000 != 0 {
            // the table's lead address (p.187); Choice: indexed by the display line, each
            // entry in the same units as the rectangle registers
            let lead = (((lwtau & 7) as u32) << 16 | (v.reg16(reg::LWTA0U + 4 * w + 2) & 0xFFFE) as u32) << 1;
            (read16(v, lead + line * 4), read16(v, lead + line * 4 + 2))
        } else {
            (r(0), r(2))
        };
        *span = Span { lo: window_h(sx, hreso, false), hi: window_h(ex, hreso, true) };
    }
    spans
}

/// Whether a window control byte (WCTLA-WCTLD, pp.192-196) makes `x` its function's active
/// area: each enabled window's inside (area bit 0) or outside (area bit 1), combined by OR
/// (LOG 0) or AND (LOG 1). With none enabled OR gives nowhere and AND everywhere (p.193).
fn window_active(ctl: u8, spans: &[Span; 2], x: i32, sprite_window: bool) -> bool {
    let inside = [spans[0].contains(x), spans[1].contains(x), sprite_window];
    let (mut any, mut all) = (false, true);
    for (i, &ins) in inside.iter().enumerate() {
        if ctl >> (2 * i + 1) & 1 != 0 {
            let active = ins != (ctl >> (2 * i) & 1 != 0);
            any |= active;
            all &= active;
        }
    }
    if ctl & 0x80 != 0 { all } else { any }
}

/// Window control bytes, in register order: NBG0-3, RBG0, sprite, rotation parameter, color
/// calculation.
const WIN_SPRITE: usize = 5;
const WIN_CC: usize = 7;

/// A layer's bit in CCCTL's enables (p.240): NBG0-3 bits 0-3, line color 5, sprite 6.
fn cc_enabled(ccctl: u16, layer: Layer) -> bool {
    match layer {
        Layer::Nbg(n) => ccctl >> n & 1 != 0,
        Layer::LineColor => ccctl & 0x20 != 0,
        Layer::Sprite => ccctl & 0x40 != 0,
        Layer::Back => false,
    }
}

/// The line color screen's color on `line` (§7.1 pp.172-174): an 11-bit color RAM address
/// from the table.
fn line_color(v: &Vdp2, cram: &Cram, line: u32) -> [u8; 3] {
    let u = v.reg16(reg::LCTAU);
    let lead = (((u & 7) as u32) << 16 | v.reg16(reg::LCTAL) as u32) * 2;
    let per_line = u & 0x8000 != 0;
    cram.color(read16(v, lead + if per_line { line * 2 } else { 0 }) as u32 & 0x7FF)
}

fn average(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| ((a[i] as u16 + b[i] as u16) / 2) as u8)
}

/// The back screen's color on `line` (§7.2 pp.175-177).
fn back_color(v: &Vdp2, line: u32) -> [u8; 3] {
    let u = v.reg16(reg::BKTAU);
    let addr = (((u & 7) as u32) << 16 | v.reg16(reg::BKTAL) as u32) * 2;
    let per_line = u & 0x8000 != 0;
    rgb15(read16(v, addr + if per_line { line * 2 } else { 0 }))
}

/// Color offset A or B added to a layer's color, clamped (§13 pp.250-254).
fn color_offset(v: &Vdp2, layer: Layer, rgb: [u8; 3]) -> [u8; 3] {
    let bit = layer.offset_bit();
    if v.reg16(reg::CLOFEN) >> bit & 1 == 0 {
        return rgb;
    }
    let base = reg::COAR + if v.reg16(reg::CLOFSL) >> bit & 1 != 0 { 6 } else { 0 };
    let mut out = rgb;
    for (i, c) in out.iter_mut().enumerate() {
        // 9-bit two's complement
        let off = ((v.reg16(base + 2 * i) & 0x1FF) as i16) << 7 >> 7;
        *c = (*c as i16 + off).clamp(0, 255) as u8;
    }
    out
}

/// The picture of one field at the current register state.
pub fn render(v: &Vdp2, sprite: &SpriteLayer) -> Picture {
    let (width, _) = v.hres();
    let height = v.vres();
    let mut pic = Picture::black(width as u32, height);
    let row = width as usize * 4;
    for line in 0..height {
        render_line(v, sprite, line, &mut pic.rgba[line as usize * row..(line as usize + 1) * row]);
    }
    pic
}

/// One line of the picture at the current register state, into `out` (RGBA, the display
/// width). The machine calls this at each visible line's H-blank-in, so a line shows the
/// registers and memories as they were when it was drawn.
pub fn render_line(v: &Vdp2, sprite: &SpriteLayer, line: u32, out: &mut [u8]) {
    let width = out.len() / 4;
    let put = |out: &mut [u8], x: usize, rgb: [u8; 3]| out[x * 4..x * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    let tvmd = v.reg16(reg::TVMD);
    if tvmd & 0x8000 == 0 {
        // display off: black, or the back screen with BDCLMD (p.16)
        let rgb = if tvmd & 0x100 != 0 { back_color(v, line) } else { [0, 0, 0] };
        for x in 0..width {
            put(out, x, rgb);
        }
        return;
    }
    let cram = Cram { cram: &v.cram, mode: v.reg16(reg::RAMCTL) >> 12 & 3 };
    let bgon = v.reg16(reg::BGON);
    let mut screens: Vec<Screen> = Vec::with_capacity(4);
    let n0 = Screen::read(v, 0);
    let n1 = Screen::read(v, 1);
    // screens a deep NBG0/NBG1 leaves no VRAM time for (p.61)
    let shown = |n: usize| match n {
        1 => n0.colors < 4,
        2 => n0.colors < 2,
        3 => n0.colors < 4 && !matches!(n1.colors, 2 | 3),
        _ => true,
    };
    for n in 0..4 {
        if bgon >> n & 1 != 0 && shown(n) {
            screens.push(Screen::read(v, n));
        }
    }
    let hreso = tvmd & 7;
    // Choice: "normal mode" is the normal resolutions (HRESO 0-1); hi-res and both exclusive
    // modes take Table 12.1's limits
    let normal = hreso < 2;
    let ccctl = v.reg16(reg::CCCTL);
    let sdctl = v.reg16(reg::SDCTL);
    let lnclen = v.reg16(reg::LNCLEN);
    let ccrlb = v.reg16(reg::CCRLB);
    let spans = window_spans(v, line, hreso);
    let wctl: [u8; 8] = std::array::from_fn(|i| (v.reg16(reg::WCTLA + 2 * (i >> 1)) >> (8 * (i & 1))) as u8);
    let back = Dot { rgb: back_color(v, line), prio: 0, cc: true, ratio: (ccrlb >> 8 & 0x1F) as u8, rgb_format: true };
    let lc = (lnclen & 0x2F != 0).then(|| Dot {
        rgb: line_color(v, &cram, line),
        prio: 0,
        cc: true,
        ratio: (ccrlb & 0x1F) as u8,
        rgb_format: false,
    });
    // gradation (§12.4 pp.244-245): normal mode and color RAM mode 0 only; RBG0 (BOKN 1) is
    // not rendered yet
    let gradation = (ccctl & 0x8000 != 0 && cram.mode == 0 && normal)
        .then(|| match ccctl >> 12 & 7 {
            0 => Some(Layer::Sprite),
            2 => Some(Layer::Nbg(0)),
            n @ 4..=6 => Some(Layer::Nbg(n as usize - 3)),
            _ => None,
        })
        .flatten();
    // the designated screen's own dots, blurred: (c(x-2) + c(x-1) + 2c(x)) / 4 (p.245);
    // Choice: a missing (off-screen or transparent) neighbour counts as c(x)
    let shaded: Vec<Option<[u8; 3]>> = match gradation {
        None => Vec::new(),
        Some(g) => {
            let own: Vec<Option<[u8; 3]>> = (0..width)
                .map(|x| match g {
                    Layer::Sprite => sprite_dot(v, sprite, &cram, x, line as usize).0.map(|(d, _)| d.rgb),
                    _ => screens.iter().find(|s| Layer::Nbg(s.n) == g).and_then(|s| s.dot(v, &cram, x as u32, line)).map(|d| d.rgb),
                })
                .collect();
            (0..width)
                .map(|x| {
                    let c = own[x]?;
                    let at = |d: usize| x.checked_sub(d).and_then(|i| own[i]).unwrap_or(c);
                    let (a, b) = (at(2), at(1));
                    Some(std::array::from_fn(|i| ((a[i] as u16 + b[i] as u16 + 2 * c[i] as u16) / 4) as u8))
                })
                .collect()
        }
    };
    let extended = ccctl & 0x400 != 0 && normal && ccctl & 0x8000 == 0;
    for x in 0..width {
        let (sp, sprite_window) = sprite_dot(v, sprite, &cram, x, line as usize);
        let xi = x as i32;
        // the layers present here, in equal-priority order; a screen's transparency window
        // makes it transparent in the window's active area (§8.5 p.192); Choice: the sprite's
        // also hides its shadow
        let mut stack = [(Layer::Back, back); 7];
        let mut len = 0;
        let mut shade = Shade::None;
        if let Some((d, s)) = sp
            && !window_active(wctl[WIN_SPRITE], &spans, xi, sprite_window)
        {
            stack[0] = (Layer::Sprite, d);
            shade = s;
            len = 1;
        }
        for s in &screens {
            if !window_active(wctl[s.n], &spans, xi, sprite_window)
                && let Some(d) = s.dot(v, &cram, x as u32, line)
            {
                stack[len] = (Layer::Nbg(s.n), d);
                len += 1;
            }
        }
        // highest priority first; the sort is stable, so equal numbers keep their order
        stack[..len].sort_by_key(|e| std::cmp::Reverse(e.1.prio));
        // a shadow sprite is never shown; it shades the image under it when it is on top
        let mut shadow = false;
        if shade == Shade::Shadow {
            shadow = stack[0].0 == Layer::Sprite;
            if let Some(i) = stack[..len].iter().position(|e| e.0 == Layer::Sprite) {
                stack.copy_within(i + 1..len, i);
                len -= 1;
            }
        }
        stack[len] = (Layer::Back, back);
        len += 1;
        let (top_layer, top) = stack[0];
        if top_layer == Layer::Sprite && shade == Shade::Itself {
            shadow = true;
        }
        // the line color screen inserted as the second image (§11.3 p.230): LNCLEN NBG0-3
        // bits 0-3, sprite bit 5; not with gradation (p.245)
        let lc_bit = match top_layer {
            Layer::Nbg(n) => lnclen >> n & 1 != 0,
            Layer::Sprite => lnclen & 0x20 != 0,
            _ => false,
        };
        let mut inserted = false;
        if let Some(lc) = lc
            && lc_bit
            && gradation.is_none()
            && len > 1
        {
            stack.copy_within(1..len, 2);
            stack[1] = (Layer::LineColor, lc);
            len += 1;
            inserted = true;
        }
        let mut rgb = top.rgb;
        // color calculation (§12 pp.234-247): decided by the top image's enable and condition,
        // off in the color calculation window's active area (p.196) and, outside normal mode,
        // with color RAM modes 1-2 over a palette-format second image (Table 12.1, p.236)
        let calc = len > 1
            && cc_enabled(ccctl, top_layer)
            && top.cc
            && !window_active(wctl[WIN_CC], &spans, xi, sprite_window)
            && (normal || cram.mode == 0 || stack[1].1.rgb_format);
        if calc {
            let (second_layer, second) = stack[1];
            let third = stack.get(2).filter(|_| len > 2).copied();
            let fourth = stack.get(3).filter(|_| len > 3).copied();
            let mut s = second.rgb;
            let grad = gradation.filter(|&g| g == top_layer || g == second_layer);
            if let Some(c) = grad.and_then(|_| shaded.get(x).copied().flatten()) {
                s = c;
            } else if extended {
                // extended color calculation (§12.3 pp.240-241, Table 12.2): the second image
                // pre-mixed with the third (and fourth). Choice: Table 12.2 is garbled in the
                // copy at hand; read as below
                let on = |e: Option<(Layer, Dot)>| e.filter(|(l, d)| cc_enabled(ccctl, *l) && d.cc);
                if inserted {
                    if ccctl & 0x20 != 0
                        && cram.mode != 1
                        && let Some((_, u)) = on(third)
                    {
                        match fourth {
                            Some((_, f)) if cram.mode == 0 || (u.rgb_format && f.rgb_format) => {
                                s = std::array::from_fn(|i| ((2 * s[i] as u16 + u.rgb[i] as u16 + f.rgb[i] as u16) / 4) as u8);
                            }
                            _ => s = average(s, u.rgb),
                        }
                    }
                } else if (cram.mode == 0 || second.rgb_format)
                    && on(Some((second_layer, second))).is_some()
                    && let Some((_, u)) = third
                {
                    s = average(s, u.rgb);
                }
            }
            rgb = if ccctl & 0x100 != 0 {
                // add mode: clamped at FFh (p.239)
                std::array::from_fn(|i| (rgb[i] as u16 + s[i] as u16).min(255) as u8)
            } else {
                // ratio mode: the top image's ratio, or the second's with CCRTMD (p.238)
                let r = if ccctl & 0x200 != 0 { second.ratio } else { top.ratio } as u16;
                std::array::from_fn(|i| ((rgb[i] as u16 * (31 - r) + s[i] as u16 * (r + 1)) >> 5) as u8)
            };
        }
        // Choice: the color offset follows the top image's enable, applied to the result
        let mut rgb = color_offset(v, top_layer, rgb);
        // shadow after color calculation and color offset (p.256): the top image's SDEN (NBG0-3
        // bits 0-3, back screen bit 5); a sprite shadow shades the sprite itself
        let sden = match top_layer {
            Layer::Nbg(n) => sdctl >> n & 1 != 0,
            Layer::Back => sdctl & 0x20 != 0,
            Layer::Sprite => shade == Shade::Itself,
            Layer::LineColor => false,
        };
        if shadow && sden {
            rgb = rgb.map(|c| c >> 1);
        }
        put(out, x, rgb);
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
