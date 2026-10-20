//! The VDP1 command list (VDP1 User's Manual ST-013 chapters 5-7 and 9; page numbers below are
//! the manual's printed ones).
//!
//! Every part is drawn as lines, as the manual describes (p8-10): a quadrangle (any sprite or a
//! polygon) is a run of lines from its left edge A-D to its right edge B-C, as many as the
//! longer of the two edges has pixels, each line stepping the character pattern along its
//! length. Choices where the manual is silent (CLEAN-ROOM "Choices on ambiguities"):
//! - Stepping: a segment from P to Q has max(|dx|, |dy|) + 1 points; point k is P + (Q - P)·k/m,
//!   rounded half up. Line i of n gets character row i·H/n; point k of a line of p points gets
//!   column k·W/p.
//! - The "anti-aliasing" of quadrangle lines (p9 Fig 1.6): when a line steps diagonally, the
//!   pixel at (new X, old Y) is also drawn, with the new pixel's color. Polyline and line
//!   commands are plain lines (p85 Fig 6.9: a 45° line under mesh draws nothing when it starts
//!   odd, so they are not filled).
//! - End codes are counted over the texels actually sampled, in drawing order.
//! - High-speed shrink applies to a line with fewer points than the character is wide: its
//!   column is forced even (EOS = 0) or odd (EOS = 1); end codes are ignored whenever HSS = 1
//!   (p86, p159).
//! - Pre-clipping only changes the time estimate: clipping is per pixel either way.
//! - In a zoom-point scaled sprite, a horizontal (vertical) inversion mirrors the zoom point's
//!   side (p7: "the draw area differs depending on inversion").
//! - Color calculation mode 5 (prohibited) draws as replace; color modes 6-7 and commands 3, 7,
//!   11-15 (prohibited) draw nothing; a return with no call goes to the next table.
//! - With 8 bits a pixel only the low 8 bits are written: no color calculation, and MSB ON is
//!   ignored (p159 requires MON = 1 there, which must still draw).
//! - Double interlace (FBCR DIE): only lines whose Y LSB equals DIL are drawn, into framebuffer
//!   line Y/2.
//! - The system clip, user clip and local coordinates persist from drawing to drawing (they are
//!   VDP1 registers); at power-on, which the manual leaves undefined (p111, p113, p117), they
//!   are the whole 512 x 256 framebuffer and (0, 0).
//! - Time: 16 cycles a command fetched, 1 a pixel considered, 6 a pixel under shadow or
//!   half-transparency (p95: "six times longer").

use super::Vdp1;

const VRAM_MASK: usize = super::VRAM_SIZE - 1;

/// Command codes (CMDCTRL bits 3-0, Table 6.1 p71).
mod cmd {
    pub const NORMAL: u16 = 0x0;
    pub const SCALED: u16 = 0x1;
    pub const DISTORTED: u16 = 0x2;
    pub const POLYGON: u16 = 0x4;
    pub const POLYLINE: u16 = 0x5;
    pub const LINE: u16 = 0x6;
    pub const USER_CLIP: u16 = 0x8;
    pub const SYSTEM_CLIP: u16 = 0x9;
    pub const LOCAL: u16 = 0xA;
}

/// CMDPMOD bits (p79-97).
mod pmod {
    pub const MON: u16 = 1 << 15;
    pub const HSS: u16 = 1 << 12;
    pub const PCLP: u16 = 1 << 11;
    pub const CLIP: u16 = 1 << 10;
    pub const CMOD: u16 = 1 << 9;
    pub const MESH: u16 = 1 << 8;
    pub const ECD: u16 = 1 << 7;
    pub const SPD: u16 = 1 << 6;
}

fn rd16(vram: &[u8], a: usize) -> u16 {
    u16::from_be_bytes([vram[a & VRAM_MASK], vram[(a + 1) & VRAM_MASK]])
}

/// A vertex coordinate: 11-bit two's complement, bit 10 the sign (p105).
fn coord(v: u16) -> i32 {
    ((v << 5) as i16 >> 5) as i32
}

/// `a + (b - a)·k/m` rounded half up (m > 0).
fn lerp(a: i32, b: i32, k: i32, m: i32) -> i32 {
    if m == 0 {
        return a;
    }
    let n = 2 * (b - a) as i64 * k as i64 + m as i64;
    a + n.div_euclid(2 * m as i64) as i32
}

type Pt = (i32, i32);

fn lerp_pt(p: Pt, q: Pt, k: i32, m: i32) -> Pt {
    (lerp(p.0, q.0, k, m), lerp(p.1, q.1, k, m))
}

fn steps(p: Pt, q: Pt) -> i32 {
    (q.0 - p.0).abs().max((q.1 - p.1).abs())
}

/// Gouraud values (R, G, B, each 0-31) at a point (p64).
type Rgb = [i32; 3];

fn rgb_of(v: u16) -> Rgb {
    [(v & 31) as i32, (v >> 5 & 31) as i32, (v >> 10 & 31) as i32]
}

fn lerp_rgb(a: Rgb, b: Rgb, k: i32, m: i32) -> Rgb {
    [lerp(a[0], b[0], k, m), lerp(a[1], b[1], k, m), lerp(a[2], b[2], k, m)]
}

/// Gouraud shading: each channel plus (table value - 10h), saturated (p64-65, Table 5.3).
fn gouraud(c: u16, g: Rgb) -> u16 {
    let ch = |shift: u16, gv: i32| (((c >> shift & 31) as i32 + gv - 0x10).clamp(0, 31) as u16) << shift;
    (c & 0x8000) | ch(0, g[0]) | ch(5, g[1]) | ch(10, g[2])
}

/// Each channel halved (half-luminance and shadow, p95); the MSB kept.
fn halve(c: u16) -> u16 {
    (c & 0x8000) | (c >> 1 & 0x3DEF)
}

