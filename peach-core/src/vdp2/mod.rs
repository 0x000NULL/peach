//! VDP2: VRAM, color RAM, the registers, and the screen timing that drives the SCU's blanking
//! interrupts and timers (VDP2 User's Manual ST-058 §2; SCU Precautions ST-210 No.30-31).
//! The renderer arrives at M2.
//!
//! Timing (PAL: 313 lines, a choice, `LINES_PAL`, with the same line lengths):
//! an NTSC field is 263 lines of 1708 clocks in the 320/640 modes (VDP1 User's Manual
//! ST-013 Table 4.4; ST-210 No.30), 1820 in the 352/704 modes (Table 4.4's 352 row; ST-210
//! No.31's Timer 1 range, 1C6h counts at a quarter of the clock, agrees). Choices (CLEAN-ROOM
//! "Choices on ambiguities"): H-blank begins after the active dots (4 clocks a dot, 2 in
//! hi-res). V-blank-in is at the start of the first line past the visible height,
//! V-blank-out at the start of the field's last line (ST-210 No.30: T0C = 1 is the H-blank-in
//! just before the first visible line, and T0C = 0 fires with V-blank-out).

pub mod render;
pub mod worker;

pub const VRAM_SIZE: usize = 0x8_0000;
pub const CRAM_SIZE: usize = 0x1000;
pub const REGS_SIZE: usize = 0x200;

/// Lines in an NTSC field (ST-210 No.30).
pub const LINES_NTSC: u32 = 263;
/// Lines in a PAL field: a CHOICE (2026-10-28), no document gives it. Its basis
/// is ST-169's own arithmetic: the PAL clock, 26 687 500 Hz, over 1708 x 312.5 is exactly
/// 50.00 Hz, rounded up as NTSC's 262.5 is 263 here (the 625-line PAL broadcast standard agrees,
/// corroboration only).
pub const LINES_PAL: u32 = 313;

/// Register offsets (ST-058 p16-24).
pub mod reg {
    pub const TVMD: usize = 0x00;
    pub const EXTEN: usize = 0x02;
    pub const TVSTAT: usize = 0x04;
    pub const HCNT: usize = 0x08;
    pub const VCNT: usize = 0x0A;
}

#[derive(Clone)]
pub struct Vdp2 {
    pub vram: Box<[u8]>,
    pub cram: Box<[u8]>,
    pub regs: Box<[u8]>,
    /// When the current field's line 0 began, in system clocks.
    pub field_start: u64,
    /// System clocks per line (1708 or 1820, from the clock mode).
    pub line_cycles: u64,
    /// The H and V counters latched by the last read of EXTEN (EXLTEN = 0, p19).
    latch: (u16, u16),
    /// The field being scanned is odd (TVSTAT ODD, p23): always without interlace, alternating
    /// field by field in either interlace mode (`new_field`).
    pub odd: bool,
    /// Every write to VRAM, CRAM and the registers since the render worker was last sent them,
    /// when a worker draws the lines (`worker`); None when lines are drawn here.
    pub log: Option<Vec<Write>>,
    /// A PAL machine (TVSTAT's PAL flag, p.23): `LINES_PAL` a field and the 256-line mode.
    pub pal: bool,
}

/// Which of VDP2's memories a write went to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mem {
    Vram,
    Cram,
    Regs,
}

/// One write to VDP2, as the render worker replays it.
#[derive(Clone, Copy, Debug)]
pub struct Write {
    pub mem: Mem,
    pub off: u32,
    pub len: u8,
    pub data: [u8; 4],
}

impl Default for Vdp2 {
    fn default() -> Self {
        Vdp2 {
            vram: vec![0; VRAM_SIZE].into_boxed_slice(),
            cram: vec![0; CRAM_SIZE].into_boxed_slice(),
            regs: vec![0; REGS_SIZE].into_boxed_slice(),
            field_start: 0,
            line_cycles: LINE_CYCLES_320,
            latch: (0, 0),
            odd: true,
            log: None,
            pal: false,
        }
    }
}

