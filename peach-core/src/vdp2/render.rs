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
//! shadow) (§14 pp.256-260). NBG0/NBG1's line scroll (horizontal and vertical scroll and line
//! zoom from the table, 1-8 line intervals) and vertical cell scroll (§5.3 pp.131-141). The
//! rotation scroll screens RBG0 and RBG1 (Chapter 6 pp.144-170, §4 pp.79-116): the rotation
//! parameter tables and the §6.1 coordinate computation, rotation parameters A and B and RPMD's
//! four modes (coefficient MSB and rotation parameter window switching), coefficient tables
//! in VRAM or color RAM (1 and 2 words, every coefficient data mode, per line or per dot, the
//! transparent MSB, line color screen data), planes A-P with the rotation map registers,
//! plane sizes and map offsets, cell and bitmap formats, the screen-over processes, RBG1 on
//! NBG0's registers, and RBG0's priority, window, color calculation, color offset, line color,
//! shadow and gradation bits.
//!
//! NBG0/NBG1's reduction enables (ZMCTL, p.129): the screens they leave no time for (Table 5.2,
//! p.130) and the quarter-reduction map of Fig 4.16 (p.85). Mosaic (§4.11 pp.117-119). The
//! sprite framebuffer's rotated read with rotation parameter A (p.159; VDP1 User's Manual
//! Table 4.2, pp.15, 37).
//!
//! Double-density interlace (§2.2 p14, p17): `line` is the picture's line (0-447), which the
//! screens, the line scroll, line window, line color and back screen tables all count in
//! (pp.138, 172, 175, 184: "line data of odd and even fields are stored together"); the
//! window registers' vertical coordinates count field lines (Table 8.2, p183), and so does the
//! sprite layer (Choice: VDP1's framebuffer is one field's lines, whether VDP1 draws in double
//! interlace or not; untested); a screen in mosaic shows as in single-density (pp.117, 119:
//! its vertical coordinate is the field's line). Single-density interlace draws as
//! non-interlace.
//!
//! Not yet (later milestones): RPRCTL's once-only parameter reads, external input, VRAM
//! cycle-pattern and rotation bank restrictions (every screen reads VRAM freely here), the
//! 8 Mbit VRAM.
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
    /// VDP1 is in rotation 16 or rotation 8 (TVMR TVM 01xb): VDP2 reads the framebuffer through
    /// rotation parameter A (p.159).
    pub rotated: bool,
}

/// Register offsets (§16 register map, pp.297-310).
mod reg {
    pub const TVMD: usize = 0x00;
    pub const RAMCTL: usize = 0x0E;
    pub const BGON: usize = 0x20;
    pub const MZCTL: usize = 0x22;
    pub const SFSEL: usize = 0x24;
    pub const SFCODE: usize = 0x26;
    pub const CHCTLA: usize = 0x28;
    pub const CHCTLB: usize = 0x2A;
    pub const BMPNA: usize = 0x2C;
    pub const BMPNB: usize = 0x2E;
    /// PNCN0-PNCN3 and PNCR (RBG0) at 30h + 2n.
    pub const PNCN0: usize = 0x30;
    pub const PLSZ: usize = 0x3A;
    pub const MPOFN: usize = 0x3C;
    pub const MPOFR: usize = 0x3E;
    pub const MPABN0: usize = 0x40;
    /// MPABRA-MPOPRA; rotation parameter B's at 60h.
    pub const MPABRA: usize = 0x50;
    pub const SCXIN0: usize = 0x70;
    pub const SCXIN1: usize = 0x80;
    pub const SCXN2: usize = 0x90;
    pub const ZMCTL: usize = 0x98;
    pub const SCRCTL: usize = 0x9A;
    pub const VCSTAU: usize = 0x9C;
    /// LSTA0U/L; NBG1's LSTA1U/L at A4h.
    pub const LSTA0U: usize = 0xA0;
    pub const LCTAU: usize = 0xA8;
    pub const LCTAL: usize = 0xAA;
    pub const BKTAU: usize = 0xAC;
    pub const BKTAL: usize = 0xAE;
    pub const RPMD: usize = 0xB0;
    pub const KTCTL: usize = 0xB4;
    pub const KTAOF: usize = 0xB6;
    /// OVPNRA; OVPNRB at BAh.
    pub const OVPNRA: usize = 0xB8;
    pub const RPTAU: usize = 0xBC;
    pub const RPTAL: usize = 0xBE;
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
    pub const PRIR: usize = 0xFC;
    pub const CCRSA: usize = 0x100;
    pub const CCRNA: usize = 0x108;
    pub const CCRLB: usize = 0x10E;
    pub const CLOFEN: usize = 0x110;
    pub const CLOFSL: usize = 0x112;
    pub const COAR: usize = 0x114;
}

/// The layers in equal-priority order, highest first (Table 11.1, p.225), and their bit in
/// CLOFEN/CLOFSL (p.251-252). RBG1 is `Nbg(0)`: it takes NBG0's place and every NBG0 bit
/// (the "NBG0 (or RBG1)" bits, pp.280-288).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Layer {
    Sprite,
    Rbg0,
    Nbg(usize),
    Back,
    /// The line color screen (only ever a second image, §11.3).
    LineColor,
}