/// The average of two RGB codes per channel (half-transparency, p95).
fn average(a: u16, b: u16) -> u16 {
    let ch = |shift: u16| (((a >> shift & 31) + (b >> shift & 31)) >> 1) << shift;
    0x8000 | ch(0) | ch(5) | ch(10)
}

/// One command table (Figure 5.5, p66).
#[derive(Clone, Copy)]
struct Cmd {
    ctrl: u16,
    pmod: u16,
    colr: u16,
    srca: u16,
    size: u16,
    x: [i32; 4],
    y: [i32; 4],
    grda: u16,
}

impl Cmd {
    fn read(vram: &[u8], a: usize) -> Cmd {
        let w = |o: usize| rd16(vram, a + o);
        Cmd {
            ctrl: w(0),
            pmod: w(4),
            colr: w(6),
            srca: w(8),
            size: w(0xA),
            x: [coord(w(0xC)), coord(w(0x10)), coord(w(0x14)), coord(w(0x18))],
            y: [coord(w(0xE)), coord(w(0x12)), coord(w(0x16)), coord(w(0x1A))],
            grda: w(0x1C),
        }
    }

    fn pt(&self, i: usize) -> Pt {
        (self.x[i], self.y[i])
    }
}

/// What a texel turns out to be.
enum Texel {
    Transparent,
    End,
    Color(u16),
}

/// The character pattern of a textured part (p60-63, p89-92).
struct Pattern {
    base: usize,
    w: i32,
    h: i32,
    mode: u16,
    colr: u16,
    flip_x: bool,
    flip_y: bool,
    spd: bool,
    end_codes: bool,
}

impl Pattern {
    fn texel(&self, vram: &[u8], u: i32, v: i32) -> Texel {
        let (u, v) = (u as usize, v as usize);
        let w = self.w as usize;
        let (raw, transparent, end, color) = match self.mode {
            0 | 1 => {
                let b = vram[(self.base + v * w / 2 + u / 2) & VRAM_MASK];
                let n = if u & 1 == 0 { b >> 4 } else { b & 15 } as u16;
                let color = if self.mode == 0 { (self.colr & 0xFFF0) | n } else { rd16(vram, (self.colr as usize) * 8 + 2 * n as usize) };
                (n, 0, 0xF, color)
            }
            2..=4 => {
                let b = vram[(self.base + v * w + u) & VRAM_MASK] as u16;
                let mask = [0x3F, 0x7F, 0xFF][self.mode as usize - 2];
                (b, 0, 0xFF, (self.colr & !mask) | (b & mask))
            }
            _ => {
                let c = rd16(vram, self.base + 2 * (v * w + u));
                (c, 0, 0x7FFF, c)
            }
        };
        if self.end_codes && raw == end {
            Texel::End
        } else if !self.spd && raw == transparent {
            Texel::Transparent
        } else {
            Texel::Color(color)
        }
    }
}

/// The internal coordinate registers (p110-117), kept in `Vdp1` between drawings.
#[derive(Clone, Copy, Debug)]
pub struct Regs {
    sys: Pt,
    user: (Pt, Pt),
    local: Pt,
}

impl Default for Regs {
    fn default() -> Self {
        Regs { sys: (511, 255), user: ((0, 0), (511, 255)), local: (0, 0) }
    }
}

struct Painter<'a> {
    vram: &'a [u8],
    fb: &'a mut [u8],
    eight: bool,
    width: i32,
    height: i32,
    /// Double interlace: the drawn line parity (FBCR DIE/DIL, p43).
    interlace: Option<i32>,
    eos: i32,
    regs: Regs,
    cycles: u64,
}

/// What a draw command asks of each pixel.
struct Paint<'p> {
    pmod: u16,
    pattern: Option<&'p Pattern>,
    color: u16,
    /// Gouraud values at A, B, C, D when calculation bit 2 is set.
    gour: Option<[Rgb; 4]>,
}

impl Paint<'_> {
    fn calc(&self) -> u16 {
        self.pmod & 7
    }
}

