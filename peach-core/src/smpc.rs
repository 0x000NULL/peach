//! The SMPC, HLE'd at its register interface (SMPC User's Manual; notes `saturn-system.md` §3).
//! Registers sit on the odd bytes of 00100000h-0010007Fh. A command written to COMREG completes
//! after the manual's execution time; the machine applies its effect then (slave on/off, the
//! clock change, ...) and the SMPC clears SF.
//!
//! No SMPC ROM is ever used: this is the command set as documented.

/// Command codes (SMPC p22).
pub mod cmd {
    pub const MSHON: u8 = 0x00;
    pub const SSHON: u8 = 0x02;
    pub const SSHOFF: u8 = 0x03;
    pub const SNDON: u8 = 0x06;
    pub const SNDOFF: u8 = 0x07;
    pub const CDON: u8 = 0x08;
    pub const CDOFF: u8 = 0x09;
    pub const SYSRES: u8 = 0x0D;
    pub const CKCHG352: u8 = 0x0E;
    pub const CKCHG320: u8 = 0x0F;
    pub const INTBACK: u8 = 0x10;
    pub const SETTIME: u8 = 0x16;
    pub const SETSMEM: u8 = 0x17;
    pub const NMIREQ: u8 = 0x18;
    pub const RESENAB: u8 = 0x19;
    pub const RESDISA: u8 = 0x1A;
    /// Not a command: INTBACK's next peripheral block after a continue (p50), timed like one.
    pub const CONTINUE: u8 = 0xF0;
}

/// A command's execution time in microseconds (SMPC p22 and the per-command pages; INTBACK's
/// status phase ends about 300 us after issue, p27).
pub fn duration_us(c: u8) -> u64 {
    match c {
        cmd::CDON | cmd::CDOFF | cmd::SETSMEM => 40_000,
        cmd::SYSRES | cmd::CKCHG352 | cmd::CKCHG320 => 100_000,
        cmd::INTBACK | cmd::CONTINUE => 300,
        cmd::SETTIME => 70_000,
        _ => 30_000,
    }
}

/// The standard pad's buttons, as the SMPC reports them (SMPC p92): bit set = pressed here, and
/// inverted (0 = pressed) on the way out.
pub mod pad {
    pub const B: u16 = 1 << 0;
    pub const C: u16 = 1 << 1;
    pub const A: u16 = 1 << 2;
    pub const START: u16 = 1 << 3;
    pub const UP: u16 = 1 << 4;
    pub const DOWN: u16 = 1 << 5;
    pub const LEFT: u16 = 1 << 6;
    pub const RIGHT: u16 = 1 << 7;
    pub const L: u16 = 1 << 11;
    pub const Z: u16 = 1 << 12;
    pub const Y: u16 = 1 << 13;
    pub const X: u16 = 1 << 14;
    pub const R: u16 = 1 << 15;
}

pub struct Smpc {
    pub ireg: [u8; 7],
    pub oreg: [u8; 32],
    pub sr: u8,
    pub sf: bool,
    pub comreg: u8,
    pub pdr: [u8; 2],
    pub ddr: [u8; 2],
    pub iosel: u8,
    pub exle: u8,
    pub smem: [u8; 4],
    /// Reset button NMI disabled (the power-on default, p44).
    pub resd: bool,
    /// SETTIME has been done since the SMPC's cold reset.
    pub ste: bool,
    /// SMPC area code (1 Japan, 4 North America, C Europe, ...).
    pub area: u8,
    /// 352 mode (DOTSEL).
    pub dotsel: bool,
    /// The running command and when it was written.
    pub pending: Option<(u8, u64)>,
    /// Buttons held on the two ports' standard pads (bits per [`pad`]); None = unplugged.
    pub pads: [Option<u16>; 2],
    /// A plugged port's analog axes (X, Y, Z, 0-255): Some makes it a SATURN analog device
    /// (Table 3.11, ID 15h; X/Y 0 at the upper left, Z 0 at the bottom), None a standard pad.
    pub analog: [Option<[u8; 3]>; 2],
    /// The RTC: seconds since 1993-12-31 23:59:59 (the cold-reset time, p49) at emulated time 0.
    pub rtc_base: u64,
    /// INTBACK is waiting for continue or break (peripheral data follows), and IREG0's CONT
    /// bit as it was when the wait began (a toggle continues, p47).
    awaiting: Option<u8>,
}

