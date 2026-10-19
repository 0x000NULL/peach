//! The SCU (SCU User's Manual ST-097, SCU Precautions ST-210): the interrupt controller, the
//! three DMA levels, Timers 0 and 1, the A-bus and SDRAM settings, and the DSP (`dsp`).
//!
//! The DMA transfers themselves move memory, so they run in `Bus` (`Bus::scu_dma`); this module
//! keeps the registers and decides what starts and when it ends.

mod dma;
pub mod dsp;

/// IST/IMS bits (Table 2.1, p27).
pub mod irq {
    pub const VBLANK_IN: u32 = 0;
    pub const VBLANK_OUT: u32 = 1;
    pub const HBLANK_IN: u32 = 2;
    pub const TIMER0: u32 = 3;
    pub const TIMER1: u32 = 4;
    pub const DSP_END: u32 = 5;
    pub const SOUND: u32 = 6;
    pub const SMPC: u32 = 7;
    pub const PAD: u32 = 8;
    pub const DMA2_END: u32 = 9;
    pub const DMA1_END: u32 = 10;
    pub const DMA0_END: u32 = 11;
    pub const DMA_ILLEGAL: u32 = 12;
    pub const SPRITE_END: u32 = 13;
}

/// Vector and level of each internal source (Table 2.1), indexed by IST bit.
const SOURCES: [(u8, u8); 14] = [
    (0x40, 0xF),
    (0x41, 0xE),
    (0x42, 0xD),
    (0x43, 0xC),
    (0x44, 0xB),
    (0x45, 0xA),
    (0x46, 0x9),
    (0x47, 0x8),
    (0x48, 0x8),
    (0x49, 0x6),
    (0x4A, 0x6),
    (0x4B, 0x5),
    (0x4C, 0x3),
    (0x4D, 0x2),
];

/// DMA start factors (DxMD bits 2-0, Table 3.4).
pub mod factor {
    pub const VBLANK_IN: u32 = 0;
    pub const VBLANK_OUT: u32 = 1;
    pub const HBLANK_IN: u32 = 2;
    pub const TIMER0: u32 = 3;
    pub const TIMER1: u32 = 4;
    pub const SOUND: u32 = 5;
    pub const SPRITE_END: u32 = 6;
    pub const GO: u32 = 7;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DmaLevel {
    /// DxR, DxW (bits 26-0), DxC (20 bits at level 0, 12 at levels 1-2).
    pub r: u32,
    pub w: u32,
    pub c: u32,
    /// DxAD: bit 8 read add (0 none, 1 four bytes), bits 2-0 write add (0, 2, 4 ... 128).
    pub ad: u32,
    pub en: bool,
    /// DxMD: bit 24 indirect, bit 16 read update, bit 8 write update, bits 2-0 start factor.
    pub md: u32,
    /// The running transfer ends (its end interrupt) at this time; None when idle.
    pub ends: Option<u64>,
    /// A start factor that arrived while running, held once (ST-210 No.22).
    pub held: bool,
}

impl DmaLevel {
    pub fn indirect(&self) -> bool {
        self.md & 1 << 24 != 0
    }
    pub fn read_update(&self) -> bool {
        self.md & 1 << 16 != 0
    }
    pub fn write_update(&self) -> bool {
        self.md & 1 << 8 != 0
    }
    pub fn factor(&self) -> u32 {
        self.md & 7
    }
    /// Bytes added to the read address per long word (Table 3.2).
    pub fn read_add(&self) -> u32 {
        if self.ad & 0x100 != 0 { 4 } else { 0 }
    }
    /// Bytes added to the write address per write unit (Table 3.3).
    pub fn write_add(&self) -> u32 {
        match self.ad & 7 {
            0 => 0,
            n => 1 << n,
        }
    }
}

pub struct Scu {
    pub dma: [DmaLevel; 3],
    pub ims: u32,
    pub ist: u32,
    pub aiack: u32,
    pub asr0: u32,
    pub asr1: u32,
    pub aref: u32,
    pub rsel: u32,
    pub t0c: u32,
    pub t1s: u32,
    pub t1md: u32,
    /// Timer 0: H-blank-ins since V-blank-out (SCU p30).
    pub timer0: u32,
    /// Timer 0 matched on this line (for T1MD = 1).
    pub timer0_line: bool,
    /// When Timer 1 reaches 0 on this line, if it does.
    pub timer1_at: Option<u64>,
    pub dsp: dsp::Dsp,
    /// System time the DSP has been run up to.
    pub dsp_time: u64,
    /// The interrupt request offered to the master: (level, vector), level 0 = none.
    pub irl: (u8, u8),
    /// The last value written to each long register, for byte and word writes.
    shadow: [u32; 64],
}

impl Default for Scu {
    fn default() -> Self {
        let dma = DmaLevel { ad: 0x101, md: 7, ..Default::default() };
        Scu {
            dma: [dma; 3],
            ims: 0xBFFF,
            ist: 0,
            aiack: 0,
            asr0: 0,
            asr1: 0,
            // ARFEN = 1 at power-on (ST-210 No.33)
            aref: 0x10,
            rsel: 0,
            t0c: 0,
            t1s: 0,
            t1md: 0,
            timer0: 0,
            timer0_line: false,
            timer1_at: None,
            dsp: dsp::Dsp::default(),
            dsp_time: 0,
            irl: (0, 0),
            shadow: [0; 64],
        }
    }
}

/// What a register write asks the bus to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Start DMA level n now (GO with factor 111b).
    StartDma(usize),
}