impl Painter<'_> {
    fn plot(&mut self, x: i32, y: i32, c: u16, g: Option<Rgb>, paint: &Paint) {
        let p = paint.pmod;
        let (sx, sy) = self.regs.sys;
        let calc = paint.calc();
        self.cycles += if matches!(calc, 1 | 3 | 7) { 6 } else { 1 };
        if x < 0 || y < 0 || x > sx || y > sy {
            return;
        }
        if p & pmod::CLIP != 0 {
            let ((x1, y1), (x2, y2)) = self.regs.user;
            let inside = x1 <= x && x <= x2 && y1 <= y && y <= y2;
            if inside == (p & pmod::CMOD != 0) {
                return;
            }
        }
        if p & pmod::MESH != 0 && (x ^ y) & 1 != 0 {
            return;
        }
        let fy = match self.interlace {
            Some(dil) if y & 1 != dil => return,
            Some(_) => y >> 1,
            None => y,
        };
        if x >= self.width || fy >= self.height {
            return;
        }
        let i = (fy * self.width + x) as usize;
        if self.eight {
            self.fb[i] = c as u8;
            return;
        }
        let at = 2 * i;
        let bg = u16::from_be_bytes([self.fb[at], self.fb[at + 1]]);
        let out = if p & pmod::MON != 0 {
            bg | 0x8000
        } else {
            let c = match (calc & 4 != 0, g) {
                (true, Some(g)) => gouraud(c, g),
                _ => c,
            };
            match calc {
                1 => {
                    if bg & 0x8000 == 0 {
                        return;
                    }
                    halve(bg)
                }
                2 | 6 => halve(c),
                3 | 7 if bg & 0x8000 != 0 => average(c, bg),
                _ => c,
            }
        };
        self.fb[at..at + 2].copy_from_slice(&out.to_be_bytes());
    }

    /// One line of a part from `p0` to `p1`: `row` is the character row for textured parts,
    /// `g0`/`g1` the Gouraud values at its ends, `fill` the quadrangle hole filling.
    #[allow(clippy::too_many_arguments)]
    fn segment(&mut self, p0: Pt, p1: Pt, row: i32, g0: Option<Rgb>, g1: Option<Rgb>, fill: bool, paint: &Paint) {
        let m = steps(p0, p1);
        let points = m + 1;
        let mut ends = 0;
        let mut prev: Option<Pt> = None;
        for k in 0..=m {
            let (x, y) = lerp_pt(p0, p1, k, m);
            let color = match paint.pattern {
                Some(t) => {
                    let mut u = k * t.w / points;
                    if t.flip_x {
                        u = t.w - 1 - u;
                    }
                    if paint.pmod & pmod::HSS != 0 && points < t.w {
                        u = ((u & !1) | self.eos).min(t.w - 1);
                    }
                    let v = if t.flip_y { t.h - 1 - row } else { row };
                    match t.texel(self.vram, u, v) {
                        Texel::Color(c) => c,
                        Texel::Transparent => {
                            prev = None;
                            continue;
                        }
                        Texel::End => {
                            ends += 1;
                            if ends == 2 {
                                break;
                            }
                            prev = None;
                            continue;
                        }
                    }
                }
                None => paint.color,
            };
            let g = match (g0, g1) {
                (Some(a), Some(b)) => Some(lerp_rgb(a, b, k, m)),
                _ => None,
            };
            if fill
                && let Some((px, py)) = prev
                && px != x
                && py != y
            {
                self.plot(x, py, color, g, paint);
            }
            self.plot(x, y, color, g, paint);
            prev = Some((x, y));
        }
    }

    /// A quadrangle A, B, C, D (sprites and polygons): lines from edge A-D to edge B-C.
    fn quad(&mut self, q: [Pt; 4], paint: &Paint) {
        let [a, b, c, d] = q;
        let n = steps(a, d).max(steps(b, c)) + 1;
        for i in 0..n {
            let l = lerp_pt(a, d, i, n - 1);
            let r = lerp_pt(b, c, i, n - 1);
            let row = paint.pattern.map_or(0, |t| i * t.h / n);
            let (gl, gr) = match paint.gour {
                Some(g) => (Some(lerp_rgb(g[0], g[3], i, n - 1)), Some(lerp_rgb(g[1], g[2], i, n - 1))),
                None => (None, None),
            };
            self.segment(l, r, row, gl, gr, true, paint);
        }
    }

    fn command(&mut self, c: &Cmd) {
        let lo = self.regs.local;
        let at = |p: Pt| (p.0 + lo.0, p.1 + lo.1);
        match c.ctrl & 0xF {
            cmd::SYSTEM_CLIP => self.regs.sys = (c.x[2], c.y[2]),
            cmd::USER_CLIP => self.regs.user = (c.pt(0), c.pt(2)),
            cmd::LOCAL => self.regs.local = c.pt(0),
            op @ (cmd::NORMAL | cmd::SCALED | cmd::DISTORTED) => {
                let mode = c.pmod >> 3 & 7;
                let (w, h) = ((c.size >> 8 & 0x3F) as i32 * 8, (c.size & 0xFF) as i32);
                if mode > 5 || w == 0 || h == 0 {
                    return;
                }
                let pattern = Pattern {
                    base: c.srca as usize * 8,
                    w,
                    h,
                    mode,
                    colr: c.colr,
                    flip_x: c.ctrl & 0x10 != 0,
                    flip_y: c.ctrl & 0x20 != 0,
                    spd: c.pmod & pmod::SPD != 0,
                    end_codes: c.pmod & (pmod::ECD | pmod::HSS) == 0,
                };
                let q = match op {
                    cmd::NORMAL => {
                        let a = at(c.pt(0));
                        [a, (a.0 + w - 1, a.1), (a.0 + w - 1, a.1 + h - 1), (a.0, a.1 + h - 1)]
                    }
                    cmd::SCALED => {
                        let (l, t, r, b) = scaled_area(c, pattern.flip_x, pattern.flip_y);
                        let (l, t) = at((l, t));
                        let (r, b) = at((r, b));
                        [(l, t), (r, t), (r, b), (l, b)]
                    }
                    _ => [at(c.pt(0)), at(c.pt(1)), at(c.pt(2)), at(c.pt(3))],
                };
                let paint = Paint { pmod: c.pmod, pattern: Some(&pattern), color: 0, gour: self.gour_table(c) };
                self.quad(q, &paint);
            }
            cmd::POLYGON => {
                let q = [at(c.pt(0)), at(c.pt(1)), at(c.pt(2)), at(c.pt(3))];
                let paint = Paint { pmod: c.pmod, pattern: None, color: c.colr, gour: self.gour_table(c) };
                self.quad(q, &paint);
            }
            cmd::POLYLINE => {
                let paint = Paint { pmod: c.pmod, pattern: None, color: c.colr, gour: self.gour_table(c) };
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    let (g0, g1) = (paint.gour.map(|g| g[i]), paint.gour.map(|g| g[j]));
                    self.segment(at(c.pt(i)), at(c.pt(j)), 0, g0, g1, false, &paint);
                }
            }
            cmd::LINE => {
                let paint = Paint { pmod: c.pmod, pattern: None, color: c.colr, gour: self.gour_table(c) };
                let (g0, g1) = (paint.gour.map(|g| g[0]), paint.gour.map(|g| g[1]));
                self.segment(at(c.pt(0)), at(c.pt(1)), 0, g0, g1, false, &paint);
            }
            _ => {}
        }
    }

    /// The Gouraud table's four values when calculation bit 2 is set (p64, p106).
    fn gour_table(&self, c: &Cmd) -> Option<[Rgb; 4]> {
        if c.pmod & 4 == 0 {
            return None;
        }
        let a = c.grda as usize * 8;
        Some([0, 1, 2, 3].map(|i| rgb_of(rd16(self.vram, a + 2 * i))))
    }
}

