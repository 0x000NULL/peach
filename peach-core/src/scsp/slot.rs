//! One SCSP slot: its 12 register words (ST-077 Fig 4.2) and the state the hardware keeps between
//! samples: the phase, the loop direction, the EG and the LFO.
//!
//! The sample step follows the slot block diagram (Figs 4.18, 4.19, 4.28): PG (+PLFO), the
//! modulation input from the sound stack, the address pointer and its loop, the wave read with
//! linear ("primary") interpolation, the EG, and the level calculation (EG + TL + ALFO). Where
//! ST-077 gives no number, the arithmetic is ours and named in docs/SCSP.md.

use super::tables;

/// Q-bits of the phase: a position in samples with 18 fraction bits.
const FRAC: u32 = 18;

/// The EG's four segments (ST-077 pp.40-45), plus off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Eg {
    Attack,
    Decay1,
    Decay2,
    Release,
    #[default]
    Off,
}

#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub regs: [u16; 12],
    /// Position from SA in samples, Q18.
    pub pos: i64,
    /// Reading backwards (the reverse and alternative loops).
    pub back: bool,
    /// Past the loop start once (where the reverse loop turns).
    pub looped: bool,
    pub eg: Eg,
    /// The EG's attenuation, 10.16 bits (0 = loudest, 3FFh = silent).
    pub level: u32,
    /// EGHOLD: the attack's hold time still to run, in the same units as `level`.
    pub hold: u32,
    pub lfo_phase: u8,
    pub lfo_count: u32,
    /// The last noise value (SSCTL 1 and the noise LFO).
    pub noise: u8,
    /// The KEYON TRIGGER latch of Fig 4.8: set by a KEY_ON executed, cleared by a KEY_OFF.
    pub keyed: bool,
}

const MAX: u32 = 0x3FF << 16;

impl Slot {
    // ---- fields, Fig 4.2 ----
    pub fn kyonb(&self) -> bool {
        self.regs[0] & 0x0800 != 0
    }
    fn sbctl(&self) -> u16 {
        self.regs[0] >> 9 & 3
    }
    fn ssctl(&self) -> u16 {
        self.regs[0] >> 7 & 3
    }
    fn lpctl(&self) -> u16 {
        self.regs[0] >> 5 & 3
    }
    fn pcm8(&self) -> bool {
        self.regs[0] & 0x10 != 0
    }
    pub fn sa(&self) -> u32 {
        (self.regs[0] as u32 & 0xF) << 16 | self.regs[1] as u32
    }
    fn lsa(&self) -> i64 {
        self.regs[2] as i64
    }
    fn lea(&self) -> i64 {
        self.regs[3] as i64
    }
    fn d2r(&self) -> u32 {
        (self.regs[4] >> 11) as u32
    }
    fn d1r(&self) -> u32 {
        (self.regs[4] >> 6 & 31) as u32
    }
    fn eghold(&self) -> bool {
        self.regs[4] & 0x20 != 0
    }
    fn ar(&self) -> u32 {
        (self.regs[4] & 31) as u32
    }
    fn lpslnk(&self) -> bool {
        self.regs[5] & 0x4000 != 0
    }
    fn krs(&self) -> i32 {
        (self.regs[5] >> 10 & 15) as i32
    }
    fn dl(&self) -> u32 {
        (self.regs[5] >> 5 & 31) as u32
    }
    fn rr(&self) -> u32 {
        (self.regs[5] & 31) as u32
    }
    pub fn stwinh(&self) -> bool {
        self.regs[6] & 0x200 != 0
    }
    fn sdir(&self) -> bool {
        self.regs[6] & 0x100 != 0
    }
    fn tl(&self) -> u32 {
        (self.regs[6] & 0xFF) as u32
    }
    fn mdl(&self) -> u32 {
        (self.regs[7] >> 12) as u32
    }
    pub fn mdxsl(&self) -> usize {
        (self.regs[7] >> 6 & 63) as usize
    }
    pub fn mdysl(&self) -> usize {
        (self.regs[7] & 63) as usize
    }
    /// OCT, -8..7.
    fn oct(&self) -> i32 {
        ((self.regs[8] >> 11 & 15) as i32 ^ 8) - 8
    }
    fn fns(&self) -> u32 {
        (self.regs[8] & 0x3FF) as u32
    }
    fn lfore(&self) -> bool {
        self.regs[9] & 0x8000 != 0
    }
    fn lfof(&self) -> u16 {
        self.regs[9] >> 10 & 31
    }
    fn plfows(&self) -> u16 {
        self.regs[9] >> 8 & 3
    }
    fn plfos(&self) -> usize {
        (self.regs[9] >> 5 & 7) as usize
    }
    fn alfows(&self) -> u16 {
        self.regs[9] >> 3 & 3
    }
    fn alfos(&self) -> u32 {
        (self.regs[9] & 7) as u32
    }
    pub fn isel(&self) -> usize {
        (self.regs[10] >> 3 & 15) as usize
    }
    pub fn imxl(&self) -> u32 {
        (self.regs[10] & 7) as u32
    }
    pub fn disdl(&self) -> u32 {
        (self.regs[11] >> 13) as u32
    }
    pub fn dipan(&self) -> u32 {
        (self.regs[11] >> 8 & 31) as u32
    }
    pub fn efsdl(&self) -> u32 {
        (self.regs[11] >> 5 & 7) as u32
    }
    pub fn efpan(&self) -> u32 {
        (self.regs[11] & 31) as u32
    }