impl Scu {
    /// Raises an internal interrupt source (sets its IST bit).
    pub fn raise(&mut self, bit: u32) {
        self.ist |= 1 << bit;
        self.update_irl();
    }

    /// The highest-priority unmasked pending source: highest level first, then Table 2.1's
    /// order. External (A-bus) sources are masked as a group by IMS bit 15; none exist yet.
    pub fn update_irl(&mut self) {
        let pending = self.ist & !self.ims & 0x3FFF;
        let mut best: (u8, u8) = (0, 0);
        for (bit, &(vec, lvl)) in SOURCES.iter().enumerate() {
            if pending & 1 << bit != 0 && lvl > best.0 {
                best = (lvl, vec);
            }
        }
        self.irl = best;
    }

    /// The master took the interrupt with `vector`: its IST bit is cleared. The manual does not
    /// say; ST-210 No.07 forbids writing IST, so taking the interrupt must be what clears it
    /// (CLEAN-ROOM "Choices on ambiguities").
    pub fn acknowledge(&mut self, vector: u8) {
        if let Some(bit) = SOURCES.iter().position(|&(v, _)| v == vector) {
            self.ist &= !(1 << bit);
        }
        self.update_irl();
    }

    /// The DMA levels a start factor starts (enabled, factor selected).
    pub fn levels_for(&self, f: u32) -> impl Iterator<Item = usize> + '_ {
        // level 2 first: the highest priority (p57)
        (0..3).rev().filter(move |&l| self.dma[l].en && self.dma[l].factor() == f)
    }

    /// The earliest pending DMA end.
    pub fn next_dma_end(&self) -> u64 {
        self.dma.iter().filter_map(|d| d.ends).min().unwrap_or(u64::MAX)
    }

    pub fn read(&mut self, off: u32) -> u32 {
        let o = (off & 0xFC) as usize;
        match o {
            0x00 | 0x20 | 0x40 => self.dma[o / 0x20].r,
            0x04 | 0x24 | 0x44 => self.dma[o / 0x20].w,
            0x7C => {
                // DSTA: operation flags (p48-50); the bus-access flags are not modelled
                let mut v = 0;
                for (l, d) in self.dma.iter().enumerate() {
                    if d.ends.is_some() {
                        v |= [1 << 4, 1 << 8, 1 << 12][l];
                    }
                }
                v
            }
            0x80 => self.dsp.read_ppaf(),
            0x8C => self.dsp.read_pdd(),
            0xA0 => self.ims,
            0xA4 => self.ist,
            0xA8 => self.aiack,
            0xC4 => self.rsel,
            // VER: no permitted document gives the value (CLEAN-ROOM open questions)
            0xC8 => 0,
            _ => 0,
        }
    }

    /// A long write to SCU register `off`.
    pub fn write(&mut self, off: u32, v: u32) -> Action {
        let o = (off & 0xFC) as usize;
        self.shadow[o / 4] = v;
        match o {
            0x00 | 0x20 | 0x40 => self.dma[o / 0x20].r = v & 0x07FF_FFFF,
            0x04 | 0x24 | 0x44 => self.dma[o / 0x20].w = v & 0x07FF_FFFF,
            0x08 => self.dma[0].c = v & 0xF_FFFF,
            0x28 | 0x48 => self.dma[o / 0x20].c = v & 0xFFF,
            0x0C | 0x2C | 0x4C => self.dma[o / 0x20].ad = v & 0x107,
            0x10 | 0x30 | 0x50 => {
                let l = o / 0x20;
                self.dma[l].en = v & 0x100 != 0;
                if self.dma[l].en && v & 1 != 0 && self.dma[l].factor() == factor::GO {
                    return Action::StartDma(l);
                }
            }
            0x14 | 0x34 | 0x54 => self.dma[o / 0x20].md = v & 0x0101_0107,
            0x80 => self.dsp.write_ppaf(v),
            0x84 => self.dsp.write_ppd(v),
            0x88 => self.dsp.write_pda(v),
            0x8C => self.dsp.write_pdd(v),
            0x90 => self.t0c = v & 0x3FF,
            0x94 => self.t1s = v & 0x1FF,
            0x98 => self.t1md = v & 0x101,
            0xA0 => {
                self.ims = v & 0xBFFF;
                self.update_irl();
            }
            0xA4 => {
                // write 0 clears, 1 keeps (p75), though ST-210 No.07 forbids writing it
                self.ist &= v;
                self.update_irl();
            }
            0xA8 => self.aiack = v & 1,
            0xB0 => self.asr0 = v,
            0xB4 => self.asr1 = v,
            0xB8 => self.aref = v & 0x1F,
            0xC4 => self.rsel = v & 1,
            _ => {}
        }
        Action::None
    }

    /// A byte or word write: merged into the register's last written value, then written whole.
    pub fn write_part(&mut self, off: u32, v: u32, size: u32) -> Action {
        let o = (off & 0xFC) as usize;
        let shift = (4 - size - (off & 3)) * 8;
        let mask = (if size == 2 { 0xFFFFu32 } else { 0xFF }) << shift;
        let merged = (self.shadow[o / 4] & !mask) | (v << shift & mask);
        self.write(o as u32, merged)
    }

    /// Timers are on (T1MD TENB, p72; taken to gate both timers' interrupts, CLEAN-ROOM).
    pub fn timers_on(&self) -> bool {
        self.t1md & 1 != 0
    }

    /// V-blank-out: Timer 0 clears; with T0C = 0 it fires now (ST-210 No.30). Returns whether
    /// Timer 0 fired.
    pub fn vblank_out(&mut self) -> bool {
        self.timer0 = 0;
        self.timer0_line = false;
        self.timer0_hit()
    }

    /// H-blank-in at `now` on a line of `line_cycles`: Timer 0 counts; Timer 1 reloads and is
    /// scheduled if it reaches 0 within the line. Returns whether Timer 0 fired.
    pub fn hblank_in(&mut self, now: u64, line_cycles: u64) -> bool {
        self.timer0 += 1;
        let hit = self.timer0_hit();
        self.timer0_line = hit;
        self.timer1_at = None;
        if self.timers_on() && (self.t1md & 0x100 == 0 || hit) {
            let count = if self.t1s == 0 { 512 } else { self.t1s as u64 };
            if count * 4 < line_cycles {
                self.timer1_at = Some(now + count * 4);
            }
        }
        hit
    }

    fn timer0_hit(&self) -> bool {
        self.timers_on() && self.timer0 == self.t0c
    }
}

