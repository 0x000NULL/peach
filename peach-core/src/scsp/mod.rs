//! The SCSP (Saturn Custom Sound Processor), from the SCSP User's Manual ST-077 (R2, 1994-05-25):
//! the register map (§4.1, Figs 4.1-4.7), the 32 slots (`slot.rs`), the sound stack and FM
//! (pp.46-71), the digital mixer (pp.80-88), timers (pp.92-94), the interrupt controller
//! (pp.95-100) and the DMA (pp.101-102). One call of [`Scsp::sample`] is one 1/44.1 kHz sample.
//!
//! The DSP (chapter 5) is storage only: ST-077 names the microword's fields (Fig 5.1) but not
//! their bit positions, so its registers are kept and CPU-visible, MIXS is mixed into them, and
//! nothing executes; EFREG holds whatever a CPU wrote (docs/COMPAT.md "Known limits").
//! Arithmetic the manual leaves open is ours, in docs/SCSP.md.

pub mod slot;
pub mod tables;

use slot::Slot;

pub const RAM_SIZE: usize = 0x8_0000;
/// 68000 clocks per sample: 11.2896 MHz / 44.1 kHz.
pub const CLOCKS_PER_SAMPLE: u64 = 256;
pub const SAMPLE_RATE: u64 = 44_100;

/// Interrupt bits (Fig 4.63, Table 4.38).
pub mod irq {
    pub const MIDI_IN: u32 = 3;
    pub const DMA_END: u32 = 4;
    pub const CPU: u32 = 5;
    pub const TIMER_A: u32 = 6;
    pub const MIDI_OUT: u32 = 9;
    pub const SAMPLE: u32 = 10;
}

/// The DSP's register words, 100700h-100EE3h.
const DSP_BASE: usize = 0x700;
const DSP_WORDS: usize = (0xEE4 - DSP_BASE) / 2;
/// MIXS after TEMP (C00h) and MEMS (E00h-E7Fh): Figure 4.7, p.33.
const MIXS_BASE: usize = 0xE80;
const EFREG_BASE: usize = 0xEC0;

pub struct Scsp {
    pub ram: Box<[u8]>,
    pub slots: [Slot; 32],
    /// The common control registers 100400h-10042Fh as last written.
    common: [u16; 0x18],
    /// The sound stack (SOUS, 100600h): two generations of 32 slot outputs.
    pub stack: [i16; 64],
    /// Slot outputs on their way to the stack: written 5 slot-times after the slot reads its
    /// modulation (Fig 4.31 and equation 4.1's "≥ 5").
    pending: [Option<i16>; 8],
    dsp: Box<[u16]>,
    /// Samples since power-on.
    pub samples: u64,
    timers: [u8; 3],
    /// Each timer's prescaler: samples since its last count. It starts at the TIMx write
    /// ("counting begins immediately after the settings are set", p.94).
    prescale: [u32; 3],
    scipd: u16,
    scieb: u16,
    scilv: [u8; 3],
    mcipd: u16,
    mcieb: u16,
    /// The 68000's interrupt level from the pending, enabled sources.
    pub ipl: u8,
    /// The external digital input (EXTS0, EXTS1) for this sample: the CD's audio (left, right).
    pub exts: [i16; 2],
    noise: u32,
    /// A MIDI-out byte is "sending": the buffer empties at the next sample.
    midi_out_busy: bool,
}

impl Default for Scsp {
    fn default() -> Self {
        Scsp {
            ram: vec![0u8; RAM_SIZE].into_boxed_slice(),
            slots: std::array::from_fn(|_| Slot::default()),
            common: [0; 0x18],
            stack: [0; 64],
            pending: [None; 8],
            dsp: vec![0u16; DSP_WORDS].into_boxed_slice(),
            samples: 0,
            timers: [0; 3],
            prescale: [0; 3],
            scipd: 0,
            scieb: 0,
            scilv: [0; 3],
            mcipd: 0,
            mcieb: 0,
            ipl: 0,
            exts: [0; 2],
            noise: 1,
            midi_out_busy: false,
        }
    }
}