pub const LINE_CYCLES_320: u64 = 427 * 4;
pub const LINE_CYCLES_352: u64 = 455 * 4;

impl Vdp2 {
    pub fn reg16(&self, off: usize) -> u16 {
        u16::from_be_bytes([self.regs[off & 0x1FE], self.regs[(off & 0x1FE) + 1]])
    }

    /// The horizontal resolution's active dots and clocks a dot (TVMD HRESO, p18).
    pub fn hres(&self) -> (u64, u64) {
        match self.reg16(reg::TVMD) & 7 {
            0 | 4 => (320, 4),
            1 | 5 => (352, 4),
            2 | 6 => (640, 2),
            _ => (704, 2),
        }
    }

    /// Visible lines (TVMD VRESO, p17): 256 is PAL only (taken as 240 on NTSC); 11b is not
    /// allowed (taken as 240).
    pub fn vres(&self) -> u32 {
        match self.reg16(reg::TVMD) >> 4 & 3 {
            0 => 224,
            2 if self.pal => 256,
            _ => 240,
        }
    }

    /// Double-density interlace (TVMD LSMD 11b, p17): the odd and even fields show different
    /// lines of a picture twice `vres` lines high (§2.2 p14).
    pub fn double_density(&self) -> bool {
        self.reg16(reg::TVMD) >> 6 & 3 == 3
    }

    /// The picture's height: `vres`, or twice it in double-density interlace.
    pub fn picture_height(&self) -> u32 {
        if self.double_density() { 2 * self.vres() } else { self.vres() }
    }

    /// A field begins: ODD alternates in either interlace mode and is 1 without (p23).
    /// Choice: every field is 263 lines (PAL: 313), interlaced or not.
    pub fn new_field(&mut self) {
        self.odd = if self.reg16(reg::TVMD) & 0x80 != 0 { !self.odd } else { true };
    }

    pub fn lines(&self) -> u32 {
        if self.pal { LINES_PAL } else { LINES_NTSC }
    }

    /// The clock in the line at which H-blank begins.
    pub fn hblank_at(&self) -> u64 {
        let (dots, clocks) = self.hres();
        dots * clocks
    }

    pub fn field_cycles(&self) -> u64 {
        self.lines() as u64 * self.line_cycles
    }

    /// (line, clock in the line) at `now`.
    pub fn position(&self, now: u64) -> (u32, u64) {
        let off = now.saturating_sub(self.field_start);
        ((off / self.line_cycles) as u32, off % self.line_cycles)
    }

    /// A register read at `now`: TVSTAT and the latched counters are live, the rest read back
    /// what was written.
    pub fn read(&mut self, off: usize, now: u64) -> u16 {
        match off & 0x1FE {
            reg::EXTEN => {
                if self.reg16(reg::EXTEN) & 0x200 == 0 {
                    self.latch = self.counters(now);
                }
                self.reg16(reg::EXTEN)
            }
            reg::TVSTAT => {
                let (line, x) = self.position(now);
                let vblank = line >= self.vres() && line + 1 < self.lines();
                let hblank = x >= self.hblank_at();
                // ODD and PAL (p23)
                (vblank as u16) << 3 | (hblank as u16) << 2 | (self.odd as u16) << 1 | self.pal as u16
            }
            reg::HCNT => self.latch.0,
            reg::VCNT => self.latch.1,
            o => self.reg16(o),
        }
    }

    /// HCNT/VCNT as Tables 2.3/2.4 lay them out: normal modes count dots in H8-H0 with HCT0
    /// invalid (0 here), hi-res uses all ten bits; V8-V0 above VCT0, which in double-density
    /// interlace is the field (0 odd, 1 even, Table 2.4) and otherwise invalid (0 here).
    fn counters(&self, now: u64) -> (u16, u16) {
        let (line, x) = self.position(now);
        let (_, clocks) = self.hres();
        let dot = (x / clocks) as u16;
        let h = if clocks == 4 { dot << 1 } else { dot };
        let even = self.double_density() && !self.odd;
        ((h & 0x3FF), ((line as u16) << 1 | even as u16) & 0x3FF)
    }