crate::fields!(DmaLevel { r, w, c, ad, en, md, ends, held });
crate::fields!(Scu {
    dma,
    ims,
    ist,
    aiack,
    asr0,
    asr1,
    aref,
    rsel,
    t0c,
    t1s,
    t1md,
    timer0,
    timer0_line,
    timer1_at,
    dsp,
    dsp_time,
    irl,
    shadow
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_level_unmasked_source_is_offered_and_taking_it_clears_it() {
        let mut s = Scu::default();
        s.raise(irq::HBLANK_IN);
        assert_eq!(s.irl, (0, 0), "masked at power-on (IMS BFFFh)");
        s.write(0xA0, 0);
        assert_eq!(s.irl, (0xD, 0x42));
        s.raise(irq::VBLANK_IN);
        assert_eq!(s.irl, (0xF, 0x40));
        s.acknowledge(0x40);
        assert_eq!(s.ist, 1 << irq::HBLANK_IN);
        assert_eq!(s.irl, (0xD, 0x42));
        // SMPC and PAD share level 8: Table 2.1's order decides
        s.acknowledge(0x42);
        s.raise(irq::PAD);
        s.raise(irq::SMPC);
        assert_eq!(s.irl, (8, 0x47));
    }

    #[test]
    fn ist_writes_clear_with_zero_and_keep_with_one() {
        let mut s = Scu::default();
        s.raise(irq::TIMER0);
        s.raise(irq::TIMER1);
        s.write(0xA4, !(1 << irq::TIMER0));
        assert_eq!(s.read(0xA4), 1 << irq::TIMER1);
    }

    #[test]
    fn byte_and_word_writes_merge_into_the_register() {
        let mut s = Scu::default();
        s.write(0x14, 0x0101_0107);
        s.write_part(0x17, 0x03, 1);
        assert_eq!(s.dma[0].md, 0x0101_0103);
        s.write_part(0x92, 0x0123, 2);
        assert_eq!(s.t0c, 0x123);
    }

    #[test]
    fn go_starts_only_with_factor_111b_and_enable() {
        let mut s = Scu::default();
        assert_eq!(s.write(0x10, 0x101), Action::StartDma(0), "power-on DxMD is 7");
        s.write(0x34, 0);
        assert_eq!(s.write(0x30, 0x101), Action::None);
        assert_eq!(s.levels_for(factor::VBLANK_IN).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn timer1_fires_within_the_line_or_not_at_all() {
        let mut s = Scu { t1md: 1, t1s: 0x50, ..Default::default() };
        s.hblank_in(1000, 1708);
        assert_eq!(s.timer1_at, Some(1000 + 0x50 * 4));
        s.t1s = 0x1AB;
        s.hblank_in(3000, 1708);
        assert_eq!(s.timer1_at, None, "past the line (ST-210 No.31)");
        s.t1s = 0;
        s.hblank_in(5000, 1708);
        assert_eq!(s.timer1_at, None, "0 counts as 512");
    }
}