/// The drawing area of a scaled sprite (p73-76): vertices A and C, or the zoom point and the
/// display width (Figure 6.2). Returns (left, top, right, bottom) before local coordinates.
fn scaled_area(c: &Cmd, flip_x: bool, flip_y: bool) -> (i32, i32, i32, i32) {
    let zp = c.ctrl >> 8 & 0xF;
    if zp == 0 {
        return (c.x[0], c.y[0], c.x[2], c.y[2]);
    }
    let side = |s: u16, flip: bool| if flip && s != 2 { 4 - s } else { s };
    let span = |a: i32, w: i32, s: u16| match s {
        1 => (a, a + w),
        2 => (a - w / 2, a + (w + 1) / 2),
        _ => (a - w, a),
    };
    let (l, r) = span(c.x[0], c.x[1], side(zp & 3, flip_x));
    let (t, b) = span(c.y[0], c.y[1], side(zp >> 2 & 3, flip_y));
    (l, t, r, b)
}

/// Runs the command list into the draw framebuffer (p29-31). Sets `copr` and `end_fetched`;
/// returns the estimated cycles the drawing takes.
pub fn execute(v: &mut Vdp1) -> u64 {
    let tvm = v.tvmr & 7;
    let eight = v.eight_bit();
    // Table 4.2: 512 x 256 at 16 bits, 1024 x 256 high resolution, 512 x 512 rotation 8
    let (width, height) = match tvm {
        1 => (1024, 256),
        3 => (512, 512),
        _ => (512, 256),
    };
    let fbcr = v.fbcr;
    let Vdp1 { vram, fb, draw_fb, copr, end_fetched, coords, .. } = v;
    let mut p = Painter {
        vram,
        fb: &mut fb[*draw_fb],
        eight,
        width,
        height,
        interlace: (fbcr & 8 != 0).then_some((fbcr >> 2 & 1) as i32),
        eos: (fbcr >> 4 & 1) as i32,
        regs: *coords,
        cycles: 0,
    };
    let mut addr = 0usize;
    let mut ret: Option<usize> = None;
    *end_fetched = false;
    // a list that never ends is cut off (a runaway jump loop)
    for _ in 0..0x4000 {
        let c = Cmd::read(p.vram, addr);
        let link = rd16(p.vram, addr + 2) as usize * 8;
        *copr = (addr / 8) as u16;
        p.cycles += 16;
        if c.ctrl & 0x8000 != 0 {
            *end_fetched = true;
            break;
        }
        let jp = c.ctrl >> 12 & 7;
        if jp & 4 == 0 {
            if c.pmod & pmod::PCLP == 0 {
                p.cycles += 5;
            }
            p.command(&c);
        }
        let next = addr + 0x20;
        addr = match jp & 3 {
            0 => next,
            1 => link,
            2 => {
                ret = Some(next);
                link
            }
            _ => ret.take().unwrap_or(next),
        } & VRAM_MASK;
    }
    *coords = p.regs;
    p.cycles
}

crate::fields!(Regs { sys, user, local });

#[cfg(test)]
mod tests {
    use super::*;

    const FB_W: usize = 512;

    struct List {
        v: Vdp1,
        at: usize,
    }

    impl List {
        fn new() -> List {
            List { v: Vdp1::default(), at: 0 }
        }

        fn put16(&mut self, a: usize, w: u16) {
            self.v.vram[a..a + 2].copy_from_slice(&w.to_be_bytes());
        }

        /// Appends a command table: CMDCTRL, CMDPMOD, CMDCOLR, CMDSRCA, CMDSIZE, the four
        /// vertices, CMDGRDA.
        #[allow(clippy::too_many_arguments)]
        fn cmd(&mut self, ctrl: u16, pmod: u16, colr: u16, srca: u16, size: u16, xy: [(i32, i32); 4], grda: u16) {
            let a = self.at;
            self.put16(a, ctrl);
            self.put16(a + 4, pmod);
            self.put16(a + 6, colr);
            self.put16(a + 8, srca);
            self.put16(a + 0xA, size);
            for (i, (x, y)) in xy.iter().enumerate() {
                self.put16(a + 0xC + 4 * i, *x as u16);
                self.put16(a + 0xE + 4 * i, *y as u16);
            }
            self.put16(a + 0x1C, grda);
            self.at += 0x20;
        }

        fn sys_clip(&mut self, x: i32, y: i32) {
            self.cmd(cmd::SYSTEM_CLIP, 0, 0, 0, 0, [(0, 0), (0, 0), (x, y), (0, 0)], 0);
        }

        fn run(&mut self) -> u64 {
            self.put16(self.at, 0x8000);
            execute(&mut self.v)
        }

        fn px(&self, x: usize, y: usize) -> u16 {
            let i = 2 * (y * FB_W + x);
            u16::from_be_bytes([self.v.fb[0][i], self.v.fb[0][i + 1]])
        }

        fn set_px(&mut self, x: usize, y: usize, c: u16) {
            let i = 2 * (y * FB_W + x);
            self.v.fb[0][i..i + 2].copy_from_slice(&c.to_be_bytes());
        }

        /// Counts pixels with value `c` in the framebuffer.
        fn count(&self, c: u16) -> usize {
            (0..256 * FB_W).filter(|&i| u16::from_be_bytes([self.v.fb[0][2 * i], self.v.fb[0][2 * i + 1]]) == c).count()
        }
    }

    const RED: u16 = 0x801F;
    const GREEN: u16 = 0x83E0;
    const BLUE: u16 = 0xFC00;
    /// CMDPMOD for non-textured parts: ECD = SPD = 1 (p159).
    const NT: u16 = pmod::ECD | pmod::SPD;
    /// RGB mode, 16-bit texels.
    const RGB: u16 = 5 << 3;

    /// An 8x2 RGB character at 0x1000: row 0 = colors 1..8, row 1 = colors 9..16 (8000h | n).
    fn rgb_char(l: &mut List) {
        for i in 0..16u16 {
            l.put16(0x1000 + 2 * i as usize, 0x8000 | (i + 1));
        }
    }