impl Default for Smpc {
    fn default() -> Self {
        Smpc {
            ireg: [0; 7],
            oreg: [0; 32],
            sr: 0,
            sf: false,
            comreg: 0,
            pdr: [0x7F; 2],
            ddr: [0; 2],
            iosel: 0,
            exle: 0,
            smem: [0; 4],
            resd: true,
            ste: false,
            area: 4,
            dotsel: false,
            pending: None,
            pads: [Some(0), None],
            analog: [None; 2],
            rtc_base: 0,
            awaiting: None,
        }
    }
}

fn bcd(v: u32) -> u8 {
    (((v / 10 % 10) << 4) | (v % 10)) as u8
}

impl Smpc {
    pub fn read(&mut self, r: u32, _now: u64) -> u8 {
        match r {
            0x21..=0x5F if r & 1 == 1 => self.oreg[((r - 0x21) / 2) as usize],
            0x61 => self.sr,
            0x63 => self.sf as u8,
            0x75 => self.pdr[0],
            0x77 => self.pdr[1],
            _ => 0,
        }
    }

    /// V-blank-in: an INTBACK still waiting for continue or break ends there (Table 3.2, the
    /// "time over" termination, p50): SF clears and the peripheral data is dropped.
    pub fn vblank_in(&mut self) {
        if self.awaiting.take().is_some() {
            self.sr &= !0x20;
            self.sf = false;
        }
    }

    /// A register write. Returns true when it started a command (a sync point for the
    /// scheduler).
    pub fn write(&mut self, r: u32, v: u8, now: u64) -> bool {
        match r {
            0x01..=0x0D if r & 1 == 1 => {
                let i = ((r - 1) / 2) as usize;
                self.ireg[i] = v;
                // INTBACK's continue (CONT toggled) or break (BR = 1) while peripheral data
                // waits (p47, p50)
                if i == 0
                    && let Some(cont) = self.awaiting
                {
                    if v & 0x40 != 0 {
                        self.awaiting = None;
                        self.sr &= !0x20;
                        self.sf = false;
                    } else if v & 0x80 != cont {
                        self.awaiting = None;
                        self.pending = Some((cmd::CONTINUE, now));
                        return true;
                    }
                }
            }
            0x1F => {
                self.comreg = v;
                // OREG31 is set when the SMPC begins command processing (p.12)
                self.oreg[31] = v;
                self.pending = Some((v, now));
                return true;
            }
            0x63 => {
                if v & 1 != 0 {
                    self.sf = true; // only the SMPC clears it (p16)
                }
            }
            0x75 => self.pdr[0] = v & 0x7F,
            0x77 => self.pdr[1] = v & 0x7F,
            0x79 => self.ddr[0] = v & 0x7F,
            0x7B => self.ddr[1] = v & 0x7F,
            0x7D => self.iosel = v & 3,
            0x7F => self.exle = v & 3,
            _ => {}
        }
        false
    }

    /// Completes the pending command (the machine calls this at its end time and applies the
    /// command's effect on the rest of the system). `seconds` is emulated time since power-on.
    pub fn complete(&mut self, seconds: u64) -> Option<u8> {
        let (c, _) = self.pending.take()?;
        if c == cmd::CONTINUE {
            self.write_peripherals();
            self.sf = false;
            return Some(c);
        }
        match c {
            cmd::INTBACK => self.intback(seconds),
            cmd::SETSMEM => self.smem.copy_from_slice(&self.ireg[..4]),
            cmd::SETTIME => {
                self.ste = true;
                if let Some(t) = settime_seconds(&self.ireg) {
                    self.rtc_base = t.saturating_sub(seconds);
                }
            }
            cmd::RESENAB => self.resd = false,
            cmd::RESDISA => self.resd = true,
            cmd::CKCHG352 => self.dotsel = true,
            cmd::CKCHG320 => self.dotsel = false,
            _ => {}
        }
        if c != cmd::INTBACK || self.sr & 0x20 == 0 {
            self.sf = false;
        }
        Some(c)
    }

    /// INTBACK: the status block (IREG0 = 1) and/or one block of peripheral data (IREG1 PEN).
    fn intback(&mut self, seconds: u64) {
        let status = self.ireg[0] & 1 != 0;
        let periph = self.ireg[1] & 0x08 != 0;
        if status {
            self.write_status(seconds);
            self.sr = 0x40 | if periph { 0x20 } else { 0 };
            if periph {
                self.awaiting = Some(self.ireg[0] & 0x80);
            }
        } else if periph {
            self.write_peripherals();
        }
    }