impl Scsp {
    pub fn ram16(&self, a: u32) -> u16 {
        let a = a as usize & (RAM_SIZE - 2);
        u16::from_be_bytes([self.ram[a], self.ram[a + 1]])
    }

    pub fn set_ram16(&mut self, a: u32, v: u16) {
        let a = a as usize & (RAM_SIZE - 2);
        self.ram[a..a + 2].copy_from_slice(&v.to_be_bytes());
    }

    fn common(&self, o: usize) -> u16 {
        self.common[(o - 0x400) / 2]
    }

    /// A register word read (`o` = the offset from 100000h, even). Write-only bits read 0 (p.35).
    pub fn read(&self, o: u32) -> u16 {
        let o = o as usize & 0xFFE;
        match o {
            0x000..=0x3FF => {
                let w = (o & 0x1F) / 2;
                if w < 12 { self.slots[o >> 5].regs[w] } else { 0 }
            }
            // MIEMP and MOEMP: no MIDI port, both buffers stay empty (pp.89-91)
            0x404 => 0x0900,
            0x408 => {
                let s = &self.slots[(self.common(0x408) >> 11) as usize];
                ((s.position() >> 12 & 15) << 7) as u16
            }
            0x416 => self.common(0x416) & 0x6000,
            0x41E => self.scieb,
            0x420 => self.scipd,
            0x42A => self.mcieb,
            0x42C => self.mcipd,
            0x600..=0x67F => self.stack[(o - 0x600) / 2] as u16,
            DSP_BASE..=0xEE3 => self.dsp[(o - DSP_BASE) / 2],
            _ => 0,
        }
    }

    /// A register write of the bits in `mask` (byte writes from either CPU merge into the word).
    pub fn write(&mut self, o: u32, v: u16, mask: u16) {
        let o = o as usize & 0xFFE;
        let v = v & mask;
        match o {
            0x000..=0x3FF => {
                let w = (o & 0x1F) / 2;
                if w >= 12 {
                    return;
                }
                let s = &mut self.slots[o >> 5];
                s.regs[w] = (s.regs[w] & !mask | v) & if w == 0 { !0x1000 } else { 0xFFFF };
                // KYONEX: KEY_ON/OFF for every slot by its KYONB (Fig 4.8). The KEYON TRIGGER
                // is a latch: KYONB 1 keys a slot on only when its trigger is off (a second
                // write is "Ignore", even after a one-shot ended by itself), KYONB 0 keys it
                // off only when its trigger is on (otherwise "No Meaning")
                if w == 0 && v & 0x1000 != 0 {
                    for s in self.slots.iter_mut() {
                        if s.kyonb() != s.keyed {
                            s.keyed = s.kyonb();
                            if s.keyed {
                                s.key_on();
                            } else {
                                s.key_off();
                            }
                        }
                    }
                }
            }
            0x400..=0x42F => {
                let i = (o - 0x400) / 2;
                let old = self.common[i];
                let new = old & !mask | v;
                self.common[i] = new;
                match o {
                    0x406 if mask & 0xFF != 0 => {
                        self.mcipd &= !(1 << irq::MIDI_OUT);
                        self.scipd &= !(1 << irq::MIDI_OUT);
                        self.midi_out_busy = true;
                    }
                    0x416 if v & 0x1000 != 0 => self.dma(),
                    0x418 | 0x41A | 0x41C if mask & 0xFF != 0 => {
                        self.timers[(o - 0x418) / 2] = new as u8;
                        self.prescale[(o - 0x418) / 2] = 0;
                    }
                    0x41E => self.scieb = new & 0x7FF,
                    0x420 => self.scipd |= v & 0x20,
                    0x422 => self.scipd &= !v,
                    0x424 | 0x426 | 0x428 => self.scilv[(o - 0x424) / 2] = new as u8,
                    0x42A => self.mcieb = new & 0x7FF,
                    0x42C => self.mcipd |= v & 0x20,
                    0x42E => self.mcipd &= !v,
                    _ => {}
                }
                self.update_irq();
            }
            0x600..=0x67F => {
                let i = (o - 0x600) / 2;
                self.stack[i] = (self.stack[i] as u16 & !mask | v) as i16;
            }
            DSP_BASE..=0xEE3 => {
                let i = (o - DSP_BASE) / 2;
                let bits = dsp_bits(o);
                self.dsp[i] = self.dsp[i] & !(mask & bits) | v & bits;
            }
            _ => {}
        }
    }