    pub fn write(&mut self, off: usize, v: u16) {
        let o = off & 0x1FE;
        if matches!(o, reg::TVSTAT | reg::HCNT | reg::VCNT) {
            return;
        }
        self.poke(Mem::Regs, o, &v.to_be_bytes());
    }

    /// Writes `bytes` (1, 2 or 4) at `off` in one of the memories, logging it for the worker.
    /// In color RAM mode 0 a write to the first half lands in the second half too (p.46).
    pub fn poke(&mut self, mem: Mem, off: usize, bytes: &[u8]) {
        if mem == Mem::Cram && off < CRAM_SIZE / 2 && self.reg16(0x0E) >> 12 & 3 == 0 {
            self.poke_one(mem, off + CRAM_SIZE / 2, bytes);
        }
        self.poke_one(mem, off, bytes);
    }

    fn poke_one(&mut self, mem: Mem, off: usize, bytes: &[u8]) {
        let m = match mem {
            Mem::Vram => &mut self.vram,
            Mem::Cram => &mut self.cram,
            Mem::Regs => &mut self.regs,
        };
        if off + bytes.len() > m.len() {
            return;
        }
        m[off..off + bytes.len()].copy_from_slice(bytes);
        if let Some(log) = &mut self.log {
            let mut data = [0; 4];
            data[..bytes.len()].copy_from_slice(bytes);
            log.push(Write { mem, off: off as u32, len: bytes.len() as u8, data });
        }
    }

    /// One of the memories, for reading.
    pub fn mem(&self, mem: Mem) -> &[u8] {
        match mem {
            Mem::Vram => &self.vram,
            Mem::Cram => &self.cram,
            Mem::Regs => &self.regs,
        }
    }

    /// Replays a logged write (the worker's mirror; a mode-0 mirror write is logged on its own).
    pub fn apply(&mut self, w: &Write) {
        self.poke_one(w.mem, w.off as usize, &w.data[..w.len as usize]);
    }
}

// the write log is the render worker's, rebuilt on load (Saturn::load_state)
crate::fields!(Vdp2 { vram, cram, regs, field_start, line_cycles, latch, odd, pal });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_ram_mode_0_writes_both_halves() {
        let mut v = Vdp2 { log: Some(Vec::new()), ..Default::default() };
        v.poke(Mem::Cram, 0x10, &[0x12, 0x34]);
        assert_eq!((&v.cram[0x10..0x12], &v.cram[0x810..0x812]), (&[0x12, 0x34][..], &[0x12, 0x34][..]));
        v.write(0x0E, 0x1000);
        v.poke(Mem::Cram, 0x20, &[0x56, 0x78]);
        assert_eq!(&v.cram[0x820..0x822], &[0, 0], "mode 1: one write");
        // the mirror replays the log to the same memory
        let mut m = Vdp2::default();
        for w in v.log.as_ref().unwrap() {
            m.apply(w);
        }
        assert_eq!(m.cram, v.cram);
    }

    #[test]
    fn odd_alternates_in_interlace_and_vct0_is_the_field_in_double_density() {
        let mut v = Vdp2::default();
        let odd = |v: &mut Vdp2| v.read(reg::TVSTAT, 0) & 2 != 0;
        v.new_field();
        assert!(odd(&mut v), "always 1 without interlace (p23)");
        v.write(reg::TVMD, 0x8080);
        v.new_field();
        let a = odd(&mut v);
        v.new_field();
        assert_ne!(a, odd(&mut v), "single-density interlace alternates");
        v.write(reg::TVMD, 0x80C0);
        for _ in 0..2 {
            v.new_field();
            v.read(reg::EXTEN, 0);
            let field = v.read(reg::VCNT, 0) & 1;
            assert_eq!(field, !odd(&mut v) as u16, "VCT0: 0 odd, 1 even (Table 2.4)");
        }
        v.write(reg::TVMD, 0x8000);
        v.new_field();
        assert!(odd(&mut v));
        v.read(reg::EXTEN, 0);
        assert_eq!(v.read(reg::VCNT, 0) & 1, 0, "VCT0 invalid (0) without interlace");
    }
}
