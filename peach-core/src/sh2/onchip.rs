//! The SH7604's on-chip modules at FFFFFE00h-FFFFFFFFh (SH7604 Hardware Manual; notes
//! `sh7604-modules.md` §3-9): the INTC's priority and vector registers, the DIVU, the FRT (with
//! the input capture the two Saturn CPUs signal each other through), the DMAC's registers, the
//! WDT, and the BSC/UBC/SCI/power-down registers as plain storage with their write rules.
//!
//! Time is the owning CPU's cycle count; φ is the CPU clock. Counters are computed lazily from
//! the time they were last set, so nothing ticks per instruction.

/// DVCR bits.
const OVF: u32 = 1;
const OVFIE: u32 = 2;
/// The DIVU's execution time (p308).
const DIV_CYCLES: u64 = 39;
const DIV_OVERFLOW_CYCLES: u64 = 6;

/// FTCSR / TIER bits.
const ICF: u8 = 0x80;
const OCFA: u8 = 0x08;
const OCFB: u8 = 0x04;
const FOVF: u8 = 0x02;
const CCLRA: u8 = 0x01;

/// CHCR bits.
const DE: u32 = 1;
const TE: u32 = 2;
const IE: u32 = 4;
/// DMAOR bits.
const DME: u32 = 1;

pub struct Frt {
    pub tier: u8,
    pub ftcsr: u8,
    /// FRC as of `base_time`.
    frc: u16,
    base_time: u64,
    pub ocra: u16,
    pub ocrb: u16,
    pub tcr: u8,
    pub tocr: u8,
    pub icr: u16,
    temp: u8,
}

impl Default for Frt {
    fn default() -> Self {
        Frt { tier: 0x01, ftcsr: 0, frc: 0, base_time: 0, ocra: 0xFFFF, ocrb: 0xFFFF, tcr: 0, tocr: 0xE0, icr: 0, temp: 0 }
    }
}

impl Frt {
    /// φ per FRC count: φ/8, φ/32, φ/128; the external clock never counts here.
    fn divider(&self) -> Option<u64> {
        match self.tcr & 3 {
            0 => Some(8),
            1 => Some(32),
            2 => Some(128),
            _ => None,
        }
    }

    /// Advances FRC to `now`, setting the compare-match and overflow flags it passes. Exact for
    /// any gap: the counter is stepped event to event, not count by count.
    fn sync(&mut self, now: u64) {
        // already counted past `now` (the other CPU's events run behind this one): nothing to do
        if now < self.base_time {
            return;
        }
        let Some(div) = self.divider() else {
            self.base_time = now;
            return;
        };
        let mut counts = (now - self.base_time) / div;
        self.base_time += counts * div;
        while counts > 0 {
            // counts to the next interesting value: OCRA, OCRB or the wrap
            let to = |target: u16, frc: u16| -> u64 { (target.wrapping_sub(frc) as u64).max(1) };
            let mut step = (0x1_0000 - self.frc as u64).min(to(self.ocra, self.frc)).min(to(self.ocrb, self.frc));
            step = step.min(counts);
            let next = self.frc as u64 + step;
            counts -= step;
            if next >= 0x1_0000 {
                self.frc = 0;
                self.ftcsr |= FOVF;
                continue;
            }
            self.frc = next as u16;
            if self.frc == self.ocrb {
                self.ftcsr |= OCFB;
            }
            if self.frc == self.ocra {
                self.ftcsr |= OCFA;
                if self.ftcsr & CCLRA != 0 {
                    self.frc = 0;
                }
            }
        }
    }

    fn next_event(&self) -> u64 {
        let Some(div) = self.divider() else { return u64::MAX };
        let interesting = self.tier & 0x8E != 0;
        if !interesting {
            return u64::MAX;
        }
        let to = |t: u16| (t.wrapping_sub(self.frc) as u64).max(1);
        let counts = (0x1_0000 - self.frc as u64).min(to(self.ocra)).min(to(self.ocrb));
        self.base_time + counts * div
    }