    /// What a title asks of the DSP, for the runtime trace (docs/SCSP.md "The DSP"): the effect
    /// outputs it sends (EFSDL above 0 on slots 0-15), RBL/RBP, the slots feeding the input
    /// mixer ('*' for one sent to the DSP only), and whether the program, coefficient and address
    /// words were written. Only whether:
    /// their contents are the title's DSP program, not read here.
    pub fn dsp_usage(&self) -> String {
        let efsdl: Vec<String> = (0..16).filter(|&i| self.slots[i].efsdl() != 0).map(|i| format!("{i}:{}", self.slots[i].efsdl())).collect();
        let mixs: Vec<String> =
            (0..32)
                .filter(|&i| self.slots[i].imxl() != 0)
                .map(|i| {
                    // '*': sent to the DSP only (DISDL 0), so silent while the DSP doesn't run
                    let wet = if self.slots[i].disdl() == 0 { "*" } else { "" };
                    format!("{i}>{}:{}{wet}", self.slots[i].isel(), self.slots[i].imxl())
                })
                .collect();
        let written = |lo: usize, hi: usize| self.dsp[(lo - DSP_BASE) / 2..(hi - DSP_BASE) / 2].iter().any(|&w| w != 0);
        let rb = self.common(0x402);
        format!(
            "EFSDL [{}] RBL {} RBP {:02X}h MIXS from [{}] MPRO {} COEF {} MADRS {}",
            efsdl.join(" "),
            rb >> 7 & 3,
            rb & 0x7F,
            mixs.join(" "),
            if written(0x800, 0xC00) { "written" } else { "empty" },
            if written(0x700, 0x780) { "written" } else { "empty" },
            if written(0x780, 0x800) { "written" } else { "empty" }
        )
    }

    /// The DSP's COEF, MADRS and MPRO words (100700h-100BFFh, 640 words, as stored), for route B's
    /// runtime dump (CLEAN-ROOM "The SCSP DSP's microword layout"): this range only, never sound
    /// RAM or the 68000's program.
    pub fn dsp_program_words(&self) -> &[u16] {
        &self.dsp[..(0xC00 - DSP_BASE) / 2]
    }

    /// Raises interrupt source `bit` towards both CPUs.
    fn raise(&mut self, bit: u32) {
        self.scipd |= 1 << bit;
        self.mcipd |= 1 << bit;
        self.update_irq();
    }

    /// The 68000's level: the highest SCILV code among the pending, enabled sources; sources 7-10
    /// share bit 7's code (Fig 4.65).
    fn update_irq(&mut self) {
        let p = self.scipd & self.scieb;
        let mut l = 0;
        for b in 0..11 {
            if p >> b & 1 != 0 {
                let c = b.min(7);
                let code = (self.scilv[0] >> c & 1) | (self.scilv[1] >> c & 1) << 1 | (self.scilv[2] >> c & 1) << 2;
                l = l.max(code);
            }
        }
        self.ipl = l;
    }

    /// The main CPU's interrupt line (the SCU's "sound request").
    pub fn main_irq(&self) -> bool {
        self.mcipd & self.mcieb != 0
    }