    /// The status result (SMPC p49-51).
    fn write_status(&mut self, seconds: u64) {
        let o = &mut self.oreg;
        o[0] = (self.ste as u8) << 7 | (self.resd as u8) << 6;
        let (y, mo, d, wd, h, mi, s) = civil(self.rtc_base + seconds);
        o[1] = bcd(y / 100);
        o[2] = bcd(y % 100);
        o[3] = (wd as u8) << 4 | mo as u8;
        o[4] = bcd(d);
        o[5] = bcd(h);
        o[6] = bcd(mi);
        o[7] = bcd(s);
        o[8] = 0; // cartridge code
        o[9] = self.area;
        o[10] = (self.dotsel as u8) << 6 | 0x34;
        o[11] = 0;
        o[12..16].copy_from_slice(&self.smem);
    }

    /// One block of peripheral data: each port's status, then its device: the digital device
    /// (Table 3.10, ID 02h) or the analog device (Table 3.11, ID 15h: the same two button
    /// bytes, then X, Y, Z) (SMPC p72, Table 3.18).
    pub fn write_peripherals(&mut self) {
        let mut out = Vec::with_capacity(16);
        for (p, analog) in self.pads.into_iter().zip(self.analog) {
            match p {
                Some(b) => {
                    let b = !b;
                    let buttons = [b as u8, (b >> 8) as u8 | 0x07];
                    match analog {
                        None => out.extend_from_slice(&[0xF1, 0x02, buttons[0], buttons[1]]),
                        Some([x, y, z]) => out.extend_from_slice(&[0xF1, 0x15, buttons[0], buttons[1], x, y, z]),
                    }
                }
                None => out.push(0xF0),
            }
        }
        self.oreg[..out.len()].copy_from_slice(&out);
        // the 1st block, nothing more (NPE = 0); the ports' modes from IREG1 (p76)
        self.sr = 0x80 | 0x40 | (self.ireg[1] >> 4 & 3) | (self.ireg[1] >> 6 & 3) << 2;
    }
}

/// SETTIME's parameters (p.56: IREG0-1 the year in BCD, IREG2 the day of the week in its high
/// nibble and the month in hex in its low one, IREG3-6 day, hour, minute and second in BCD) as
/// seconds after the cold-reset time, or None for a date before it. Choice: the day of the week
/// follows the date (p.56 calls data that doesn't exist "undefined").
fn settime_seconds(ireg: &[u8]) -> Option<u64> {
    let bcd = |b: u8| (b >> 4) as i64 * 10 + (b & 15) as i64;
    let (y, mo, d) = (bcd(ireg[0]) * 100 + bcd(ireg[1]), (ireg[2] & 15) as i64, bcd(ireg[3]));
    let secs = bcd(ireg[4]) * 3600 + bcd(ireg[5]) * 60 + bcd(ireg[6]);
    // days since 1970-01-01 of a proleptic Gregorian date
    let days = |y: i64, m: i64, d: i64| {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    };
    let t = (days(y, mo, d) - days(1993, 12, 31)) * 86400 + secs - (23 * 3600 + 59 * 60 + 59);
    u64::try_from(t).ok()
}

/// Date and time from seconds after 1993-12-31 23:59:59 (a Friday): (year, month, day, weekday
/// 0 = Sunday, hour, minute, second).
fn civil(t: u64) -> (u32, u32, u32, u32, u32, u32, u32) {
    let t = t + (23 * 3600 + 59 * 60 + 59);
    let (days, secs) = ((t / 86400) as u32, (t % 86400) as u32);
    let wd = (5 + days) % 7;
    let (mut y, mut mo) = (1993u32, 12u32);
    let mut d = 31 + days;
    // walk forward from 1993-12-00
    let leap = |y: u32| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let mlen = |y: u32, m: u32| [31, if leap(y) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(m - 1) as usize];
    while d > mlen(y, mo) {
        d -= mlen(y, mo);
        mo += 1;
        if mo > 12 {
            mo = 1;
            y += 1;
        }
    }
    (y, mo, d, wd, secs / 3600, secs / 60 % 60, secs % 60)
}