    /// An edge on FTI at `now` (the other CPU wrote MINIT/SINIT): FRC is copied to ICR and ICF
    /// set (p315).
    /// The time may be behind this CPU's own (the writer ran behind it in the schedule): FRC is
    /// then counted back to the writer's time, so the captured value is the same either way.
    pub fn capture(&mut self, now: u64) {
        if now >= self.base_time {
            self.sync(now);
            self.icr = self.frc;
        } else {
            let back = self.divider().map_or(0, |d| (self.base_time - now).div_ceil(d));
            self.icr = self.frc.wrapping_sub(back as u16);
        }
        self.ftcsr |= ICF;
    }
}

#[derive(Default)]
pub struct Divu {
    pub dvsr: u32,
    pub dvdnth: u32,
    pub dvdntl: u32,
    pub dvcr: u32,
    pub vcrdiv: u32,
    /// When the running division ends (accesses before then stall, p309).
    done: u64,
}

impl Divu {
    /// Divides DVDNTH:DVDNTL by DVSR, signed (p308-309). Overflow (a zero divisor or a quotient
    /// outside 32 bits) sets OVF; with OVFIE=0 the quotient saturates to H'7FFFFFFF/H'80000000.
    /// The "intermediate" values the manual leaves undefined are taken as: DVDNTH unchanged, and
    /// with OVFIE=1 the saturated quotient too (CLEAN-ROOM "Choices on ambiguities").
    fn divide(&mut self, now: u64) {
        let dividend = ((self.dvdnth as u64) << 32 | self.dvdntl as u64) as i64;
        let divisor = self.dvsr as i32 as i64;
        let q = if divisor == 0 { None } else { Some(dividend.wrapping_div(divisor)) };
        match q {
            Some(q) if q >= i32::MIN as i64 && q <= i32::MAX as i64 => {
                self.dvdntl = q as u32;
                self.dvdnth = (dividend.wrapping_rem(divisor)) as u32;
                self.done = now + DIV_CYCLES;
            }
            _ => {
                self.dvcr |= OVF;
                let negative = (dividend < 0) != (divisor < 0);
                self.dvdntl = if negative { 0x8000_0000 } else { 0x7FFF_FFFF };
                self.done = now + DIV_OVERFLOW_CYCLES;
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct DmaChannel {
    pub sar: u32,
    pub dar: u32,
    pub tcr: u32,
    pub chcr: u32,
    pub vcr: u32,
    pub drcr: u8,
}

pub struct Wdt {
    pub wtcsr: u8,
    wtcnt: u8,
    base_time: u64,
    pub rstcsr: u8,
}

impl Default for Wdt {
    fn default() -> Self {
        Wdt { wtcsr: 0x18, wtcnt: 0, base_time: 0, rstcsr: 0x1F }
    }
}

impl Wdt {
    fn divider(&self) -> u64 {
        [2, 64, 128, 256, 512, 1024, 4096, 8192][(self.wtcsr & 7) as usize]
    }

    /// Advances WTCNT; an overflow in interval mode sets OVF (p342).
    fn sync(&mut self, now: u64) {
        // already counted past `now` (the other CPU's events run behind this one): nothing to do
        if now < self.base_time {
            return;
        }
        if self.wtcsr & 0x20 == 0 {
            self.base_time = now;
            return;
        }
        let div = self.divider();
        let counts = (now - self.base_time) / div;
        self.base_time += counts * div;
        let total = self.wtcnt as u64 + counts;
        if total > 0xFF && self.wtcsr & 0x40 == 0 {
            self.wtcsr |= 0x80;
        }
        self.wtcnt = total as u8;
    }

    fn next_event(&self) -> u64 {
        if self.wtcsr & 0x60 != 0x20 {
            return u64::MAX;
        }
        self.base_time + (0x100 - self.wtcnt as u64) * self.divider()
    }
}

pub struct OnChip {
    pub ipra: u16,
    pub iprb: u16,
    pub vcra: u16,
    pub vcrb: u16,
    pub vcrc: u16,
    pub vcrd: u16,
    pub vcrwdt: u16,
    pub icr: u16,
    pub divu: Divu,
    pub frt: Frt,
    pub dma: [DmaChannel; 2],
    pub dmaor: u32,
    pub wdt: Wdt,
    /// BCR1, BCR2, WCR, MCR, RTCSR, RTCNT, RTCOR (16-bit values).
    pub bsc: [u16; 7],
    pub sbycr: u8,
    pub fmr: u8,
    /// SCI and UBC registers, kept as written (nothing on the Saturn drives them).
    sci: [u8; 6],
    ubc: [u8; 0x40],
    /// A DMA channel became ready to run (the CPU runs it, it needs the bus).
    pub dma_kick: bool,
}

impl Default for OnChip {
    fn default() -> Self {
        OnChip {
            ipra: 0,
            iprb: 0,
            vcra: 0,
            vcrb: 0,
            vcrc: 0,
            vcrd: 0,
            vcrwdt: 0,
            icr: 0,
            divu: Divu::default(),
            frt: Frt::default(),
            dma: [DmaChannel::default(); 2],
            dmaor: 0,
            wdt: Wdt::default(),
            // BCR1 = H'03F0, BCR2 = H'00FC, WCR = H'AAFF (Table 7.2)
            bsc: [0x03F0, 0x00FC, 0xAAFF, 0, 0, 0, 0],
            sbycr: 0,
            fmr: 0,
            sci: [0; 6],
            ubc: [0; 0x40],
            dma_kick: false,
        }
    }
}

impl OnChip {
    /// The time the next counter event is due (FRT compare/overflow, WDT overflow, the DIVU's
    /// end when its interrupt is enabled).
    /// Brings the FRT and the WDT up to `now`, as `pending` does first. The result does not depend
    /// on how often it runs: both count event to event from the same base, with sticky flags, so
    /// syncing to t1 and then t2 leaves what syncing to t2 alone would (the fast path's lazy sync,
    /// `Sh2::onchip_flush`).
    pub fn sync_timers(&mut self, now: u64) {
        self.wdt.sync(now);
        self.frt.sync(now);
    }

    pub fn next_event(&self) -> u64 {
        let mut t = self.frt.next_event().min(self.wdt.next_event());
        if self.divu.dvcr & (OVF | OVFIE) == (OVF | OVFIE) {
            t = t.min(self.divu.done);
        }
        t
    }

    /// The highest-priority on-chip request at `now`: (level, vector), Table 5.4's order
    /// (DIVU, DMAC, WDT, BSC, SCI, FRT) among equal levels.
    pub fn pending(&mut self, now: u64) -> Option<(u32, u32)> {
        let mut best: Option<(u32, u32)> = None;
        let mut offer = |lvl: u32, vec: u32| {
            if lvl > 0 && best.is_none_or(|(b, _)| lvl > b) {
                best = Some((lvl, vec & 0x7F));
            }
        };
        if self.divu.dvcr & (OVF | OVFIE) == (OVF | OVFIE) && now >= self.divu.done {
            offer((self.ipra >> 12 & 15) as u32, self.divu.vcrdiv);
        }
        for ch in &self.dma {
            if ch.chcr & (TE | IE) == (TE | IE) {
                offer((self.ipra >> 8 & 15) as u32, ch.vcr);
            }
        }
        self.wdt.sync(now);
        if self.wdt.wtcsr & 0x80 != 0 {
            offer((self.ipra >> 4 & 15) as u32, (self.vcrwdt >> 8) as u32);
        }
        self.frt.sync(now);
        let f = &self.frt;
        let lvl = (self.iprb >> 8 & 15) as u32;
        if f.ftcsr & ICF != 0 && f.tier & ICF != 0 {
            offer(lvl, (self.vcrc >> 8) as u32);
        } else if (f.ftcsr & OCFA != 0 && f.tier & 0x08 != 0) || (f.ftcsr & OCFB != 0 && f.tier & 0x04 != 0) {
            offer(lvl, self.vcrc as u32);
        } else if f.ftcsr & FOVF != 0 && f.tier & 0x02 != 0 {
            offer(lvl, (self.vcrd >> 8) as u32);
        }
        best
    }

    /// Every on-chip source and its interrupt settings, for the log when a vector 0 is taken
    /// (diagnostics: the source, whether it requests now, its level and its vector number).
    pub fn describe_sources(&self) -> String {
        let f = &self.frt;
        let frt_lvl = self.iprb >> 8 & 15;
        let mut out = format!("IPRA {:04X} IPRB {:04X}", self.ipra, self.iprb);
        let mut src = |name: &str, on: bool, lvl: u16, vec: u32| {
            out += &format!("; {name} {}lvl {lvl:X} vec {vec:02X}h", if on { "REQUESTING " } else { "" });
        };
        src("divu", self.divu.dvcr & (OVF | OVFIE) == (OVF | OVFIE), self.ipra >> 12 & 15, self.divu.vcrdiv);
        for (n, ch) in self.dma.iter().enumerate() {
            src(&format!("dma{n} (chcr {:X})", ch.chcr), ch.chcr & (TE | IE) == (TE | IE), self.ipra >> 8 & 15, ch.vcr);
        }
        src(&format!("wdt (wtcsr {:02X})", self.wdt.wtcsr), self.wdt.wtcsr & 0x80 != 0, self.ipra >> 4 & 15, (self.vcrwdt >> 8) as u32);
        let ftcsr = format!("frt (tier {:02X} ftcsr {:02X})", f.tier, f.ftcsr);
        src(&format!("{ftcsr} ici"), f.ftcsr & ICF != 0 && f.tier & ICF != 0, frt_lvl, (self.vcrc >> 8) as u32);
        src("oci", (f.ftcsr & OCFA != 0 && f.tier & 0x08 != 0) || (f.ftcsr & OCFB != 0 && f.tier & 0x04 != 0), frt_lvl, self.vcrc as u32 & 0x7F);
        src("ovi", f.ftcsr & FOVF != 0 && f.tier & 0x02 != 0, frt_lvl, (self.vcrd >> 8) as u32);
        out
    }

    /// Reads an on-chip register. Returns the value and the cycles the access stalls (a DIVU
    /// access while it divides waits for it, p309). Sizes the CPU already rejected never come.
    pub fn read(&mut self, addr: u32, size: u32, now: u64) -> (u32, u64) {
        let a = addr & 0x1FF;
        if (0x100..0x140).contains(&a) {
            let stall = self.divu.done.saturating_sub(now);
            return (self.divu_read(a), stall);
        }
        let v = match a {
            0x000..=0x005 => self.sci[(a & 7) as usize] as u32,
            0x010..=0x019 => self.frt_read(a, now) as u32,
            0x060 => hi_lo(self.iprb, a, size),
            0x061 => self.iprb as u32 & 0xFF,
            0x062..=0x069 => {
                let r = [self.vcra, self.vcrb, self.vcrc, self.vcrd][((a - 0x62) / 2) as usize];
                if size == 2 {
                    r as u32
                } else if a & 1 == 0 {
                    (r >> 8) as u32
                } else {
                    (r & 0xFF) as u32
                }
            }
            0x071 | 0x072 => self.dma[(a - 0x71) as usize].drcr as u32,
            0x080 => self.wdt_read(0, now),
            0x081 => self.wdt_read(1, now),
            0x083 => self.wdt.rstcsr as u32,
            0x090 => self.fmr as u32,
            0x091 => self.sbycr as u32,
            0x0E0..=0x0E5 => {
                let r = [self.icr, self.ipra, self.vcrwdt][((a - 0xE0) / 2) as usize];
                if size == 2 {
                    r as u32
                } else if a & 1 == 0 {
                    (r >> 8) as u32
                } else {
                    (r & 0xFF) as u32
                }
            }
            0x140..=0x17F => {
                let i = (a - 0x140) as usize;
                match size {
                    1 => self.ubc[i] as u32,
                    2 => u16::from_be_bytes([self.ubc[i], self.ubc[i + 1]]) as u32,
                    _ => 0,
                }
            }
            0x180..=0x1B3 => self.dma_read(a),
            0x1E0..=0x1FB => {
                // BSC: 16-bit registers, read at +2 (16-bit) or whole (32-bit, upper half 0)
                self.bsc[((a - 0x1E0) / 4) as usize] as u32
            }
            _ => 0,
        };
        (v, 0)
    }

    /// Writes an on-chip register. Returns the stall cycles.
    pub fn write(&mut self, addr: u32, v: u32, size: u32, now: u64) -> u64 {
        let a = addr & 0x1FF;
        if (0x100..0x140).contains(&a) {
            let stall = self.divu.done.saturating_sub(now);
            self.divu_write(a, v, now + stall);
            return stall;
        }
        match a {
            0x000..=0x005 => self.sci[(a & 7) as usize] = v as u8,
            0x010..=0x019 => self.frt_write(a, v as u8, now),
            0x060 | 0x061 => self.iprb = put(self.iprb, a, v, size) & 0xFF00,
            0x062..=0x069 => {
                let i = ((a - 0x62) / 2) as usize;
                let r = [&mut self.vcra, &mut self.vcrb, &mut self.vcrc, &mut self.vcrd];
                let mask = [0x7F7F, 0x7F7F, 0x7F7F, 0x7F00][i];
                *r[i] = put(*r[i], a, v, size) & mask;
            }
            0x071 | 0x072 => self.dma[(a - 0x71) as usize].drcr = v as u8 & 3,
            0x080 | 0x082 if size == 2 => self.wdt_write(a, v as u16, now),
            0x090 => self.fmr = v as u8 & 3,
            0x091 => self.sbycr = v as u8 & 0xDF,
            0x0E0 | 0x0E1 => self.icr = (self.icr & 0x8000) | (put(self.icr, a, v, size) & 0x0101),
            0x0E2 | 0x0E3 => self.ipra = put(self.ipra, a, v, size) & 0xFFF0,
            0x0E4 | 0x0E5 => self.vcrwdt = put(self.vcrwdt, a, v, size) & 0x7F7F,
            0x140..=0x17F => {
                let i = (a - 0x140) as usize;
                match size {
                    1 => self.ubc[i] = v as u8,
                    2 => self.ubc[i..i + 2].copy_from_slice(&(v as u16).to_be_bytes()),
                    _ => {}
                }
            }
            0x180..=0x1B3 => self.dma_write(a, v),
            0x1E0..=0x1FB
                // only 32-bit writes with H'A55A in the upper half are performed (p150)
                if size == 4 && v >> 16 == 0xA55A => {
                    self.bsc[((a - 0x1E0) / 4) as usize] = v as u16;
                }
            _ => {}
        }
        0
    }

    fn divu_read(&mut self, a: u32) -> u32 {
        match a & 0x1C {
            0x00 => self.divu.dvsr,
            0x04 | 0x14 => self.divu.dvdntl,
            0x08 => self.divu.dvcr,
            0x0C => self.divu.vcrdiv,
            0x10 => self.divu.dvdnth,
            _ => 0,
        }
    }

    fn divu_write(&mut self, a: u32, v: u32, now: u64) {
        match a & 0x1C {
            0x00 => self.divu.dvsr = v,
            0x04 => {
                // DVDNT: 32/32, the dividend sign-extended into DVDNTH (p306)
                self.divu.dvdntl = v;
                self.divu.dvdnth = (v as i32 >> 31) as u32;
                self.divu.divide(now);
            }
            0x08 => self.divu.dvcr = v & 3,
            0x0C => self.divu.vcrdiv = v & 0x7F,
            0x10 => self.divu.dvdnth = v,
            0x14 => {
                self.divu.dvdntl = v;
                self.divu.divide(now);
            }
            _ => {}
        }
    }

    /// FRT bytes; FRC, OCRx (write) and ICR go through TEMP, high byte first (§11.3).
    fn frt_read(&mut self, a: u32, now: u64) -> u8 {
        self.frt.sync(now);
        let f = &mut self.frt;
        match a {
            0x010 => f.tier,
            0x011 => f.ftcsr,
            0x012 => {
                f.temp = f.frc as u8;
                (f.frc >> 8) as u8
            }
            0x013 => f.temp,
            0x014 => (if f.tocr & 0x10 == 0 { f.ocra } else { f.ocrb } >> 8) as u8,
            0x015 => (if f.tocr & 0x10 == 0 { f.ocra } else { f.ocrb }) as u8,
            0x016 => f.tcr,
            0x017 => f.tocr,
            0x018 => {
                f.temp = f.icr as u8;
                (f.icr >> 8) as u8
            }
            _ => f.temp,
        }
    }

    fn frt_write(&mut self, a: u32, v: u8, now: u64) {
        self.frt.sync(now);
        let f = &mut self.frt;
        match a {
            0x010 => f.tier = (v & 0x8E) | 1,
            // flags clear by writing 0 (after reading 1); they cannot be set; CCLRA is plain
            0x011 => f.ftcsr = (f.ftcsr & (v | 0x01) & 0x8E) | (v & CCLRA),
            0x012 | 0x014 => f.temp = v,
            0x013 => {
                f.frc = (f.temp as u16) << 8 | v as u16;
                f.base_time = now;
            }
            0x015 => {
                let w = (f.temp as u16) << 8 | v as u16;
                if f.tocr & 0x10 == 0 {
                    f.ocra = w;
                } else {
                    f.ocrb = w;
                }
            }
            0x016 => {
                f.tcr = v & 0x83;
                f.base_time = now;
            }
            0x017 => f.tocr = (v & 0x13) | 0xE0,
            _ => {}
        }
    }

    fn wdt_read(&mut self, which: u32, now: u64) -> u32 {
        self.wdt.sync(now);
        if which == 0 { self.wdt.wtcsr as u32 } else { self.wdt.wtcnt as u32 }
    }

    /// WDT writes are words with a key in the upper byte (Fig 12.2/12.3).
    fn wdt_write(&mut self, a: u32, v: u16, now: u64) {
        self.wdt.sync(now);
        let (key, data) = ((v >> 8) as u8, v as u8);
        match (a, key) {
            (0x080, 0x5A) => {
                self.wdt.wtcnt = data;
                self.wdt.base_time = now;
            }
            (0x080, 0xA5) => {
                let ovf = self.wdt.wtcsr & data & 0x80;
                self.wdt.wtcsr = ovf | (data & 0x67) | 0x18;
                // watchdog mode with the timer on: its overflow (a reset) is not modelled, so a
                // title that selects it shows up in a title run (once a process)
                static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if data & 0x60 == 0x60 && !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    eprintln!("WDT watchdog mode selected, not modelled");
                }
                if data & 0x20 == 0 {
                    self.wdt.wtcnt = 0;
                }
                self.wdt.base_time = now;
            }
            (0x082, 0xA5) if data == 0 => self.wdt.rstcsr &= 0x7F,
            (0x082, 0x5A) => self.wdt.rstcsr = (self.wdt.rstcsr & 0x80) | (data & 0x60) | 0x1F,
            _ => {}
        }
    }

    fn dma_read(&self, a: u32) -> u32 {
        if a == 0x1B0 {
            return self.dmaor;
        }
        let (ch, r) = if a < 0x190 {
            (0, a - 0x180)
        } else if a < 0x1A0 {
            (1, a - 0x190)
        } else {
            ((a - 0x1A0) as usize / 8, 0x20)
        };
        let c = &self.dma[ch];
        match r {
            0x0 => c.sar,
            0x4 => c.dar,
            0x8 => c.tcr & 0xFF_FFFF,
            0xC => c.chcr,
            _ => c.vcr,
        }
    }

    fn dma_write(&mut self, a: u32, v: u32) {
        if a == 0x1B0 {
            // AE and NMIF clear by writing 0 after reading 1
            self.dmaor = (self.dmaor & v & 0x6) | (v & 0x9);
        } else {
            let (ch, r) = if a < 0x190 {
                (0, a - 0x180)
            } else if a < 0x1A0 {
                (1, a - 0x190)
            } else {
                ((a - 0x1A0) as usize / 8, 0x20)
            };
            let c = &mut self.dma[ch];
            match r {
                0x0 => c.sar = v,
                0x4 => c.dar = v,
                0x8 => c.tcr = v & 0xFF_FFFF,
                0xC => c.chcr = (c.chcr & v & TE) | (v & 0xFFFD),
                _ => c.vcr = v & 0xFF,
            }
        }
        self.dma_kick = self.dmaor & 0x7 == DME && self.dma.iter().any(|c| c.chcr & (DE | TE) == DE && c.chcr & 0x200 != 0);
    }
}

/// Reads a 16-bit register byte- or word-wise.
fn hi_lo(r: u16, a: u32, size: u32) -> u32 {
    if size == 2 {
        r as u32
    } else if a & 1 == 0 {
        (r >> 8) as u32
    } else {
        (r & 0xFF) as u32
    }
}

/// Writes `v` into a 16-bit register at byte or word size.
fn put(r: u16, a: u32, v: u32, size: u32) -> u16 {
    match size {
        1 if a & 1 == 0 => (r & 0x00FF) | (v as u16) << 8,
        1 => (r & 0xFF00) | (v as u16 & 0xFF),
        _ => v as u16,
    }
}

crate::fields!(Frt { tier, ftcsr, frc, base_time, ocra, ocrb, tcr, tocr, icr, temp });
crate::fields!(Divu { dvsr, dvdnth, dvdntl, dvcr, vcrdiv, done });
crate::fields!(DmaChannel { sar, dar, tcr, chcr, vcr, drcr });
crate::fields!(Wdt { wtcsr, wtcnt, base_time, rstcsr });
crate::fields!(OnChip { ipra, iprb, vcra, vcrb, vcrc, vcrd, vcrwdt, icr, divu, frt, dma, dmaor, wdt, bsc, sbycr, fmr, sci, ubc, dma_kick });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divu_32_and_64_bit_and_overflow() {
        let mut o = OnChip::default();
        o.write(0xFFFF_FF00, (-7i32) as u32, 4, 0);
        o.write(0xFFFF_FF04, 100, 4, 0);
        let (q, stall) = o.read(0xFFFF_FF04, 4, 1);
        assert_eq!((q as i32, stall), (-14, 38), "a read during the division waits for it");
        assert_eq!(o.read(0xFFFF_FF10, 4, 100).0 as i32, 2, "the remainder takes the dividend's sign");
        // 64/32
        o.write(0xFFFF_FF00, 3, 4, 200);
        o.write(0xFFFF_FF10, 1, 4, 200);
        o.write(0xFFFF_FF14, 0, 4, 200);
        assert_eq!(o.read(0xFFFF_FF14, 4, 300).0, 0x5555_5555);
        assert_eq!(o.read(0xFFFF_FF10, 4, 300).0, 1);
        // overflow: divide by zero, OVFIE=0 saturates
        o.write(0xFFFF_FF00, 0, 4, 400);
        o.write(0xFFFF_FF04, 5, 4, 400);
        assert_eq!(o.read(0xFFFF_FF04, 4, 500).0, 0x7FFF_FFFF);
        assert_eq!(o.read(0xFFFF_FF08, 4, 500).0 & 1, 1);
    }

    #[test]
    fn frt_counts_compares_and_captures() {
        let mut o = OnChip::default();
        // OCRA = 10, CCLRA, φ/8
        o.write(0xFFFF_FE14, 0, 1, 0);
        o.write(0xFFFF_FE15, 10, 1, 0);
        o.write(0xFFFF_FE11, CCLRA as u32, 1, 0);
        assert_eq!(o.read(0xFFFF_FE12, 1, 8 * 7).0, 0);
        assert_eq!(o.read(0xFFFF_FE13, 1, 8 * 7).0, 7, "the low byte comes from TEMP");
        assert_eq!(o.read(0xFFFF_FE11, 1, 8 * 12).0 as u8 & OCFA, OCFA, "compare match A");
        assert_eq!(o.read(0xFFFF_FE12, 1, 8 * 12).0, 0);
        assert_eq!(o.read(0xFFFF_FE13, 1, 8 * 12).0, 2, "cleared at the match, then 2 more counts");
        o.frt.capture(8 * 15);
        assert_eq!((o.frt.icr, o.frt.ftcsr & ICF), (5, ICF));
        // the capture raises ICI once enabled with a level
        o.write(0xFFFF_FE10, 0x80, 1, 8 * 15);
        o.write(0xFFFF_FE60, 0x0F00, 2, 8 * 15);
        o.write(0xFFFF_FE66, 0x6400, 2, 8 * 15);
        assert_eq!(o.pending(8 * 15), Some((15, 0x64)));
    }

    #[test]
    fn bsc_and_wdt_write_keys() {
        let mut o = OnChip::default();
        o.write(0xFFFF_FFE8, 0x1234, 4, 0);
        assert_eq!(o.read(0xFFFF_FFE8, 4, 0).0, 0xAAFF, "no A55A key: ignored");
        o.write(0xFFFF_FFE8, 0xA55A_1234, 4, 0);
        assert_eq!(o.read(0xFFFF_FFE8, 4, 0).0, 0x1234);
        o.write(0xFFFF_FE80, 0x5A40, 2, 0);
        assert_eq!(o.read(0xFFFF_FE81, 1, 0).0, 0x40);
        o.write(0xFFFF_FE80, 0x40, 1, 0);
        assert_eq!(o.read(0xFFFF_FE81, 1, 0).0, 0x40, "byte writes do nothing");
    }
}