    #[test]
    fn end_command_stops_and_reports() {
        let mut l = List::new();
        l.cmd(cmd::POLYGON, NT, RED, 0, 0, [(0, 0); 4], 0);
        let cycles = l.run();
        assert!(l.v.end_fetched);
        assert_eq!(l.v.copr, 4, "the end table at 20h, as address/8");
        assert!(cycles >= 32);
        assert_eq!(l.px(0, 0), RED, "four equal vertices draw one pixel (p127)");
        assert_eq!(l.count(RED), 1);
    }

    #[test]
    fn jump_modes_assign_call_return_and_skip() {
        let mut l = List::new();
        // 00: jump assign to 80; 80: jump call 100, then next is A0; 100: draw, jump return;
        // A0: skip next (not drawn); C0: end
        l.v.vram[0..2].copy_from_slice(&0x100Au16.to_be_bytes()); // local coords (0,0), jump assign
        l.v.vram[2..4].copy_from_slice(&(0x80u16 / 8).to_be_bytes());
        l.at = 0x80;
        l.cmd(0x200A, 0, 0, 0, 0, [(0, 0); 4], 0);
        l.v.vram[0x82..0x84].copy_from_slice(&(0x100u16 / 8).to_be_bytes());
        l.at = 0xA0;
        l.cmd(0x4000 | cmd::POLYGON, NT, BLUE, 0, 0, [(5, 5); 4], 0);
        l.put16(0xC0, 0x8000);
        l.at = 0x100;
        l.cmd(0x3000 | cmd::POLYGON, NT, RED, 0, 0, [(1, 1); 4], 0);
        execute(&mut l.v);
        assert_eq!(l.px(1, 1), RED, "the subroutine ran");
        assert_eq!(l.px(5, 5), 0, "the skipped table was not drawn");
        assert!(l.v.end_fetched);
        assert_eq!(l.v.copr, 0xC0 / 8);
    }

    #[test]
    fn polygon_fills_a_rectangle_inclusively() {
        let mut l = List::new();
        l.cmd(cmd::POLYGON, NT, GREEN, 0, 0, [(10, 20), (19, 20), (19, 24), (10, 24)], 0);
        l.run();
        assert_eq!(l.count(GREEN), 10 * 5);
        assert_eq!((l.px(10, 20), l.px(19, 24), l.px(20, 24), l.px(19, 25)), (GREEN, GREEN, 0, 0));
    }

    #[test]
    fn rotated_polygon_has_no_holes() {
        let mut l = List::new();
        // a diamond: every pixel strictly inside must be drawn (the hole filling, p9)
        l.cmd(cmd::POLYGON, NT, GREEN, 0, 0, [(50, 30), (70, 50), (50, 70), (30, 50)], 0);
        l.run();
        for y in 32..69 {
            let half = 20 - (y as i32 - 50).abs() - 1;
            for x in (50 - half)..=(50 + half) {
                assert_eq!(l.px(x as usize, y), GREEN, "hole at {x},{y}");
            }
        }
    }

    #[test]
    fn line_and_polyline() {
        let mut l = List::new();
        l.cmd(cmd::LINE, NT, RED, 0, 0, [(0, 0), (9, 3), (0, 0), (0, 0)], 0);
        l.cmd(cmd::POLYLINE, NT, BLUE, 0, 0, [(20, 20), (29, 20), (29, 29), (20, 29)], 0);
        l.run();
        assert_eq!(l.count(RED), 10, "an X-major line has max(|dx|,|dy|)+1 pixels");
        assert_eq!((l.px(0, 0), l.px(9, 3)), (RED, RED));
        assert_eq!(l.count(BLUE), 36, "a 10x10 outline");
        assert_eq!(l.px(25, 25), 0, "polylines are not filled");
    }

    #[test]
    fn normal_sprite_rgb_with_flips_and_transparency() {
        let mut l = List::new();
        rgb_char(&mut l);
        l.put16(0x1002, 0); // texel (1,0) transparent
        let size = (1 << 8) | 2;
        l.cmd(cmd::NORMAL, RGB, 0, 0x1000 / 8, size, [(4, 4), (0, 0), (0, 0), (0, 0)], 0);
        l.cmd(cmd::NORMAL | 0x10, RGB, 0, 0x1000 / 8, size, [(4, 10), (0, 0), (0, 0), (0, 0)], 0);
        l.cmd(cmd::NORMAL | 0x20, RGB | pmod::SPD, 0, 0x1000 / 8, size, [(4, 20), (0, 0), (0, 0), (0, 0)], 0);
        l.run();
        assert_eq!((l.px(4, 4), l.px(5, 4), l.px(11, 4), l.px(4, 5)), (0x8001, 0, 0x8008, 0x8009));
        assert_eq!((l.px(4, 10), l.px(11, 10), l.px(10, 10)), (0x8008, 0x8001, 0), "horizontal inversion");
        assert_eq!((l.px(4, 20), l.px(4, 21), l.px(5, 21)), (0x8009, 0x8001, 0x0000), "vertical; SPD writes 0000h");
    }

    #[test]
    fn color_bank_lookup_and_8bit_modes() {
        let mut l = List::new();
        // 4-bit texels 0..F in an 8x2 pattern at 0x2000
        for i in 0..8u8 {
            l.v.vram[0x2000 + i as usize] = (2 * i) << 4 | (2 * i + 1);
        }
        // lookup table at 0x2100
        for i in 0..16u16 {
            l.put16(0x2100 + 2 * i as usize, 0x8000 | (i << 10));
        }
        // 8-bit texels at 0x2200: 0xC1..
        for i in 0..8u8 {
            l.v.vram[0x2200 + i as usize] = 0xC1 + i;
        }
        let size = (1 << 8) | 2;
        l.cmd(cmd::NORMAL, 0, 0x1230, 0x2000 / 8, size, [(0, 0), (0, 0), (0, 0), (0, 0)], 0);
        l.cmd(cmd::NORMAL, 1 << 3, 0x2100 / 8, 0x2000 / 8, size, [(0, 4), (0, 0), (0, 0), (0, 0)], 0);
        for (i, mode) in [2u16, 3, 4].iter().enumerate() {
            l.cmd(cmd::NORMAL, mode << 3, 0xAB00, 0x2200 / 8, (1 << 8) | 1, [(0, 8 + i as i32), (0, 0), (0, 0), (0, 0)], 0);
        }
        l.run();
        assert_eq!((l.px(0, 0), l.px(1, 0), l.px(7, 1)), (0, 0x1231, 0), "texel 0 transparent, F an end code");
        assert_eq!(l.px(6, 1), 0x123E);
        assert_eq!((l.px(1, 4), l.px(2, 4)), (0x8400, 0x8800));
        assert_eq!(l.px(0, 8), 0xAB00 | 0x01, "64 colors: 6 bits");
        assert_eq!(l.px(0, 9), 0xAB00 | 0x41, "128 colors: 7 bits");
        assert_eq!(l.px(0, 10), 0xABC1, "256 colors");
    }