    pub fn active(&self) -> bool {
        self.eg != Eg::Off
    }

    /// KEY_ON (Fig 4.8): from the start address, the EG's attack from silence.
    pub fn key_on(&mut self) {
        self.pos = 0;
        self.back = false;
        self.looped = false;
        self.eg = Eg::Attack;
        self.level = MAX;
        self.hold = MAX;
    }

    /// KEY_OFF: the release from the level reached (Figs 4.12, 4.13).
    pub fn key_off(&mut self) {
        if self.active() {
            self.eg = Eg::Release;
        }
    }

    /// The samples elapsed since SA, for CA (p.89).
    pub fn position(&self) -> u32 {
        (self.pos >> FRAC).max(0) as u32
    }

    /// Our EG rate law (docs/SCSP.md): the effective rate `2R + key scaling` (0..63) adds
    /// `(4 + e%4) << (e/4 + 2)` to the 10.16-bit level each sample; rate 0 holds.
    fn rate(&self, r: u32) -> u32 {
        if r == 0 {
            return 0;
        }
        let ks = if self.krs() == 15 { 0 } else { (self.krs() + self.oct()).clamp(0, 15) as u32 };
        let e = (2 * r + ks).min(63);
        (4 + (e & 3)) << (e / 4 + 2)
    }

    /// One LFO step: the ALFO (0..255) and PLFO (-128..127) outputs (Tables 4.22, 4.23).
    fn lfo(&mut self, noise: u8) -> (u32, i8) {
        if self.lfore() {
            self.lfo_phase = 0;
            self.lfo_count = 0;
        } else {
            self.lfo_count += 1;
            if self.lfo_count >= tables::lfo_period(self.lfof()) {
                self.lfo_count = 0;
                self.lfo_phase = self.lfo_phase.wrapping_add(1);
            }
        }
        let p = self.lfo_phase;
        let tri = |p: u8| if p < 128 { p.wrapping_mul(2) } else { 255 - (p - 128) * 2 };
        let alfo = match self.alfows() {
            0 => p,
            1 => {
                if p < 128 {
                    0
                } else {
                    255
                }
            }
            2 => tri(p),
            _ => noise,
        };
        // the pitch waves are signed around 0 (Table 4.23): saw from 0 up, square +/-,
        // triangle 0 -> +7F -> -80 -> 0
        let plfo = match self.plfows() {
            0 => p as i8,
            1 => {
                if p < 128 {
                    0x7F
                } else {
                    -0x80
                }
            }
            2 => {
                let t = p.wrapping_add(64);
                (tri(t) as i32 - 128) as i8
            }
            _ => noise as i8,
        };
        (alfo as u32, plfo)
    }

    /// The phase increment per sample, Q18: (1024 + FNS) / 1024 shifted by OCT (p.73).
    fn increment(&self, plfo: i8) -> i64 {
        let base = ((1024 + self.fns()) as i64) << (FRAC - 10);
        let base = if self.oct() >= 0 { base << self.oct() } else { base >> -self.oct() };
        if self.plfos() == 0 { base } else { (base * tables::plfo()[self.plfos()][plfo as u8 as usize] as i64) >> 16 }
    }

    fn read(&self, ram: &[u8], n: i64) -> i32 {
        let sa = self.sa() as i64;
        let v = if self.pcm8() {
            let a = (sa + n) as usize & (ram.len() - 1);
            ((ram[a] as i8 as i32) << 8) as u16
        } else {
            let a = (sa + 2 * n) as usize & (ram.len() - 2);
            u16::from_be_bytes([ram[a], ram[a + 1]])
        };
        // SBCTL (Table 4.11): bit 0 inverts all but the sign, bit 1 the sign
        let v = v ^ if self.sbctl() & 1 != 0 { 0x7FFF } else { 0 } ^ if self.sbctl() & 2 != 0 { 0x8000 } else { 0 };
        v as i16 as i32
    }

