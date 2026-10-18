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
//! RAM offset registers (§9 pp.200-212); color offset A/B (§13 pp.250-254).
//!
//! Not yet (later milestones): RBG0/RBG1 rotation, line and vertical cell scroll, NBG0/NBG1's
//! quarter-reduction map layout, windows, color calculation (so the sprite color-calculation
//! ratio is decoded but unused), shadow, mosaic, the line color screen, special color
//! calculation, external input, interlace, VRAM cycle-pattern restrictions (every screen reads
//! VRAM freely here), the 8 Mbit VRAM.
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
    pub const BKTAU: usize = 0xAC;
    pub const BKTAL: usize = 0xAE;
    pub const SPCTL: usize = 0xE0;
    pub const CRAOFA: usize = 0xE4;
    pub const CRAOFB: usize = 0xE6;
    pub const SFPRMD: usize = 0xEA;
    pub const PRISA: usize = 0xF0;
    pub const PRINA: usize = 0xF8;
    pub const PRINB: usize = 0xFA;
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
}

impl Layer {
    fn offset_bit(self) -> u32 {
        match self {
            Layer::Nbg(n) => n as u32,
            Layer::Back => 5,
            Layer::Sprite => 6,
        }
    }
}

/// One layer's dot: its color and priority number (1-7; 0 never reaches here, it is
/// transparent).
#[derive(Clone, Copy)]
struct Dot {
    rgb: [u8; 3],
    prio: u8,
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
    PatternName { character, palette, vflip: flips && w & 0x800 != 0, hflip: flips && w & 0x400 != 0, pr: pncn & 0x200 != 0 }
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
}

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
        let (code, palette, pr) = if self.bitmap { self.bitmap_code(v, dx, dy) } else { self.cell_code(v, dx, dy) };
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
        let rgb = match self.colors {
            3 => rgb15(code as u16),
            4 => rgb24(code),
            c => {
                // 11-bit dot color data: palette and dot code (Fig 10.3, p.216), plus the
                // screen's color RAM offset on the top 3 bits (Fig 10.4)
                let dot = match c {
                    0 => palette << 4 | code & 0xF,
                    1 => (palette >> 4) << 8 | code & 0xFF,
                    _ => code & 0x7FF,
                };
                cram.color(dot + (self.cram_offset << 8))
            }
        };
        Some(Dot { rgb, prio })
    }

    /// A bitmap dot: (dot code, palette, special priority bit) (§4.9 pp.93-113). The bitmap is
    /// at the map offset * 20000h (p.86) and repeats past its size (p.114).
    fn bitmap_code(&self, v: &Vdp2, x: u32, y: u32) -> (u32, u32, bool) {
        let w = if self.bitmap_size & 2 != 0 { 1024 } else { 512 };
        let h = if self.bitmap_size & 1 != 0 { 512 } else { 256 };
        let (x, y) = (x % w, y % h);
        let bits = dot_bits(self.colors) as u32;
        let base = self.map_offset * 0x2_0000;
        let bit = (y * w + x) * bits;
        let code = fetch(v, base + bit / 8, bits, bit % 8);
        // the bitmap palette number register gives palette bits 6-4 (Fig 4.18, p.111)
        (code, self.bmp_palette << 4, self.bmp_pr)
    }

    /// A cell-format dot: (dot code, palette, special priority bit).
    fn cell_code(&self, v: &Vdp2, x: u32, y: u32) -> (u32, u32, bool) {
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
        (fetch(v, addr, bits, bit % 8), name.palette, name.pr)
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

/// The sprite dot at (x, line) (§9 pp.200-212).
fn sprite_dot(v: &Vdp2, sprite: &SpriteLayer, cram: &Cram, x: usize, line: usize) -> Option<Dot> {
    let spctl = v.reg16(reg::SPCTL);
    let raw = if sprite.eight_bit {
        *sprite.fb.get(line * sprite.width + x)? as u32
    } else {
        let i = (line * sprite.width + x) * 2;
        u16::from_be_bytes([*sprite.fb.get(i)?, *sprite.fb.get(i + 1)?]) as u32
    };
    // a dot whose bits are all 0 is transparent to VDP2 (VDP1 User's Manual p.22)
    if raw == 0 {
        return None;
    }
    let prio_reg = |r: u32| (v.reg16(reg::PRISA + 2 * (r as usize >> 1)) >> (8 * (r & 1)) & 7) as u8;
    // RGB dots are told apart by bit 15 only with SPCLMD = 1 (p.203, p.207); they use priority
    // register 0
    if !sprite.eight_bit && spctl & 0x20 != 0 && raw & 0x8000 != 0 {
        let prio = prio_reg(0);
        return (prio != 0).then(|| Dot { rgb: rgb15(raw as u16), prio });
    }
    // Choice: an 8-bit framebuffer with a 16-bit type (0-7) reads as the matching 8-bit type
    let ty = (spctl & 0xF) as usize | if sprite.eight_bit { 8 } else { 0 };
    let (ps, pc, _cs, _cc, db) = SPRITE_TYPES[ty];
    let prio = prio_reg(bits_at(raw, ps, pc));
    if prio == 0 {
        return None;
    }
    let dot = raw & ((1 << db) - 1);
    let offset = (v.reg16(reg::CRAOFB) >> 4 & 7) as u32;
    Some(Dot { rgb: cram.color(dot + (offset << 8)), prio })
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
    let back = back_color(v, line);
    for x in 0..width {
        let mut top: Option<(Layer, Dot)> = sprite_dot(v, sprite, &cram, x, line as usize).map(|d| (Layer::Sprite, d));
        // screens in equal-priority order: a later one wins only with a higher number
        for s in &screens {
            if let Some(d) = s.dot(v, &cram, x as u32, line)
                && top.is_none_or(|(_, t)| d.prio > t.prio)
            {
                top = Some((Layer::Nbg(s.n), d));
            }
        }
        let (layer, rgb) = match top {
            Some((l, d)) => (l, d.rgb),
            None => (Layer::Back, back),
        };
        put(out, x, color_offset(v, layer, rgb));
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