    #[test]
    fn end_codes_stop_the_row_at_the_second() {
        let mut l = List::new();
        // RGB row: 1, END, 2, END, 3 ... (8 wide)
        let row = [0x8001, 0x7FFF, 0x8002, 0x7FFF, 0x8003, 0x8004, 0x8005, 0x8006];
        for (i, c) in row.iter().enumerate() {
            l.put16(0x3000 + 2 * i, *c);
        }
        l.cmd(cmd::NORMAL, RGB, 0, 0x3000 / 8, (1 << 8) | 1, [(0, 0), (0, 0), (0, 0), (0, 0)], 0);
        l.cmd(cmd::NORMAL, RGB | pmod::ECD, 0, 0x3000 / 8, (1 << 8) | 1, [(0, 2), (0, 0), (0, 0), (0, 0)], 0);
        l.run();
        assert_eq!((l.px(0, 0), l.px(1, 0), l.px(2, 0), l.px(3, 0), l.px(4, 0)), (0x8001, 0, 0x8002, 0, 0));
        assert_eq!((l.px(1, 2), l.px(4, 2)), (0x7FFF, 0x8003), "ECD = 1: drawn as a color");
    }

    #[test]
    fn scaled_sprite_two_points_and_zoom() {
        let mut l = List::new();
        rgb_char(&mut l);
        let size = (1 << 8) | 2;
        // doubled: 16 x 4 from (0,0) to (15,3)
        l.cmd(cmd::SCALED, RGB, 0, 0x1000 / 8, size, [(0, 0), (0, 0), (15, 3), (0, 0)], 0);
        // inverted by coordinates: C left of A
        l.cmd(cmd::SCALED, RGB, 0, 0x1000 / 8, size, [(107, 10), (0, 0), (100, 11), (0, 0)], 0);
        // zoom point center-center at (200,50), width (8,2): left 196, right 204
        l.cmd(cmd::SCALED | 0x0A00, RGB, 0, 0x1000 / 8, size, [(200, 50), (8, 2), (0, 0), (0, 0)], 0);
        l.run();
        assert_eq!((l.px(0, 0), l.px(1, 0), l.px(2, 0), l.px(15, 3)), (0x8001, 0x8001, 0x8002, 0x8010));
        assert_eq!((l.px(107, 10), l.px(100, 10)), (0x8001, 0x8008));
        assert_eq!(l.px(195, 49), 0);
        assert_ne!(l.px(196, 49), 0, "top = 50 - 2/2");
        assert_ne!(l.px(204, 51), 0);
        assert_eq!(l.px(205, 51), 0);
    }

    #[test]
    fn zoom_point_area_follows_figure_6_2() {
        let c = Cmd { ctrl: 0x0500, pmod: 0, colr: 0, srca: 0, size: 0, x: [100, 40, 0, 0], y: [50, 30, 0, 0], grda: 0 };
        assert_eq!(scaled_area(&c, false, false), (100, 50, 140, 80), "upper-left: the p76 example");
        let c = Cmd { ctrl: 0x0F00, ..c };
        assert_eq!(scaled_area(&c, false, false), (60, 20, 100, 50));
        assert_eq!(scaled_area(&c, true, false), (100, 20, 140, 50), "an inversion mirrors the side");
    }

    #[test]
    fn distorted_sprite_rotated_90_degrees() {
        let mut l = List::new();
        rgb_char(&mut l);
        // A top-right, B bottom-right, C bottom-left, D top-left: rows run right to left
        l.cmd(cmd::DISTORTED, RGB, 0, 0x1000 / 8, (1 << 8) | 2, [(41, 10), (41, 17), (40, 17), (40, 10)], 0);
        l.run();
        assert_eq!((l.px(41, 10), l.px(41, 17), l.px(40, 10), l.px(40, 17)), (0x8001, 0x8008, 0x8009, 0x8010));
    }

    #[test]
    fn system_and_user_clipping_and_local_coordinates() {
        let mut l = List::new();
        l.sys_clip(15, 15);
        l.cmd(cmd::USER_CLIP, 0, 0, 0, 0, [(4, 4), (0, 0), (7, 7), (0, 0)], 0);
        l.cmd(cmd::POLYGON, NT, RED, 0, 0, [(0, 0), (19, 0), (19, 19), (0, 19)], 0);
        l.cmd(cmd::POLYGON, NT | pmod::CLIP, GREEN, 0, 0, [(0, 0), (19, 0), (19, 19), (0, 19)], 0);
        l.cmd(cmd::LOCAL, 0, 0, 0, 0, [(100, 100), (0, 0), (0, 0), (0, 0)], 0);
        l.sys_clip(511, 255);
        l.cmd(cmd::POLYGON, NT | pmod::CLIP | pmod::CMOD, BLUE, 0, 0, [(0, 0), (9, 0), (9, 9), (0, 9)], 0);
        l.run();
        assert_eq!(l.count(RED) + l.count(GREEN), 16 * 16, "the system clip is inclusive");
        assert_eq!(l.count(GREEN), 16, "inside drawing includes the edges");
        assert_eq!((l.px(4, 4), l.px(7, 7), l.px(8, 8)), (GREEN, GREEN, RED));
        // outside drawing: the local offset moves the part, not the clip; nothing at 100..109
        // is inside (4..7), so the whole 10x10 is drawn
        assert_eq!(l.count(BLUE), 100);
        assert_eq!(l.px(100, 100), BLUE);
    }