    /// One sample: `modulation` is (X + Y) / 2 from the sound stack. Returns the slot output
    /// (written to the stack and the mixers).
    pub fn sample(&mut self, ram: &[u8], modulation: i32, noise: u8) -> i32 {
        self.noise = noise;
        let (alfo, plfo) = self.lfo(noise);
        if !self.active() {
            return 0;
        }
        // the wave, read at the phase plus the modulation's address shift (Table 4.17: full scale
        // shifts 2^MDL addresses, MDL 5..F; 0..4 none). Shifts wrap past +/-1024 (p.68, docs).
        let mdl = self.mdl();
        let shift = if mdl >= 5 {
            let s = (modulation as i64) << (FRAC as i64 + mdl as i64 - 15);
            let span = 2048i64 << FRAC;
            (s + (span >> 1)).rem_euclid(span) - (span >> 1)
        } else {
            0
        };
        let p = self.pos + if self.back { -shift } else { shift };
        let (n, f) = (p >> FRAC, p & ((1 << FRAC) - 1));
        let wave = match self.ssctl() {
            0 => {
                // linear interpolation between the samples either side of the position
                let a = self.read(ram, n);
                let b = self.read(ram, n + 1);
                a + (((b - a) as i64 * f) >> FRAC) as i32
            }
            1 => ((noise as i8 as i32) << 8) | noise as i32,
            _ => 0,
        };
        self.envelope();
        if !self.active() {
            return 0;
        }
        let alfo_att = if self.alfos() == 0 { 0 } else { (alfo << self.alfos()) >> 7 };
        let att = (self.tl() << 2) + (self.level >> 16) + alfo_att;
        // the pointer moves on after the read (a loop-off end silences the next sample)
        self.advance(self.increment(plfo));
        if self.sdir() { wave } else { tables::attenuate(wave, att) }
    }

    /// The address pointer and its loop (Table 4.14, Figs 4.10, 4.11).
    fn advance(&mut self, inc: i64) {
        let (lsa, lea) = (self.lsa() << FRAC, self.lea() << FRAC);
        let span = (lea - lsa).max(1 << FRAC);
        if self.back {
            self.pos -= inc;
            if self.pos <= lsa {
                if self.lpctl() == 3 {
                    self.pos = lsa + (lsa - self.pos);
                    self.back = false;
                } else {
                    self.pos += span;
                }
            }
            return;
        }
        self.pos += inc;
        if !self.looped && self.pos >= lsa {
            self.looped = true;
            if self.lpctl() == 2 {
                self.pos = lea - (self.pos - lsa);
                self.back = true;
                return;
            }
        }
        if self.pos >= lea {
            match self.lpctl() {
                0 => {
                    // loop off: the read stops at the loop end (p.38)
                    self.eg = Eg::Off;
                    self.level = MAX;
                }
                3 => {
                    self.pos = lea - (self.pos - lea);
                    self.back = true;
                }
                _ => self.pos -= span,
            }
        }
    }

    /// The EG (pp.40-45). Attack runs down to 0 (faster the higher the attenuation: our
    /// curve), decays and release run up linearly at the rate law.
    fn envelope(&mut self) {
        match self.eg {
            Eg::Attack => {
                let r = self.ar();
                let step = if r >= 31 { MAX } else { self.rate(r) };
                let step = step.saturating_mul((self.level >> 16) / 64 + 1);
                if self.eghold() {
                    self.level = 0;
                    self.hold = self.hold.saturating_sub(step);
                } else {
                    self.level = self.level.saturating_sub(step);
                }
                let done = if self.eghold() { self.hold == 0 } else { self.level == 0 };
                // LPSLNK: the decay starts at the loop start, wherever the attack is (Figs
                // 4.15-4.17)
                if self.lpslnk() {
                    if self.looped {
                        self.eg = Eg::Decay1;
                    }
                } else if done {
                    self.eg = Eg::Decay1;
                }
            }
            Eg::Decay1 => {
                self.level = (self.level + self.rate(self.d1r())).min(MAX);
                // "when the upper 5 bits match DL" (p.43)
                if self.level >> 21 == self.dl() {
                    self.eg = Eg::Decay2;
                }
            }
            Eg::Decay2 => self.level = (self.level + self.rate(self.d2r())).min(MAX),
            Eg::Release => {
                self.level = (self.level + self.rate(self.rr())).min(MAX);
                if self.level == MAX {
                    self.eg = Eg::Off;
                }
            }
            Eg::Off => {}
        }
    }
}