    /// The DMA (pp.101-102): DTLG words between sound memory at DMEA and the registers at DRGA,
    /// DGATE writing zeros. Done at once; the end interrupt follows (our timing).
    fn dma(&mut self) {
        let (c412, c414, c416) = (self.common(0x412), self.common(0x414), self.common(0x416));
        let mem = (c414 as u32 >> 12) << 16 | (c412 & 0xFFFE) as u32;
        let reg = (c414 & 0xFFE) as u32;
        let words = (c416 & 0xFFE) as u32 / 2;
        let (gate, to_mem) = (c416 & 0x4000 != 0, c416 & 0x2000 != 0);
        for i in 0..words {
            let (m, r) = (mem + 2 * i, (reg + 2 * i) & 0xFFE);
            // the DMA's own registers are never a target (p.101: "absolutely prohibited")
            if (0x412..=0x417).contains(&r) {
                continue;
            }
            if to_mem {
                let v = if gate { 0 } else { self.read(r) };
                self.set_ram16(m, v);
            } else {
                let v = if gate { 0 } else { self.ram16(m) };
                self.write(r, v, 0xFFFF);
            }
        }
        self.common[(0x416 - 0x400) / 2] &= !0x1000;
        self.raise(irq::DMA_END);
    }

    fn next_noise(&mut self) -> u8 {
        // our generator: a 32-bit xorshift
        let mut x = self.noise;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.noise = x;
        (x >> 24) as u8
    }

    /// One sample: the 32 slots in order through the stack and the mixer, then the timers and
    /// the per-sample interrupt. Returns the DAC's left and right.
    pub fn sample(&mut self) -> [i16; 2] {
        let mut mixs = [0i32; 16];
        let (mut l, mut r) = (0i32, 0i32);
        for c in 0..32 {
            let g = self.samples * 32 + c as u64;
            let due = g.wrapping_sub(5);
            if let Some(v) = self.pending[due as usize & 7].take() {
                self.stack[due as usize & 63] = v;
            }
            let s = &self.slots[c];
            let x = self.stack[(g as usize + s.mdxsl()) & 63] as i32;
            let y = self.stack[(g as usize + s.mdysl()) & 63] as i32;
            let noise = self.next_noise();
            let out = self.slots[c].sample(&self.ram, (x + y) >> 1, noise).clamp(-32768, 32767);
            let s = &self.slots[c];
            self.pending[g as usize & 7] = (!s.stwinh()).then_some(out as i16);
            if s.disdl() != 0 {
                let (a, b) = pan(out >> (7 - s.disdl()), s.dipan());
                l += a;
                r += b;
            }
            if s.imxl() != 0 {
                mixs[s.isel()] += (out << 4) >> (7 - s.imxl());
            }
        }
        // the DSP's outputs (EFREG 0-15) at the levels and pans in slots 0-15, and the external
        // input EXTS0/1 at slots 16 and 17's (Table 4.31, Fig 4.56). Choice: EXTS0 is the left
        // channel of the input, EXTS1 the right (the manual doesn't say)
        for i in 0..18 {
            let s = &self.slots[i];
            if s.efsdl() != 0 {
                let ef = if i < 16 { self.dsp[(EFREG_BASE - DSP_BASE) / 2 + i] as i16 as i32 } else { self.exts[i - 16] as i32 };
                let (a, b) = pan(ef >> (7 - s.efsdl()), s.efpan());
                l += a;
                r += b;
            }
        }
        for (k, m) in mixs.iter().enumerate() {
            let m = (m & 0xF_FFFF) as u32;
            let i = (MIXS_BASE - DSP_BASE) / 2 + 2 * k;
            self.dsp[i] = (m & 15) as u16;
            self.dsp[i + 1] = (m >> 4) as u16;
        }
        // MVOL: our curve, 3 dB a step from 15 (0 dB), 0 mutes
        let mvol = (self.common(0x400) & 15) as u32;
        let out = |v: i32| if mvol == 0 { 0 } else { tables::attenuate(v, 32 * (15 - mvol)).clamp(-32768, 32767) as i16 };
        let lr = [out(l), out(r)];

        self.samples += 1;
        // timers: a count every 2^xCTL samples (Table 4.36), counted from the TIMx write (p.94)
        for t in 0..3 {
            let ctl = self.common(0x418 + 2 * t) >> 8 & 7;
            self.prescale[t] += 1;
            if self.prescale[t] >= 1 << ctl {
                self.prescale[t] = 0;
                self.timers[t] = self.timers[t].wrapping_add(1);
                if self.timers[t] == 0xFF {
                    self.raise(irq::TIMER_A + t as u32);
                }
            }
        }
        if self.midi_out_busy {
            self.midi_out_busy = false;
            self.raise(irq::MIDI_OUT);
        }
        self.raise(irq::SAMPLE);
        lr
    }
}