    #[test]
    fn outside_mode_excludes_the_rectangle_and_its_edges() {
        let mut l = List::new();
        l.cmd(cmd::USER_CLIP, 0, 0, 0, 0, [(2, 2), (0, 0), (3, 3), (0, 0)], 0);
        l.cmd(cmd::POLYGON, NT | pmod::CLIP | pmod::CMOD, BLUE, 0, 0, [(0, 0), (5, 0), (5, 5), (0, 5)], 0);
        l.run();
        assert_eq!(l.count(BLUE), 36 - 4);
        assert_eq!((l.px(2, 2), l.px(1, 2)), (0, BLUE));
    }

    #[test]
    fn mesh_draws_even_x_plus_y() {
        let mut l = List::new();
        l.cmd(cmd::POLYGON, NT | pmod::MESH, RED, 0, 0, [(0, 0), (3, 0), (3, 3), (0, 3)], 0);
        l.run();
        assert_eq!(l.count(RED), 8);
        assert_eq!((l.px(0, 0), l.px(1, 0), l.px(1, 1)), (RED, 0, RED));
    }

    #[test]
    fn color_calculation_modes() {
        let mut l = List::new();
        let bg = 0x8000 | 0x10 << 10 | 0x10 << 5 | 0x10; // grey 16
        let src = 0x8000 | 0x08 << 10 | 0x1E; // blue 8, red 30
        for x in 0..8 {
            l.set_px(x, 0, bg);
        }
        l.set_px(7, 0, 0x1234); // a color bank background (MSB 0)
        let poly = |l: &mut List, x: i32, calc: u16| l.cmd(cmd::POLYGON, NT | calc, src, 0, 0, [(x, 0); 4], 0);
        poly(&mut l, 0, 0);
        poly(&mut l, 1, 1);
        poly(&mut l, 2, 2);
        poly(&mut l, 3, 3);
        poly(&mut l, 7, 3);
        l.cmd(cmd::POLYGON, NT | 1, src, 0, 0, [(6, 0); 4], 0);
        l.set_px(6, 0, 0x1234);
        l.run();
        assert_eq!(l.px(0, 0), src, "replace");
        assert_eq!(l.px(1, 0), 0x8000 | 8 << 10 | 8 << 5 | 8, "shadow halves the background");
        assert_eq!(l.px(2, 0), 0x8000 | 4 << 10 | 15, "half-luminance");
        assert_eq!(l.px(3, 0), 0x8000 | 12 << 10 | 8 << 5 | 23, "half-transparent averages");
        assert_eq!(l.px(7, 0), src, "half-transparent over MSB 0 replaces");
        assert_eq!(l.px(6, 0), 0x1234, "shadow leaves MSB 0 alone");
    }

    #[test]
    fn gouraud_shading_line_and_polygon() {
        let mut l = List::new();
        // table at 0x400: A = 10h (no change), B = 1Fh red (+15), C = D = 00h (-16)
        l.put16(0x400, 0x10 << 10 | 0x10 << 5 | 0x10);
        l.put16(0x402, 0x10 << 10 | 0x10 << 5 | 0x1F);
        l.put16(0x404, 0);
        l.put16(0x406, 0);
        let grey = 0x8000 | 0x10 << 10 | 0x10 << 5 | 0x10;
        l.cmd(cmd::LINE, NT | 4, grey, 0, 0, [(0, 0), (15, 0), (0, 0), (0, 0)], 0x400 / 8);
        l.cmd(cmd::POLYGON, NT | 4, grey, 0, 0, [(0, 10), (15, 10), (15, 25), (0, 25)], 0x400 / 8);
        l.cmd(cmd::LINE, NT | 6, grey, 0, 0, [(0, 30), (15, 30), (0, 0), (0, 0)], 0x400 / 8);
        l.run();
        assert_eq!(l.px(0, 0), grey);
        assert_eq!(l.px(15, 0), 0x8000 | 0x10 << 10 | 0x10 << 5 | 31, "red saturates at 1Fh");
        assert_eq!(l.px(0, 25), 0x8000, "minus 10h everywhere");
        assert_eq!(l.px(15, 30), 0x8000 | 8 << 10 | 8 << 5 | 15, "Gouraud, then half-luminance");
    }

    #[test]
    fn gouraud_with_half_transparency_needs_an_rgb_background() {
        let mut l = List::new();
        // table: all four points +0Fh red (1Fh)
        for i in 0..4 {
            l.put16(0x400 + 2 * i, 0x10 << 10 | 0x10 << 5 | 0x1F);
        }
        let bg = 0x8000 | 0x10 << 10 | 0x10 << 5 | 0x10;
        l.set_px(0, 0, bg);
        l.set_px(1, 0, 0x0042);
        let src = 0x8000 | 0x10;
        l.cmd(cmd::POLYGON, NT | 7, src, 0, 0, [(0, 0), (1, 0), (1, 0), (0, 0)], 0x400 / 8);
        l.run();
        // Gouraud: red 10h + 0Fh = 1Fh; then averaged with the grey background where MSB = 1
        assert_eq!(l.px(0, 0), 0x8000 | 8 << 10 | 8 << 5 | 23);
        assert_eq!(l.px(1, 0), 0x8000 | 31, "MSB 0 background: Gouraud only");
    }

    #[test]
    fn msb_on_sets_only_the_msb() {
        let mut l = List::new();
        l.set_px(0, 0, 0x1234);
        l.cmd(cmd::POLYGON, NT | pmod::MON, RED, 0, 0, [(0, 0), (1, 0), (1, 0), (0, 0)], 0);
        l.run();
        assert_eq!((l.px(0, 0), l.px(1, 0)), (0x9234, 0x8000));
    }