impl crate::state::Field for Eg {
    fn put(&self, w: &mut crate::state::Writer) {
        crate::state::Field::put(&(*self as u8), w);
    }
    fn get(&mut self, r: &mut crate::state::Reader) -> Result<(), crate::state::StateError> {
        let mut v = 0u8;
        crate::state::Field::get(&mut v, r)?;
        *self = match v {
            0 => Eg::Attack,
            1 => Eg::Decay1,
            2 => Eg::Decay2,
            3 => Eg::Release,
            4 => Eg::Off,
            _ => return Err(crate::state::StateError::Short),
        };
        Ok(())
    }
}

crate::fields!(Slot { regs, pos, back, looped, eg, level, hold, lfo_phase, lfo_count, noise, keyed });

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(words: &[(usize, u16)]) -> Slot {
        let mut s = Slot::default();
        for &(i, v) in words {
            s.regs[i] = v;
        }
        s
    }

    /// 16-bit PCM 0, 1000, 2000, ... at address 0.
    fn ramp() -> Vec<u8> {
        let mut ram = vec![0u8; 0x8_0000];
        for i in 0..1000 {
            ram[2 * i..2 * i + 2].copy_from_slice(&((i * 10) as i16).to_be_bytes());
        }
        ram
    }

    #[test]
    fn plays_at_the_source_rate_with_full_level() {
        // AR 31, D1R/D2R 0 (holds at full), DL 0, normal loop 0..100, TL 0
        let mut s = slot(&[(0, 0x0020), (2, 0), (3, 100), (4, 0x001F), (5, 0x0000)]);
        s.key_on();
        let ram = ramp();
        let out: Vec<i32> = (0..5).map(|_| s.sample(&ram, 0, 0)).collect();
        assert_eq!(out, vec![0, 10, 20, 30, 40]);
    }

    #[test]
    fn interpolates_and_halves_with_tl_bit_4() {
        // FNS 512 at OCT -1 is 3/4 speed; TL 10h halves
        let mut s = slot(&[(0, 0x0020), (3, 100), (4, 0x001F), (6, 0x10), (8, 0x7A00)]);
        s.key_on();
        let ram = ramp();
        let out: Vec<i32> = (0..4).map(|_| s.sample(&ram, 0, 0)).collect();
        assert_eq!(out, vec![0, 3, 7, 11]); // positions 0, .75, 1.5, 2.25 of 10/sample, halved
    }

    #[test]
    fn loops() {
        let ram = ramp();
        let run = |lpctl: u16, n: usize| {
            let mut s = slot(&[(0, lpctl << 5), (2, 2), (3, 5), (4, 0x001F)]);
            s.key_on();
            (0..n).map(|_| s.sample(&ram, 0, 0) / 10).collect::<Vec<_>>()
        };
        assert_eq!(run(0, 7), vec![0, 1, 2, 3, 4, 0, 0]); // stops at LEA
        assert_eq!(run(1, 9), vec![0, 1, 2, 3, 4, 2, 3, 4, 2]);
        assert_eq!(run(2, 9), vec![0, 1, 5, 4, 3, 5, 4, 3, 5]);
        assert_eq!(run(3, 10), vec![0, 1, 2, 3, 4, 5, 4, 3, 2, 3]);
    }

    #[test]
    fn release_ends_the_slot() {
        let ram = ramp();
        let mut s = slot(&[(0, 0x0020), (3, 100), (4, 0x001F), (5, 31)]);
        s.key_on();
        s.sample(&ram, 0, 0);
        s.key_off();
        let mut n = 0;
        while s.active() {
            s.sample(&ram, 0, 0);
            n += 1;
            assert!(n < 1000);
        }
        assert!(n > 10, "release took {n} samples");
    }

    #[test]
    fn decay_stops_at_dl() {
        let ram = ramp();
        // D1R 31, D2R 0, DL 4 (level 080h..09Fh)
        let mut s = slot(&[(0, 0x0020), (3, 100), (4, 0x07DF), (5, 4 << 5)]);
        s.key_on();
        for _ in 0..2000 {
            s.sample(&ram, 0, 0);
        }
        assert_eq!(s.eg, Eg::Decay2);
        assert_eq!(s.level >> 21, 4);
    }
}