impl Layer {
    fn offset_bit(self) -> u32 {
        match self {
            Layer::Rbg0 => 4,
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

/// A cell-format map's layout (§4.7 pp.79-92): `across` x `down` planes (2 x 2 for the normal
/// screens, A-D; 4 x 4 for a rotation parameter's planes A-P, Fig 4.15 p.84; 2 x 4 for NBG0/NBG1
/// with quarter-reduction, Fig 4.16 p.85), each of `plane` pages of 64x64 cells.
#[derive(Clone, Copy)]
struct Map {
    /// Plane size code (p.80).
    plane: u16,
    /// The map offset (p.86): on top of the map registers, or the bitmap's boundary.
    offset: u32,
    /// The planes' map registers, A first.
    maps: [u32; 16],
    across: u32,
    down: u32,
}

impl Map {
    /// The map's size in dots (Tables 4.12-4.13, p.114).
    fn size(&self) -> (u32, u32) {
        let (pw, ph) = self.pages();
        (self.across * pw * 512, self.down * ph * 512)
    }

    /// A plane's pages across and down; 10b is not allowed (p.80): taken as 2x2.
    fn pages(&self) -> (u32, u32) {
        match self.plane {
            0 => (1, 1),
            1 => (2, 1),
            _ => (2, 2),
        }
    }
}

/// A scroll screen's settings, read from the registers: NBG0-NBG3 (`n` 0-3) or RBG0 (`n` 4,
/// its own registers: CHCTLB's R0 bits, PNCR, BMPNB, PRIR, CCRR, CRAOFB, the RBG0 bits of
/// BGON, SFSEL, SFPRMD, SFCCMD). RBG1 is read as NBG0 (p.285).
struct Screen {
    n: usize,
    /// Color-count code (Table 4.1).
    colors: u16,
    bitmap: bool,
    /// Bitmap size code (p.62; RBG0: R0BMSZ, so 512 dots wide) or, for cells, 2x2-cell
    /// characters.
    bitmap_size: u16,
    wide: bool,
    pncn: u16,
    map: Map,
    /// This line's horizontal scroll, horizontal increment and vertical coordinate before the
    /// vertical cell scroll, all with 8 fractional bits (§5.1-5.3).
    sx: u32,
    ix: u32,
    sy: u32,
    /// The vertical cell scroll table: (lead address, bytes a cell column) (§5.3 p.134).
    vcs: Option<(u32, u32)>,
    transparent_code: bool,
    prio: u8,
    /// Special priority mode (p.229).
    sprm: u16,
    sfcode: u8,
    cram_offset: u32,
    bmp_palette: u32,
    bmp_pr: bool,
    /// The bitmap's special color calculation bit (BMPNA/BMPNB, p.111).
    bmp_cc: bool,
    /// Special color calculation mode (SFCCMD, p.247).
    sccm: u16,
    /// Color calculation ratio (CCRNA/CCRNB/CCRR, p.243).
    ratio: u8,
    /// The horizontal mosaic size in dots (1: none; §4.11 p.118).
    mosaic: u32,
    /// The last cell's pattern name: (the map's address, the 8x8 cell in map space, the name).
    /// A line is drawn from frozen VRAM and registers, so the dots of a cell share one lookup.
    pn_cache: std::cell::Cell<(usize, u32, Option<PatternName>)>,
}

/// A screen's dot before its color: (dot code, palette, special priority bit, special color
/// calculation bit).
type Code = (u32, u32, bool, bool);

/// An 11.8 scroll value or a 3.8 increment from a register pair or a table's two words (Fig 5.4,
/// Fig 5.7: integer in the first word, fraction in bits 15-8 of the second).
fn fixed8(w: u32, int_mask: u32) -> u32 {
    (w >> 16 & int_mask) << 8 | (w >> 8 & 0xFF)
}

impl Screen {
    /// Screen `n`'s settings on `line`.
    fn read(v: &Vdp2, n: usize, line: u32) -> Screen {
        let chctla = v.reg16(reg::CHCTLA);
        let chctlb = v.reg16(reg::CHCTLB);
        let (colors, bitmap, bitmap_size, wide) = match n {
            0 => (chctla >> 4 & 7, chctla & 2 != 0, chctla >> 2 & 3, chctla & 1 != 0),
            1 => (chctla >> 12 & 3, chctla & 0x200 != 0, chctla >> 10 & 3, chctla & 0x100 != 0),
            2 => (chctlb >> 1 & 1, false, 0, chctlb & 1 != 0),
            3 => (chctlb >> 5 & 1, false, 0, chctlb & 0x10 != 0),
            // RBG0: R0CHCN, R0BMEN, R0BMSZ, R0CHSZ (pp.59-66)
            _ => (chctlb >> 12 & 7, chctlb & 0x200 != 0, chctlb >> 10 & 1, chctlb & 0x100 != 0),
        };
        let (sx, ix, sy, vcs) = match n {
            0 | 1 => Screen::scroll(v, n, line),
            // NBG2/NBG3: integer scroll, increments fixed at 1 (p.128)
            2 | 3 => {
                let b = reg::SCXN2 + 4 * (n - 2);
                let sy = ((v.reg16(b + 2) & 0x7FF) as u32) << 8;
                (((v.reg16(b) & 0x7FF) as u32) << 8, 0x100, sy + (line << 8), None)
            }
            // RBG0's coordinates come from its rotation parameters
            _ => (0, 0x100, line << 8, None),
        };
        let prin = v.reg16(match n {
            0 | 1 => reg::PRINA,
            2 | 3 => reg::PRINB,
            _ => reg::PRIR,
        });
        let cram_offset = if n < 4 { v.reg16(reg::CRAOFA) >> (4 * n) & 7 } else { v.reg16(reg::CRAOFB) & 7 };
        let bmpn = if n < 4 { v.reg16(reg::BMPNA) >> (8 * n.min(1)) } else { v.reg16(reg::BMPNB) };
        let sfcode = v.reg16(reg::SFCODE);
        // NBG0/NBG1 reducible to 1/4 (N0ZMQT bit 1, N1ZMQT bit 9; p.129)
        let quarter = n < 2 && v.reg16(reg::ZMCTL) >> (8 * n + 1) & 1 != 0;
        let map = if n < 4 {
            Map {
                plane: v.reg16(reg::PLSZ) >> (2 * n) & 3,
                offset: (v.reg16(reg::MPOFN) >> (4 * n) & 7) as u32,
                maps: {
                    let mut m = [0; 16];
                    let four = |k: usize| {
                        let ab = v.reg16(reg::MPABN0 + 4 * k);
                        let cd = v.reg16(reg::MPABN0 + 4 * k + 2);
                        [(ab & 0x3F) as u32, (ab >> 8 & 0x3F) as u32, (cd & 0x3F) as u32, (cd >> 8 & 0x3F) as u32]
                    };
                    m[..4].copy_from_slice(&four(n));
                    if quarter {
                        // Choice: Fig 4.16 (p.85) draws NBG0's planes A-D over NBG2's (NBG1's over
                        // NBG3's) as one map 2 planes across and 4 down; read as NBG2's (NBG3's)
                        // map registers giving the lower two rows
                        m[4..8].copy_from_slice(&four(n + 2));
                    }
                    m
                },
                across: 2,
                down: if quarter { 4 } else { 2 },
            }
        } else {
            // RBG0's maps are its rotation parameters' (Param::map)
            Param::map(v, 0)
        };
        Screen {
            n,
            colors,
            bitmap,
            bitmap_size,
            wide,
            pncn: v.reg16(reg::PNCN0 + 2 * n),
            map,
            sx,
            ix,
            sy,
            vcs,
            transparent_code: v.reg16(reg::BGON) & (0x100 << n) == 0,
            prio: (prin >> (8 * (n & 1)) & 7) as u8,
            sprm: v.reg16(reg::SFPRMD) >> (2 * n) & 3,
            sfcode: if v.reg16(reg::SFSEL) >> n & 1 != 0 { (sfcode >> 8) as u8 } else { sfcode as u8 },
            cram_offset: cram_offset as u32,
            bmp_palette: (bmpn & 7) as u32,
            bmp_pr: bmpn & 0x20 != 0,
            bmp_cc: bmpn & 0x10 != 0,
            sccm: v.reg16(reg::SFCCMD) >> (2 * n) & 3,
            ratio: (v.reg16(reg::CCRNA + 2 * (n >> 1)) >> (8 * (n & 1)) & 0x1F) as u8,
            mosaic: 1,
            pn_cache: std::cell::Cell::new((0, 0, None)),
        }
    }

    /// NBG0/NBG1's scroll on `line` (§5.1-5.3 pp.122-141): the scroll and increment registers,
    /// with SCRCTL's line scroll table (horizontal scroll, vertical scroll, horizontal
    /// increment, in that order and only those enabled, one entry each 1, 2, 4 or 8 lines,
    /// pp.131-133, p.137) and vertical cell scroll table. Returns (horizontal scroll,
    /// horizontal increment, vertical coordinate, vertical cell scroll table).
    fn scroll(v: &Vdp2, n: usize, line: u32) -> (u32, u32, u32, Option<(u32, u32)>) {
        let b = if n == 0 { reg::SCXIN0 } else { reg::SCXIN1 };
        let pair = |i: usize, int_mask: u32| fixed8((v.reg16(b + i) as u32) << 16 | v.reg16(b + i + 2) as u32, int_mask);
        let (mut sx, mut sy, mut ix, iy) = (pair(0, 0x7FF), pair(4, 0x7FF), pair(8, 7), pair(12, 7));
        let scrctl = v.reg16(reg::SCRCTL);
        let ctl = (scrctl >> (8 * n) & 0x3F) as u32;
        // the vertical coordinate: increment * line counter + scroll (p.126)
        let mut counter = line;
        if ctl & 0xE != 0 {
            // Choice: the interval is in the picture's lines (1, 2, 4, 8; the same in
            // double-density interlace, p.138)
            let shift = ctl >> 4 & 3;
            let block = line >> shift;
            let entry = 4 * (ctl >> 1 & 7).count_ones();
            let lead = Screen::table_lead(v, reg::LSTA0U + 4 * n);
            let mut a = lead + block * entry;
            let mut next = |int_mask: u32| {
                let w = read32(v, a);
                a += 4;
                fixed8(w, int_mask)
            };
            // the table holds values relative to the registers (p.131)
            if ctl & 2 != 0 {
                sx = sx.wrapping_add(next(0x7FF));
            }
            if ctl & 4 != 0 {
                // Choice: the table's vertical scroll is the block's first line's coordinate;
                // the lines after it add the vertical increment (Fig 5.5's note, p.133)
                sy = sy.wrapping_add(next(0x7FF));
                counter = line - (block << shift);
            }
            if ctl & 8 != 0 {
                ix = next(7);
            }
        }
        // the vertical cell scroll table, NBG0's and NBG1's entries alternating when both use
        // it (Fig 5.8, p.136)
        let vcs = (ctl & 1 != 0).then(|| {
            let lead = Screen::table_lead(v, reg::VCSTAU);
            if scrctl & 0x101 == 0x101 { (lead + 4 * n as u32, 8) } else { (lead, 4) }
        });
        (sx, ix, (iy * counter).wrapping_add(sy), vcs)
    }

    /// A table's lead address from an address register pair, bits 18-1 times 4 (pp.140-141).
    fn table_lead(v: &Vdp2, u: usize) -> u32 {
        (((v.reg16(u) & 7) as u32) << 16 | (v.reg16(u + 2) & 0xFFFE) as u32) << 1
    }

    fn rgb(&self) -> bool {
        self.colors >= 3
    }

    /// The dot at display position (x, this line), or None where transparent.
    fn dot(&self, v: &Vdp2, cram: &Cram, x: u32) -> Option<Dot> {
        // display coordinate = increment * counter + scroll, the fraction discarded (p.126)
        let dx = (self.ix * x).wrapping_add(self.sx) >> 8;
        let mut sy = self.sy;
        if let Some((lead, stride)) = self.vcs {
            // Choice: the cells are the display's 8-dot columns, counted from its left edge
            // (p.134)
            sy = sy.wrapping_add(fixed8(read32(v, lead + x / 8 * stride), 0x7FF));
        }
        let dy = sy >> 8;
        let code = if self.bitmap { self.bitmap_code(v, self.map.offset, dx, dy) } else { self.cell_code(v, &self.map, dx, dy) };
        self.color(cram, code)
    }

    /// A dot's color, priority and color calculation condition from its code, or None where
    /// transparent.
    fn color(&self, cram: &Cram, (code, palette, pr, cc): Code) -> Option<Dot> {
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

    /// The bitmap's size in dots (p.62).
    fn bitmap_dims(&self) -> (u32, u32) {
        (if self.bitmap_size & 2 != 0 { 1024 } else { 512 }, if self.bitmap_size & 1 != 0 { 512 } else { 256 })
    }

    /// A bitmap dot: (dot code, palette, special priority bit) (§4.9 pp.93-113). The bitmap is
    /// at the map offset * 20000h (p.86) and repeats past its size (p.114).
    fn bitmap_code(&self, v: &Vdp2, offset: u32, x: u32, y: u32) -> Code {
        let (w, h) = self.bitmap_dims();
        let (x, y) = (x & (w - 1), y & (h - 1)); // 512 or 1024 by 256 or 512
        let bits = dot_bits(self.colors) as u32;
        let base = offset * 0x2_0000;
        let bit = (y * w + x) * bits;
        let code = fetch(v, base + bit / 8, bits, bit % 8);
        // the bitmap palette number register gives palette bits 6-4 (Fig 4.18, p.111)
        (code, self.bmp_palette << 4, self.bmp_pr, self.bmp_cc)
    }

    /// A cell-format dot at map position (x, y); the map repeats (Table 4.12, p.114).
    fn cell_code(&self, v: &Vdp2, map: &Map, x: u32, y: u32) -> Code {
        // every size here is a power of two (planes of 1 or 2 pages each way, maps of 2 or 4
        // planes), so masks and shifts stand for the divisions: this runs for every dot
        let (mw, mh) = map.size();
        debug_assert!(mw.is_power_of_two() && mh.is_power_of_two());
        let (x, y) = (x & (mw - 1), y & (mh - 1));
        let id = map as *const Map as usize;
        let cell = (x >> 3) | (y >> 3) << 16;
        let name = match self.pn_cache.get() {
            (i, c, Some(name)) if i == id && c == cell => name,
            _ => {
                let name = self.cell_name(v, map, x, y);
                self.pn_cache.set((id, cell, Some(name)));
                name
            }
        };
        self.char_code(v, name, x, y)
    }

    /// The pattern name covering map position (x, y), already wrapped to the map.
    fn cell_name(&self, v: &Vdp2, map: &Map, x: u32, y: u32) -> PatternName {
        let (pw, ph) = map.pages();
        let (pws, phs) = ((pw * 512).trailing_zeros(), (ph * 512).trailing_zeros());
        let plane = (y >> phs) * map.across + (x >> pws);
        let (px, py) = (x & ((1 << pws) - 1), y & ((1 << phs) - 1));
        let page = (py >> 9) * pw + (px >> 9);
        let (cx, cy) = ((px & 511) >> 3, (py & 511) >> 3);
        let two_word = self.pncn & 0x8000 == 0;
        let pn_bytes = if two_word { 4 } else { 2 };
        let chars_per_row = if self.wide { 32 } else { 64 };
        let page_bytes: u32 = chars_per_row * chars_per_row * pn_bytes;
        // the map register value (map offset on top, Fig 4.14) in page units, the plane's low
        // bits cleared for planes of 2 and 4 pages (Table 4.8, p.83); 4 Mbit of VRAM drops the
        // top bit (the address wraps in 512 KB)
        let value = map.offset << 6 | map.maps[plane as usize];
        let value = value & ((0x10_0000 >> page_bytes.trailing_zeros()) - 1) & !(pw * ph - 1);
        let (col, row) = if self.wide { (cx / 2, cy / 2) } else { (cx, cy) };
        let addr = value * page_bytes + page * page_bytes + (row * chars_per_row + col) * pn_bytes;
        let data = if two_word { read32(v, addr) } else { read16(v, addr) as u32 };
        decode_pattern_name(data, two_word, self.pncn, self.wide, self.colors == 0)
    }

    /// The dot of a character at (x, y) in character space (only x and y mod 16 count).
    fn char_code(&self, v: &Vdp2, name: PatternName, x: u32, y: u32) -> Code {
        // the cell within a 2x2 character, swapped by the flips (Fig 4.7, Fig 4.12)
        let (mut sx, mut sy) = if self.wide { ((x / 8) & 1, (y / 8) & 1) } else { (0, 0) };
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

/// Sign-extends the low `bits` bits.
fn sext(x: u32, bits: u32) -> i64 {
    ((x << (32 - bits)) as i32 >> (32 - bits)) as i64
}

/// A product of two values with 16 fractional bits. Choice: the manual gives no internal
/// precision; products keep 16 fractional bits, rounded toward minus infinity.
fn mul16(a: i64, b: i64) -> i64 {
    (a * b) >> 16
}

/// One coefficient (§6.4 pp.163-170, Fig 6.7 p.165).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Coefficient {
    /// The MSB: transparent dot, or in rotation parameter mode 2 parameter A's switch to B.
    msb: bool,
    /// The 24-bit data, sign-extended: 16 fractional bits as a scale coefficient (modes 0-2), 8
    /// as Xp (mode 3). A 1-word coefficient is its 15 bits sign-extended by 3 and shifted up
    /// by 6 (Fig 6.7's notes).
    value: i64,
    /// The 7-bit line color screen data (2-word coefficients only).
    line_color: u32,
}

/// One rotation parameter set (A or B) on one line: the §6.1 terms computed from its table
/// (pp.146-147), 16 fractional bits throughout, and its coefficient table, map and
/// screen-over settings.
struct Param {
    xsp: i64,
    ysp: i64,
    xp: i64,
    yp: i64,
    dx: i64,
    dy: i64,
    kx: i64,
    ky: i64,
    /// The coefficient table address at H = 0 and its increment a dot, in table entries with
    /// 16 fractional bits (p.152).
    ka: i64,
    dkax: i64,
    /// KTCTL's byte for this set (p.168): KTE bit 0, KDBS bit 1, KMD bits 3-2, KLCE bit 4.
    ktctl: u16,
    /// KTAOF's offset bits (p.170).
    ktaos: u32,
    map: Map,
    /// Screen-over process (p.81, p.115) and the screen-over pattern name (p.116).
    over: u16,
    over_pn: u16,
}

impl Param {
    /// Rotation parameter `b` (0 = A, 1 = B): planes A-P, plane size and map offset.
    fn map(v: &Vdp2, b: usize) -> Map {
        let mut maps = [0; 16];
        for (i, m) in maps.iter_mut().enumerate() {
            *m = (v.reg16(reg::MPABRA + 0x10 * b + 2 * (i / 2)) >> (8 * (i & 1)) & 0x3F) as u32;
        }
        Map { plane: v.reg16(reg::PLSZ) >> (8 + 4 * b) & 3, offset: (v.reg16(reg::MPOFR) >> (4 * b) & 7) as u32, maps, across: 4, down: 4 }
    }

    /// Rotation parameter `b`'s table address (p.159): RPTA18-7 * 100h + RPTA5-1 * 4 (RPTA6
    /// ignored), B 80h on.
    fn lead(v: &Vdp2, b: usize) -> u32 {
        let raw = ((v.reg16(reg::RPTAU) & 7) as u32) << 16 | (v.reg16(reg::RPTAL) & 0xFFFE) as u32;
        (raw << 1 & !0x80) + 0x80 * b as u32
    }

    /// Rotation parameter `b` on `line`, from its table in VRAM (Figs 6.2-6.4, pp.153-157).
    /// Choice: every line computes from the table as it is then, with Vcnt the display line;
    /// RPRCTL's once-only reads of Xst, Yst and KAst (p.158) need state that outlives a line
    /// and are not modelled.
    fn read(v: &Vdp2, b: usize, line: u32) -> Param {
        let lead = Param::lead(v, b);
        let word = |o: u32| read32(v, lead + o);
        // fixed-point fields: the fraction's top 10 bits at 15-6, the low 6 bits ignored
        let fixed = |o: u32, bits: u32| sext(word(o), bits) & !0x3F;
        // the viewpoint and center: a signed 13-bit integer in one word
        let int = |o: u32| sext(read16(v, lead + o) as u32, 14) << 16;
        let (xst, yst, zst) = (fixed(0x00, 29), fixed(0x04, 29), fixed(0x08, 29));
        let (dxst, dyst) = (fixed(0x0C, 19), fixed(0x10, 19));
        let (dx, dy) = (fixed(0x14, 19), fixed(0x18, 19));
        let [a, bb, c, d, e, f]: [i64; 6] = std::array::from_fn(|i| fixed(0x1C + 4 * i as u32, 20));
        let (px, py, pz) = (int(0x34), int(0x36), int(0x38));
        let (cx, cy, cz) = (int(0x3C), int(0x3E), int(0x40));
        let (mx, my) = (fixed(0x44, 30), fixed(0x48, 30));
        let (kx, ky) = (sext(word(0x4C), 24), sext(word(0x50), 24));
        let kast = (word(0x54) & !0x3F) as i64;
        let (dkast, dkax) = (fixed(0x58, 26), fixed(0x5C, 26));
        let vcnt = line as i64;
        // the screen point at the line's start (p.146), then the §6.1 terms (p.147)
        let (sx, sy) = (xst + dxst * vcnt, yst + dyst * vcnt);
        let ktctl = v.reg16(reg::KTCTL) >> (8 * b) & 0x1F;
        Param {
            xsp: mul16(a, sx - px) + mul16(bb, sy - py) + mul16(c, zst - pz),
            ysp: mul16(d, sx - px) + mul16(e, sy - py) + mul16(f, zst - pz),
            xp: mul16(a, px - cx) + mul16(bb, py - cy) + mul16(c, pz - cz) + cx + mx,
            yp: mul16(d, px - cx) + mul16(e, py - cy) + mul16(f, pz - cz) + cy + my,
            dx: mul16(a, dx) + mul16(bb, dy),
            dy: mul16(d, dx) + mul16(e, dy),
            kx,
            ky,
            ka: kast + dkast * vcnt,
            dkax,
            ktctl,
            ktaos: (v.reg16(reg::KTAOF) >> (8 * b) & 7) as u32,
            map: Param::map(v, b),
            over: v.reg16(reg::PLSZ) >> (10 + 4 * b) & 3,
            over_pn: v.reg16(reg::OVPNRA + 2 * b),
        }
    }

    fn coefficients(&self) -> bool {
        self.ktctl & 1 != 0
    }

    /// Reads coefficients per dot (a nonzero horizontal address increment).
    fn per_dot(&self) -> bool {
        self.coefficients() && self.dkax != 0
    }

    /// The coefficient for dot `h` (p.152: KAst + dKAst * V + dKAx * H), or None without a
    /// coefficient table. From VRAM at the offset register's bank (p.170) or, with CRKTE, from
    /// color RAM's second half (p.163). Choice: in color RAM a 2-word address wraps in the
    /// 800h bytes (only the integer part's low 10 bits count, p.163).
    fn coefficient(&self, v: &Vdp2, h: u32) -> Option<Coefficient> {
        if !self.coefficients() {
            return None;
        }
        let one_word = self.ktctl & 2 != 0;
        let index = ((self.ka + self.dkax * h as i64) >> 16) as u32 & 0xFFFF;
        let size = if one_word { 2 } else { 4 };
        let raw = if v.reg16(reg::RAMCTL) & 0x8000 != 0 {
            let at = |o: u32| {
                let i = 0x800 + (o & 0x7FF) as usize;
                u16::from_be_bytes([v.cram[i], v.cram[i + 1]]) as u32
            };
            let i = index * size;
            if one_word { at(i) } else { at(i) << 16 | at(i + 2) }
        } else if one_word {
            read16(v, (self.ktaos & 7) * 0x2_0000 + index * 2) as u32
        } else {
            read32(v, (self.ktaos & 3) * 0x4_0000 + index * 4)
        };
        Some(if one_word {
            Coefficient { msb: raw & 0x8000 != 0, value: sext(raw & 0x7FFF, 15) << 6, line_color: 0 }
        } else {
            Coefficient { msb: raw & 0x8000_0000 != 0, value: sext(raw & 0xFF_FFFF, 24), line_color: raw >> 24 & 0x7F }
        })
    }

    /// The map position of dot `h`, with the coefficient (if any) used per the coefficient data
    /// mode (p.163, p.169): X = kx(Xsp + dX H) + Xp, Y = ky(Ysp + dY H) + Yp (p.147).
    fn position(&self, h: u32, k: Option<Coefficient>) -> (i64, i64) {
        let (mut kx, mut ky, mut xp) = (self.kx, self.ky, self.xp);
        if let Some(k) = k {
            match self.ktctl >> 2 & 3 {
                0 => (kx, ky) = (k.value, k.value),
                1 => kx = k.value,
                2 => ky = k.value,
                _ => xp = k.value << 8,
            }
        }
        let h = h as i64;
        ((mul16(kx, self.xsp + self.dx * h) + xp) >> 16, (mul16(ky, self.ysp + self.dy * h) + self.yp) >> 16)
    }
}

/// A rotation scroll screen on one line (Chapter 6 pp.144-170): RBG0, which shows rotation
/// parameter A, B or both (RPMD, p.162), or RBG1, which shows B with NBG0's registers.
struct Rotation {
    screen: Screen,
    layer: Layer,
    /// Its transparency window's control byte.
    win: usize,
    /// RPMD's mode (RBG1: always B).
    mode: u16,
    rbg1: bool,
    params: [Param; 2],
}

impl Rotation {
    fn read(v: &Vdp2, line: u32, rbg1: bool) -> Rotation {
        let mut screen = Screen::read(v, if rbg1 { 0 } else { 4 }, line);
        if rbg1 {
            // RBG1 is cell format only (p.285)
            screen.bitmap = false;
        }
        Rotation {
            screen,
            layer: if rbg1 { Layer::Nbg(0) } else { Layer::Rbg0 },
            win: if rbg1 { 0 } else { 4 },
            mode: if rbg1 { 1 } else { v.reg16(reg::RPMD) & 3 },
            rbg1,
            params: [Param::read(v, 0, line), Param::read(v, 1, line)],
        }
    }

    /// The dot at x, or None where transparent, and the 7-bit line color screen data from the
    /// coefficients there (p.164), if any. `in_window`: x is in the rotation parameter window's
    /// active area.
    fn sample(&self, v: &Vdp2, cram: &Cram, x: u32, in_window: bool) -> (Option<Dot>, Option<u32>) {
        let [a, b] = &self.params;
        // which parameter shows this dot (pp.160-162), and its coefficient
        let (sel, k) = match self.mode {
            0 => (0, a.coefficient(v, x)),
            1 => (1, b.coefficient(v, x)),
            2 => match a.coefficient(v, x) {
                // A's MSB switches to B; B's coefficients are then read per line when A's are
                // read per dot (p.162)
                Some(ka) if ka.msb => (1, b.coefficient(v, if a.per_dot() { 0 } else { x })),
                ka => (0, ka),
            },
            _ => {
                if in_window {
                    (1, b.coefficient(v, x))
                } else {
                    (0, a.coefficient(v, x))
                }
            }
        };
        // the line color screen data (p.164): A's table in modes 0 and 2 and beside RBG1, B's in
        // mode 1, the shown parameter's in mode 3; 2-word coefficients with KLCE only (p.168).
        // RBG1 gives none of its own.
        let lc_param = if self.mode == 2 { 0 } else { sel };
        let lc = if self.rbg1 {
            None
        } else {
            let p = &self.params[lc_param];
            let lk = if lc_param == sel { k } else { p.coefficient(v, x) };
            lk.filter(|_| p.ktctl & 0x12 == 0x10).map(|k| k.line_color)
        };
        // an MSB of 1 makes the dot transparent (Table 6.4, p.167): in mode 2, A's never gets
        // here with its MSB set
        if k.is_some_and(|k| k.msb) {
            return (None, lc);
        }
        let p = &self.params[sel];
        let (px, py) = p.position(x, k);
        let dot = self.code(v, p, px, py).and_then(|c| self.screen.color(cram, c));
        (dot, lc)
    }

    /// The dot code at map position (x, y) through the screen-over process (p.81, p.115).
    fn code(&self, v: &Vdp2, p: &Param, x: i64, y: i64) -> Option<Code> {
        let s = &self.screen;
        let (w, h) = if s.bitmap { s.bitmap_dims() } else { p.map.size() };
        let inside = |w: u32, h: u32| (0..w as i64).contains(&x) && (0..h as i64).contains(&y);
        match p.over {
            // the area repeats
            0 => {}
            // the screen-over pattern name's character repeats: a 1-word pattern name with the
            // pattern name control register's supplement data (p.115). Choice: with a bitmap
            // (not allowed, p.81) the area repeats
            1 if !s.bitmap => {
                if !inside(w, h) {
                    let name = decode_pattern_name(p.over_pn as u32, false, s.pncn, s.wide, s.colors == 0);
                    return Some(s.char_code(v, name, x.rem_euclid(16) as u32, y.rem_euclid(16) as u32));
                }
            }
            1 => {}
            // transparent outside
            2 => {
                if !inside(w, h) {
                    return None;
                }
            }
            // 0 <= X, Y < 512 whatever the size, transparent outside; a 256-line bitmap shows
            // twice in it (p.81)
            _ => {
                if !inside(512, 512) {
                    return None;
                }
            }
        }
        let (x, y) = (x.rem_euclid(w as i64) as u32, y.rem_euclid(h as i64) as u32);
        Some(if s.bitmap { s.bitmap_code(v, p.map.offset, x, y) } else { s.cell_code(v, &p.map, x, y) })
    }
}

/// A scroll screen being drawn.
enum Surface {
    Normal(Screen),
    Rotation(Box<Rotation>),
}

impl Surface {
    fn layer(&self) -> Layer {
        match self {
            Surface::Normal(s) => Layer::Nbg(s.n),
            Surface::Rotation(r) => r.layer,
        }
    }

    /// Its transparency window's control byte.
    fn win(&self) -> usize {
        match self {
            Surface::Normal(s) => s.n,
            Surface::Rotation(r) => r.win,
        }
    }

    /// The dot at x and RBG0's line color screen data there (Rotation::sample).
    fn sample(&self, v: &Vdp2, cram: &Cram, x: u32, rotation_window: bool) -> (Option<Dot>, Option<u32>) {
        // mosaic: every dot of an area shows its left column's (§4.11 p.117). Choice: the areas
        // are counted from the display's left edge and top line, and the whole sample (the
        // coefficient and line color data too) comes from that dot
        let m = match self {
            Surface::Normal(s) => s.mosaic,
            Surface::Rotation(r) => r.screen.mosaic,
        };
        let x = if m > 1 { x - x % m } else { x };
        match self {
            Surface::Normal(s) => (s.dot(v, cram, x), None),
            Surface::Rotation(r) => r.sample(v, cram, x, rotation_window),
        }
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

/// The framebuffer's rotated read on one line (p.159): rotation parameter A's screen start
/// (Xst, Yst) moved by the vertical increments (dXst, dYst) to the line's left end, then the
/// horizontal increments (dX, dY) a dot; no zoom, viewpoint or coefficients. The left end is
/// kept in 20 bits (sign, 10 integer, 9 fraction) and the increments in 12 (sign, 2 integer, 9
/// fraction), the other bits discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FbRotation {
    x: i64,
    y: i64,
    dx: i64,
    dy: i64,
}

impl FbRotation {
    fn read(v: &Vdp2, line: u32) -> FbRotation {
        let lead = Param::lead(v, 0);
        // the table's fixed-point words as Param::read takes them (16 fractional bits, the low 6
        // ignored), cut to 9
        let field = |o: u32, bits: u32| (sext(read32(v, lead + o), bits) & !0x3F) >> 7;
        let wrap = |x: i64, bits: u32| sext(x as u32, bits);
        let left = |st: u32, dst: u32| wrap(field(st, 29) + field(dst, 19) * line as i64, 20);
        FbRotation { x: left(0x00, 0x0C), y: left(0x04, 0x10), dx: wrap(field(0x14, 19), 12), dy: wrap(field(0x18, 19), 12) }
    }

    /// The framebuffer position read for display dot `h` (the 9-bit fractions floored).
    fn at(&self, h: u32) -> (i64, i64) {
        ((self.x + self.dx * h as i64) >> 9, (self.y + self.dy * h as i64) >> 9)
    }
}

/// The sprite dot at (x, line) (§9 pp.200-212) and its shade, and whether (x, line) is inside
/// the sprite window (§8.4 pp.190-191). With `rot` the framebuffer is read rotated (p.159).
fn sprite_dot(
    v: &Vdp2,
    sprite: &SpriteLayer,
    cram: &Cram,
    rot: Option<&FbRotation>,
    x: usize,
    line: usize,
) -> (Option<(Dot, Shade)>, bool) {
    let spctl = v.reg16(reg::SPCTL);
    let (x, line) = match rot {
        None => (x, line),
        Some(r) => {
            // positions off the framebuffer (512 x 256, or 512 x 512 in rotation 8) are
            // transparent (VDP1 User's Manual p.15)
            let (fx, fy) = r.at(x as u32);
            let bytes = if sprite.eight_bit { 1 } else { 2 };
            let height = (sprite.fb.len() / (sprite.width * bytes)) as i64;
            if !(0..sprite.width as i64).contains(&fx) || !(0..height).contains(&fy) {
                return (None, false);
            }
            (fx as usize, fy as usize)
        }
    };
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
fn window_spans(v: &Vdp2, line: u32, hreso: u16, double: bool) -> [Span; 2] {
    let mut spans = [Span::EMPTY; 2];
    for (w, span) in spans.iter_mut().enumerate() {
        let r = |i: usize| v.reg16(reg::WPSX0 + 8 * w + 2 * i);
        // vertical coordinates: 9 bits of lines, or in double-density interlace the field's
        // line in bits 8-1 (Table 8.2, p183)
        let (sy, ey, y) = if double {
            ((r(1) >> 1 & 0xFF) as u32, (r(3) >> 1 & 0xFF) as u32, line >> 1)
        } else {
            ((r(1) & 0x1FF) as u32, (r(3) & 0x1FF) as u32, line)
        };
        // a start past the end puts the whole line outside (p.185)
        if y < sy || y > ey {
            continue;
        }
        let lwtau = v.reg16(reg::LWTA0U + 4 * w);
        let (sx, ex) = if lwtau & 0x8000 != 0 {
            // the table's lead address (p.187); Choice: indexed by the picture's line (both
            // fields' lines in double-density interlace, p.185), each entry in the same units
            // as the rectangle registers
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
const WIN_ROTATION: usize = 6;
const WIN_CC: usize = 7;

/// A layer's bit in CCCTL's enables (p.240): NBG0-3 bits 0-3, RBG0 4, line color 5, sprite 6.
fn cc_enabled(ccctl: u16, layer: Layer) -> bool {
    match layer {
        Layer::Nbg(n) => ccctl >> n & 1 != 0,
        Layer::Rbg0 => ccctl & 0x10 != 0,
        Layer::LineColor => ccctl & 0x20 != 0,
        Layer::Sprite => ccctl & 0x40 != 0,
        Layer::Back => false,
    }
}

/// The line color screen's 11-bit color RAM address on `line`, from its table (§7.1
/// pp.172-174).
fn line_color(v: &Vdp2, line: u32) -> u32 {
    let u = v.reg16(reg::LCTAU);
    let lead = (((u & 7) as u32) << 16 | v.reg16(reg::LCTAL) as u32) * 2;
    let per_line = u & 0x8000 != 0;
    read16(v, lead + if per_line { line * 2 } else { 0 }) as u32 & 0x7FF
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
    let height = v.picture_height();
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
    // EXPERIMENT (diagnostics only, off by default): PEACH_VDP2_ONLY=<hex mask> keeps only the
    // screens whose BGON enable bits (NBG0-NBG3, RBG0-RBG1 in bits 0-5) are in the mask, to see
    // which screen draws what
    static ONLY: std::sync::OnceLock<Option<u16>> = std::sync::OnceLock::new();
    let only = *ONLY.get_or_init(|| std::env::var("PEACH_VDP2_ONLY").ok().and_then(|m| u16::from_str_radix(&m, 16).ok()));
    let bgon = v.reg16(reg::BGON) & only.map_or(0xFFFF, |m| m | 0xFFC0);
    // double-density interlace: the field's line, for what counts in field lines
    let double = v.double_density();
    let field_line = if double { line >> 1 } else { line };
    let rot = sprite.rotated.then(|| FbRotation::read(v, field_line));
    let rot = rot.as_ref();
    // mosaic (§4.11 pp.117-119): sizes of 1-16 dots; vertical for NBG0-NBG3 only (the rotation
    // screens take the horizontal size, p.119)
    let mzctl = v.reg16(reg::MZCTL);
    let (mosaic_h, mosaic_v) = ((mzctl >> 8 & 15) as u32 + 1, (mzctl >> 12) as u32 + 1);
    let mosaic = |bit: usize| mzctl >> bit & 1 != 0;
    // in equal-priority order (Table 11.1): RBG0, then NBG0 or RBG1, NBG1-3
    let mut screens: Vec<Surface> = Vec::with_capacity(5);
    if bgon & 0x10 != 0 {
        let mut r = Rotation::read(v, line, false);
        if mosaic(4) {
            r.screen.mosaic = mosaic_h;
        }
        screens.push(Surface::Rotation(Box::new(r)));
    }
    if bgon & 0x30 == 0x30 {
        // with RBG1 the normal scroll screens cannot be shown (p.49); Choice: R1ON without
        // R0ON (not allowed, p.49) shows nothing
        let mut r = Rotation::read(v, line, true);
        // RBG1 takes NBG0's enable (N0MZE "for NBG0 (or RBG1)", p.119)
        if mosaic(0) {
            r.screen.mosaic = mosaic_h;
        }
        screens.push(Surface::Rotation(Box::new(r)));
    } else {
        let n0 = Screen::read(v, 0, line);
        let n1 = Screen::read(v, 1, line);
        // screens a deep NBG0/NBG1 leaves no VRAM time for (p.61), and those NBG0/NBG1's
        // reduction enables take (Table 5.2, p.130): NBG2 (NBG3) when NBG0 (NBG1) is reducible
        // to 1/4, or to 1/2 in 256 colors. Choice: whether NBG0 (NBG1) is on or not, as for
        // p.61's limits; a deeper color count (not allowed with reduction, p.129) counts as 256
        let zmctl = v.reg16(reg::ZMCTL);
        let reduced = |n: usize, s: &Screen| {
            let z = zmctl >> (8 * n) & 3;
            z & 2 != 0 || (z == 1 && s.colors >= 1)
        };
        let shown = |n: usize| match n {
            1 => n0.colors < 4,
            2 => n0.colors < 2 && !reduced(0, &n0),
            3 => n0.colors < 4 && !matches!(n1.colors, 2 | 3) && !reduced(1, &n1),
            _ => true,
        };
        for n in 0..4 {
            if bgon >> n & 1 != 0 && shown(n) {
                let s = if mosaic(n) {
                    // the area's top line's scroll; no vertical cell scroll (p.119); in
                    // double-density interlace, as single-density (p.117): field lines
                    let l = field_line;
                    let mut s = Screen::read(v, n, l - l % mosaic_v);
                    s.mosaic = mosaic_h;
                    s.vcs = None;
                    s
                } else {
                    Screen::read(v, n, line)
                };
                screens.push(Surface::Normal(s));
            }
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
    let spans = window_spans(v, line, hreso, double);
    let wctl: [u8; 8] = std::array::from_fn(|i| (v.reg16(reg::WCTLA + 2 * (i >> 1)) >> (8 * (i & 1))) as u8);
    let back = Dot { rgb: back_color(v, line), prio: 0, cc: true, ratio: (ccrlb >> 8 & 0x1F) as u8, rgb_format: true };
    let lc_addr = line_color(v, line);
    let lc =
        (lnclen & 0x3F != 0).then(|| Dot { rgb: cram.color(lc_addr), prio: 0, cc: true, ratio: (ccrlb & 0x1F) as u8, rgb_format: false });
    // gradation (§12.4 pp.244-245): normal mode and color RAM mode 0 only
    let gradation = (ccctl & 0x8000 != 0 && cram.mode == 0 && normal)
        .then(|| match ccctl >> 12 & 7 {
            0 => Some(Layer::Sprite),
            1 => Some(Layer::Rbg0),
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
                    Layer::Sprite => sprite_dot(v, sprite, &cram, rot, x, field_line as usize).0.map(|(d, _)| d.rgb),
                    _ => screens.iter().find(|s| s.layer() == g).and_then(|s| {
                        let sprite_window = sprite_dot(v, sprite, &cram, rot, x, field_line as usize).1;
                        let rotation_window = window_active(wctl[WIN_ROTATION], &spans, x as i32, sprite_window);
                        s.sample(v, &cram, x as u32, rotation_window).0.map(|d| d.rgb)
                    }),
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
        let (sp, sprite_window) = sprite_dot(v, sprite, &cram, rot, x, field_line as usize);
        let xi = x as i32;
        // the layers present here, in equal-priority order; a screen's transparency window
        // makes it transparent in the window's active area (§8.5 p.192); Choice: the sprite's
        // also hides its shadow
        let mut stack = [(Layer::Back, back); 8];
        let mut len = 0;
        let mut shade = Shade::None;
        if let Some((d, s)) = sp
            && !window_active(wctl[WIN_SPRITE], &spans, xi, sprite_window)
        {
            stack[0] = (Layer::Sprite, d);
            shade = s;
            len = 1;
        }
        let rotation_window = window_active(wctl[WIN_ROTATION], &spans, xi, sprite_window);
        let mut lc_data = None;
        for s in &screens {
            let (d, data) = s.sample(v, &cram, x as u32, rotation_window);
            lc_data = lc_data.or(data);
            if !window_active(wctl[s.win()], &spans, xi, sprite_window)
                && let Some(d) = d
            {
                stack[len] = (s.layer(), d);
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
        // bits 0-3, RBG0 bit 4, sprite bit 5; not with gradation (p.245)
        let lc_bit = match top_layer {
            Layer::Nbg(n) => lnclen >> n & 1 != 0,
            Layer::Rbg0 => lnclen & 0x10 != 0,
            Layer::Sprite => lnclen & 0x20 != 0,
            _ => false,
        };
        let mut inserted = false;
        if let Some(mut lc) = lc
            && lc_bit
            && gradation.is_none()
            && len > 1
        {
            // RBG0's coefficients' line color data: the table's top 4 bits over the
            // coefficient's 7 (Fig 6.6, p.164)
            if let Some(d) = lc_data {
                lc.rgb = cram.color(lc_addr & 0x780 | d);
            }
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
        // bits 0-3, RBG0 bit 4, back screen bit 5); a sprite shadow shades the sprite itself
        let sden = match top_layer {
            Layer::Nbg(n) => sdctl >> n & 1 != 0,
            Layer::Rbg0 => sdctl & 0x10 != 0,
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