    #[test]
    fn high_speed_shrink_samples_even_or_odd_columns() {
        let mut l = List::new();
        rgb_char(&mut l);
        // 8 texels into 4 pixels: plain sampling takes columns 0,2,4,6
        l.cmd(cmd::SCALED, RGB | pmod::HSS, 0, 0x1000 / 8, (1 << 8) | 1, [(0, 0), (0, 0), (3, 0), (0, 0)], 0);
        l.v.fbcr = 0x10; // EOS = 1: odd columns
        l.run();
        assert_eq!((l.px(0, 0), l.px(1, 0), l.px(3, 0)), (0x8002, 0x8004, 0x8008));
    }

    #[test]
    fn eight_bit_framebuffer_and_double_interlace() {
        let mut l = List::new();
        l.v.tvmr = 1; // high resolution: 1024 x 256, 8 bits
        l.sys_clip(1023, 255);
        l.cmd(cmd::POLYGON, NT, 0x12AB, 0, 0, [(700, 1), (701, 1), (701, 1), (700, 1)], 0);
        l.run();
        assert_eq!((l.v.fb[0][1024 + 700], l.v.fb[0][1024 + 701]), (0xAB, 0xAB));

        let mut l = List::new();
        l.v.fbcr = 0x8 | 0x4; // DIE, DIL = 1: odd lines only, at Y/2
        l.cmd(cmd::POLYGON, NT, RED, 0, 0, [(0, 0), (0, 0), (0, 3), (0, 3)], 0);
        l.run();
        assert_eq!((l.px(0, 0), l.px(0, 1), l.px(0, 2)), (RED, RED, 0));
        assert_eq!(l.count(RED), 2);
    }

    #[test]
    fn coordinates_are_eleven_bit_signed_and_clip_at_zero() {
        assert_eq!(coord(0xFFFF), -1);
        assert_eq!(coord(0x07FF), -1, "bit 10 is the sign");
        assert_eq!(coord(0x03FF), 1023);
        let mut l = List::new();
        l.cmd(cmd::POLYGON, NT, RED, 0, 0, [(-5, -5), (2, -5), (2, 2), (-5, 2)], 0);
        l.run();
        assert_eq!(l.count(RED), 9);
    }

    /// docs/VDP1.md's rule, written from that text alone (not from the renderer): the pixels a
    /// quadrangle covers, before clipping.
    fn written_rule(q: [Pt; 4]) -> std::collections::HashSet<Pt> {
        // `p + (q - p)·k/m`, each coordinate rounded half up, as an exact rational
        fn point(p: Pt, q: Pt, k: i64, m: i64) -> Pt {
            if m == 0 {
                return p;
            }
            let round = |a: i32, b: i32| {
                // (a·m + (b - a)·k) / m + 1/2, floored
                let num = 2 * (a as i64 * m + (b - a) as i64 * k) + m;
                num.div_euclid(2 * m) as i32
            };
            (round(p.0, q.0), round(p.1, q.1))
        }
        let steps = |p: Pt, q: Pt| ((q.0 - p.0).abs().max((q.1 - p.1).abs())) as i64;
        let [a, b, c, d] = q;
        let n = steps(a, d).max(steps(b, c)) + 1;
        let mut cover = std::collections::HashSet::new();
        for i in 0..n {
            let (l, r) = (point(a, d, i, n - 1), point(b, c, i, n - 1));
            let m = steps(l, r);
            let mut last: Option<Pt> = None;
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

    #[test]
    fn distorted_sprites_cover_by_the_written_rule() {
        // hand-picked: convex, concave, a bow-tie, a triangle, a line, a point, steep and shallow
        // slivers, off the framebuffer's edges, and a large one
        let mut shapes: Vec<[Pt; 4]> = vec![
            [(10, 10), (60, 14), (55, 70), (8, 50)],
            [(100, 10), (160, 40), (120, 30), (100, 80)],
            [(20, 100), (80, 160), (80, 100), (20, 160)],
            [(150, 100), (200, 100), (175, 150), (175, 150)],
            [(30, 200), (30, 200), (90, 230), (90, 230)],
            [(250, 20), (250, 20), (250, 20), (250, 20)],
            [(300, 10), (302, 10), (330, 120), (328, 120)],
            [(300, 150), (420, 152), (420, 153), (300, 151)],
            [(-20, -15), (25, -5), (30, 20), (-10, 25)],
            [(490, 230), (530, 240), (520, 270), (480, 262)],
            [(40, 20), (470, 60), (430, 240), (20, 200)],
        ];
        // and pseudo-random quadrangles (a fixed LCG, so the test is the same every run)
        let mut s: u32 = 0x5EAC_4001;
        let mut next = |r: i32| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 16) as i32 % r
        };
        for _ in 0..300 {
            let (ox, oy) = (next(400) - 20, next(200) - 20);
            let mut q = [(0, 0); 4];
            for v in &mut q {
                *v = (ox + next(120) - 20, oy + next(90) - 20);
            }
            shapes.push(q);
        }
        for q in shapes {
            let mut l = List::new();
            for i in 0..64 {
                l.put16(0x1000 + 2 * i, 0x8001);
            }
            // an opaque 8x8 RGB character, end codes off: every covered pixel is written
            l.cmd(cmd::DISTORTED, RGB | NT, 0, 0x1000 / 8, (1 << 8) | 8, q, 0);
            l.run();
            let want: std::collections::HashSet<Pt> =
                written_rule(q).into_iter().filter(|&(x, y)| (0..FB_W as i32).contains(&x) && (0..256).contains(&y)).collect();
            for y in 0..256 {
                for x in 0..FB_W {
                    let drawn = l.px(x, y) != 0;
                    assert_eq!(drawn, want.contains(&(x as i32, y as i32)), "{q:?}: pixel {x},{y}");
                }
            }
        }
    }
}