/// The bits of a DSP register word that exist (Figs 4.5, 4.7): COEF[12:0] in bits 15-3; the
/// low words of TEMP and MEMS hold bits 7-0 and MIXS's bits 3-0; EXTS (100EE0h-100EE3h)
/// "cannot be accessed" (p.107). The rest are full words.
fn dsp_bits(o: usize) -> u16 {
    match o {
        0x700..=0x77F => 0xFFF8,
        0xC00..=0xE7F if o & 2 == 0 => 0x00FF,
        0xE80..=0xEBF if o & 2 == 0 => 0x000F,
        0xEE0..=0xEE3 => 0,
        _ => 0xFFFF,
    }
}

/// DIPAN/EFPAN (Tables 4.28, 4.30): 3 dB a step on one side, 0Fh/1Fh silence it; bit 4 picks
/// the side attenuated (0: the left, the sound moves right).
fn pan(v: i32, p: u32) -> (i32, i32) {
    let k = p & 15;
    let side = if k == 15 { 0 } else { tables::attenuate(v, 32 * k) };
    if p & 0x10 == 0 { (side, v) } else { (v, side) }
}

crate::fields!(Scsp {
    ram,
    slots,
    common,
    stack,
    pending,
    dsp,
    samples,
    timers,
    prescale,
    scipd,
    scieb,
    scilv,
    mcipd,
    mcieb,
    ipl,
    exts,
    noise,
    midi_out_busy
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupt_levels_and_reset() {
        let mut s = Scsp::default();
        // timer A at level 6 (110b), the example on p.100
        s.write(0x424, 0x00, 0xFFFF);
        s.write(0x426, 0x40, 0xFFFF);
        s.write(0x428, 0x40, 0xFFFF);
        s.write(0x41E, 0x40, 0xFFFF);
        s.write(0x418, 0x00FE, 0xFFFF); // every sample, from FEh
        assert_eq!(s.ipl, 0);
        s.sample();
        assert_eq!(s.ipl, 6);
        assert_eq!(s.read(0x420) & 0x40, 0x40);
        s.write(0x422, 0x40, 0xFFFF);
        assert_eq!(s.ipl, 0);
        // the main side sees it too, enabled separately
        assert!(!s.main_irq());
        s.write(0x42A, 0x40, 0xFFFF);
        assert!(s.main_irq());
        s.write(0x42E, 0x40, 0xFFFF);
        assert!(!s.main_irq());
    }

    #[test]
    fn timer_period() {
        let mut s = Scsp::default();
        s.write(0x41A, 0x0200 | 0xF0, 0xFFFF); // TBCTL 2 (every 4 samples), TIMB F0h
        let mut n = 0;
        while s.read(0x420) & 0x80 == 0 {
            s.sample();
            n += 1;
        }
        // (255 - F0h) counts of 4 samples
        assert_eq!(n, 15 * 4);
    }

    /// "Counting begins immediately after the settings are set" (p.94): FEh is one whole count
    /// from the write, wherever the write falls (Table 4.37's shortest time).
    #[test]
    fn a_timer_counts_from_its_write() {
        for before in 0..9 {
            let mut s = Scsp::default();
            for _ in 0..before {
                s.sample();
            }
            s.write(0x41C, 0x0700 | 0xFE, 0xFFFF); // TCCTL 7 (128 samples a count), TIMC FEh
            let mut n = 0;
            while s.read(0x420) & 0x100 == 0 {
                s.sample();
                n += 1;
            }
            assert_eq!(n, 128, "written after {before} samples");
        }
    }

    #[test]
    fn dma_both_ways_and_gate() {
        let mut s = Scsp::default();
        s.set_ram16(0x1000, 0x1234);
        s.set_ram16(0x1002, 0x5678);
        // memory -> the stack at 600h, 2 words
        s.write(0x412, 0x1000, 0xFFFF);
        s.write(0x414, 0x0600, 0xFFFF);
        s.write(0x416, 0x1000 | 4, 0xFFFF);
        assert_eq!(s.read(0x600), 0x1234);
        assert_eq!(s.read(0x602), 0x5678);
        assert_eq!(s.read(0x416) & 0x1000, 0);
        assert_eq!(s.read(0x420) & 0x10, 0x10);
        // registers -> memory with the gate: zeros
        s.write(0x416, 0x7000 | 4, 0xFFFF);
        assert_eq!(s.ram16(0x1000), 0);
        assert_eq!(s.ram16(0x1002), 0);
    }

    #[test]
    fn key_on_is_executed_for_all_slots() {
        let mut s = Scsp::default();
        s.write(0x020, 0x0800, 0xFFFF); // slot 1 KYONB
        s.write(0x000, 0x1000, 0xFFFF); // KYONEX through slot 0
        assert!(!s.slots[0].active());
        assert!(s.slots[1].active());
        assert_eq!(s.read(0x020), 0x0800);
        assert_eq!(s.read(0x000), 0);
        s.write(0x020, 0x0000, 0xFFFF);
        s.write(0x000, 0x1000, 0xFFFF);
        assert_eq!(s.slots[1].eg, slot::Eg::Release);
    }

    /// Fig 4.8's KEYON TRIGGER is a latch: a KYONEX with KYONB still 1 is "Ignore", also for a
    /// loop-off one-shot that ended by itself; KYONB 0 then 1 keys it on again.
    #[test]
    fn key_on_is_a_latch() {
        let mut s = Scsp::default();
        s.write(0x006, 4, 0xFFFF); // LEA 4, loop off: the slot ends after 4 samples
        s.write(0x000, 0x1800, 0xFFFF); // KYONB + KYONEX
        assert!(s.slots[0].active());
        for _ in 0..8 {
            s.sample();
        }
        assert!(!s.slots[0].active(), "the one-shot ended");
        // another voice's KEY_ON (slot 1) executes for every slot: slot 0's trigger is still on
        s.write(0x020, 0x0800, 0xFFFF);
        s.write(0x020, 0x1800, 0xFFFF);
        assert!(!s.slots[0].active(), "a second ON is ignored");
        assert!(s.slots[1].active());
        // OFF, then ON again
        s.write(0x000, 0x1000, 0xFFFF);
        s.write(0x000, 0x1800, 0xFFFF);
        assert!(s.slots[0].active(), "keyed on again after an OFF");
    }

    /// The DSP's words keep only the bits Figs 4.5 and 4.7 give them; EXTS's are not accessible.
    #[test]
    fn dsp_words_keep_their_bits() {
        let mut s = Scsp::default();
        for (o, want) in [(0x700, 0xFFF8), (0x780, 0xFFFF), (0x800, 0xFFFF), (0xC00, 0x00FF), (0xC02, 0xFFFF), (0xE00, 0x00FF), (0xE80, 0x000F), (0xE82, 0xFFFF), (0xEC0, 0xFFFF), (0xEE0, 0), (0xEE2, 0)] {
            s.write(o, 0xFFFF, 0xFFFF);
            assert_eq!(s.read(o), want, "{o:03X}h");
        }
    }

    /// Route B's dump is exactly COEF, MADRS and MPRO: 100700h-100BFFh, and nothing past it.
    #[test]
    fn the_dsp_dump_is_coef_madrs_and_mpro_only() {
        let mut s = Scsp::default();
        for (o, v) in [(0x700, 0x1238), (0x780, 0x4567), (0xBFE, 0x89AB), (0xC00, 0x00CD)] {
            s.write(o, v, 0xFFFF);
        }
        let w = s.dsp_program_words();
        assert_eq!(w.len(), 640);
        assert_eq!((w[0], w[0x40], w[639]), (0x1238, 0x4567, 0x89AB));
    }

    /// The external input (EXTS0/1, the CD's audio) reaches the output through slots 16 and
    /// 17's EFSDL and EFPAN (Table 4.31, Fig 4.56); with EFSDL 0 it is not sent.
    #[test]
    fn exts_mixes_through_slots_16_and_17() {
        let mut s = Scsp::default();
        s.write(0x400, 15, 0xFFFF); // MVOL 15
        s.exts = [0x1000, -0x0800];
        assert_eq!(s.sample(), [0, 0], "EFSDL 0: not sent");
        s.write(16 * 0x20 + 0x16, 7 << 5 | 0x1F, 0xFFFF); // EXTS0: full level, left only
        s.write(17 * 0x20 + 0x16, 7 << 5 | 0x0F, 0xFFFF); // EXTS1: full level, right only
        assert_eq!(s.sample(), [0x1000, -0x0800]);
        s.write(16 * 0x20 + 0x16, 6 << 5 | 0x1F, 0xFFFF); // EXTS0 6 dB down
        assert_eq!(s.sample(), [0x0800, -0x0800]);
    }

    /// The input mixer's sums land in the MIXS words at 100E80h, after MEMS (Figure 4.7):
    /// MEMS at 100E00h is the DSP's, untouched by the mixer.
    #[test]
    fn mixs_is_at_e80h() {
        let mut s = Scsp::default();
        for i in 0..4 {
            s.ram[2 * i] = 0x10; // four samples of 1000h
        }
        s.write(0x006, 4, 0xFFFF); // LEA 4
        s.write(0x00C, 0x100, 0xFFFF); // SDIR: the output is the data, 1000h
        s.write(0x014, 0x3 << 3 | 7, 0xFFFF); // ISEL 3, IMXL 7
        s.write(0x000, 0x1820, 0xFFFF); // KYONB + KYONEX, normal loop
        s.write(0xE02, 0x1234, 0xFFFF); // MEMS 0's high word
        for _ in 0..8 {
            s.sample();
        }
        assert_eq!(s.read(0xE02), 0x1234, "MEMS 0 untouched");
        // MIXS 3: bits 3-0 at E80h + 4*3, bits 19-4 at +2; 1000h << 4 at IMXL 7 = 10000h
        assert_eq!((s.read(0xE8C), s.read(0xE8E)), (0, 0x1000));
    }

    /// The manual's FM example (Fig 4.33): slot 2 reads slot 1's latest output with MDXSL 1Fh
    /// and its past one with 3Fh; slot 0 feeds back on itself with 20h (latest) and 00h (past).
    #[test]
    fn sound_stack_generations() {
        let mut s = Scsp::default();
        // slots 0 and 1 play a constant: SSCTL 0 from RAM 0, SDIR so the output is the data
        s.ram[0..4].copy_from_slice(&[0x10, 0x00, 0x10, 0x00]);
        for c in 0..2 {
            s.write(c * 0x20 + 0x06, 4, 0xFFFF); // LEA 4
            s.write(c * 0x20 + 0x0C, 0x100, 0xFFFF); // SDIR
            s.write(c * 0x20, 0x0800 | 0x20, 0xFFFF); // KYONB, normal loop
        }
        s.write(0, 0x1820, 0xFFFF);
        s.sample();
        // after one sample: slots 0..26 are in the stack (5 still on the way)
        let g = 32usize; // the next sample's slot 0
        assert_eq!(s.stack[(g + 0x20) & 63], 0x1000); // slot 0 latest
        assert_eq!(s.stack[(g + 2 + 0x1F) & 63], 0x1000); // slot 2 <- slot 1 latest
        assert_eq!(s.stack[(g + 2 + 0x3F) & 63], 0); // slot 1 past (two samples ago)
        assert_eq!(s.stack[g & 63], 0); // slot 0 past (MDXSL 00h)
    }

    #[test]
    fn pans() {
        assert_eq!(pan(1000, 0x00), (1000, 1000));
        assert_eq!(pan(1000, 0x02), (500, 1000));
        assert_eq!(pan(1000, 0x12), (1000, 500));
        assert_eq!(pan(1000, 0x1F), (1000, 0));
    }
}