crate::fields!(Smpc {
    ireg,
    oreg,
    sr,
    sf,
    comreg,
    pdr,
    ddr,
    iosel,
    exle,
    smem,
    resd,
    ste,
    area,
    dotsel,
    pending,
    pads,
    analog,
    rtc_base,
    awaiting
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settime_sets_the_clock() {
        // 2026-10-29 (a Thursday) 12:34:56, set at 100 s after power-on; read back 5 s later
        let mut s = Smpc::default();
        s.ireg[..7].copy_from_slice(&[0x20, 0x26, 0x4A, 0x29, 0x12, 0x34, 0x56]);
        s.write(0x1F, cmd::SETTIME, 0);
        assert_eq!(s.oreg[31], cmd::SETTIME, "OREG31 from the start of processing");
        s.complete(100);
        assert!(s.ste);
        assert_eq!(civil(s.rtc_base + 105), (2026, 10, 29, 4, 12, 35, 1));
        // the cold-reset time itself, and a date before it is ignored
        let mut s = Smpc::default();
        s.ireg[..7].copy_from_slice(&[0x19, 0x93, 0x5C, 0x31, 0x23, 0x59, 0x59]);
        s.write(0x1F, cmd::SETTIME, 0);
        s.complete(0);
        assert_eq!(s.rtc_base, 0);
        s.ireg[..7].copy_from_slice(&[0x19, 0x90, 0x01, 0x01, 0, 0, 0]);
        s.write(0x1F, cmd::SETTIME, 0);
        s.complete(0);
        assert_eq!(s.rtc_base, 0);
    }

    #[test]
    fn the_cold_reset_clock_and_a_day_later() {
        assert_eq!(civil(0), (1993, 12, 31, 5, 23, 59, 59));
        assert_eq!(civil(1), (1994, 1, 1, 6, 0, 0, 0));
        assert_eq!(civil(1 + 86400 * 59), (1994, 3, 1, 2, 0, 0, 0));
    }

    #[test]
    fn intback_status_and_a_pad() {
        let mut s = Smpc::default();
        s.write(0x63, 1, 0);
        s.write(0x01, 1, 0);
        s.write(0x03, 0x08, 0);
        s.write(0x05, 0xF0, 0);
        assert!(s.write(0x1F, cmd::INTBACK, 0));
        assert!(s.sf);
        assert_eq!(s.complete(1), Some(cmd::INTBACK));
        assert_eq!((s.read(0x21, 0), s.read(0x23, 0), s.read(0x25, 0), s.read(0x33, 0)), (0x40, 0x19, 0x94, 4));
        assert_eq!(s.read(0x61, 0) & 0x20, 0x20, "peripheral data follows");
        s.pads[0] = Some(pad::START | pad::A);
        s.write_peripherals();
        assert_eq!((s.oreg[0], s.oreg[1], s.oreg[2], s.oreg[3], s.oreg[4]), (0xF1, 0x02, !0x0Cu8, 0xFF, 0xF0));
    }

    fn status_then_peripherals() -> Smpc {
        let mut s = Smpc::default();
        s.write(0x63, 1, 0);
        s.write(0x01, 1, 0);
        s.write(0x03, 0x08, 0);
        s.write(0x05, 0xF0, 0);
        s.write(0x1F, cmd::INTBACK, 0);
        s.complete(0);
        s
    }

    #[test]
    fn intback_continue_toggles_cont_and_brings_the_peripheral_block() {
        let mut s = status_then_peripherals();
        assert!(s.sf, "busy until continue or break");
        assert!(!s.write(0x01, 0x01, 10), "CONT not toggled: nothing");
        assert!(s.write(0x01, 0x81, 10), "CONT toggled: the next block");
        assert_eq!(s.pending, Some((cmd::CONTINUE, 10)));
        assert_eq!(s.complete(0), Some(cmd::CONTINUE));
        assert!(!s.sf);
        assert_eq!(s.oreg[0..2], [0xF1, 0x02]);
        assert_eq!(s.sr, 0xC0, "peripheral SR: 1, PDL, no more data, 15-byte modes (p76)");
    }

    #[test]
    fn an_analog_device_follows_table_3_11() {
        let mut s = Smpc { pads: [Some(pad::B), Some(0)], ..Default::default() };
        s.analog[0] = Some([0x80, 0x10, 0xFF]);
        s.write_peripherals();
        assert_eq!(s.oreg[0..7], [0xF1, 0x15, !0x01u8, 0xFF, 0x80, 0x10, 0xFF]);
        assert_eq!(s.oreg[7..11], [0xF1, 0x02, 0xFF, 0xFF]);
    }

    #[test]
    fn intback_break_ends_it() {
        let mut s = status_then_peripherals();
        assert!(!s.write(0x01, 0x40, 10));
        assert!(!s.sf);
        assert_eq!(s.sr & 0x20, 0);
        assert!(!s.write(0x01, 0x80, 20), "no longer waiting");
    }
}
