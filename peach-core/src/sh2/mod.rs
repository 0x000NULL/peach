//! The SH7604 (SH-2): the reference interpreter, its memory interface (cache, cache-through,
//! the purge and array areas, the on-chip registers) and exception processing.
//!
//! Sources (CLEAN-ROOM): Hitachi's SH-1/SH-2 Programming Manual (instructions; notes
//! `sh2-isa.md`) and the SH7604 Hardware Manual (exceptions, cache, on-chip modules; notes
//! `sh7604-modules.md`). Where the manuals are ambiguous the choice is named at the code and in
//! CLEAN-ROOM's "Choices on ambiguities".

pub mod cache;
mod exec;
pub mod onchip;
// save states (crate::state): `id` is fixed by construction
crate::fields!(Sh2 {
    r,
    sr,
    gbr,
    vbr,
    mach,
    macl,
    pr,
    pc,
    cycles,
    cache,
    onchip,
    irl,
    irl_taken,
    nmi,
    sleeping,
    int_block,
    slot_target,
    address_error,
    instructions,
    yield_shared
});

#[cfg(test)]
mod tests;

use cache::{Cache, Lookup};
use onchip::OnChip;

/// SR bits (Programming Manual p.16; the I3-I0 mask at bits 7-4).
pub const T: u32 = 0x001;
pub const S: u32 = 0x002;
pub const IMASK: u32 = 0x0F0;
pub const Q: u32 = 0x100;
pub const M: u32 = 0x200;
/// SR bits that LDC, LDC.L and RTE can write (p.94).
pub const SR_MASK: u32 = 0x3F3;

/// Exception vector numbers (SH7604 Table 4.3).
pub mod vector {
    pub const GENERAL_ILLEGAL: u32 = 4;
    pub const SLOT_ILLEGAL: u32 = 6;
    pub const CPU_ADDRESS_ERROR: u32 = 9;
    pub const DMA_ADDRESS_ERROR: u32 = 10;
    pub const NMI: u32 = 11;
}

/// The opcode in Peach's HLE BIOS window that traps to Rust: `F0nn` (1111 is unassigned on the
/// SH-2, p.291), only when fetched from the BIOS ROM window. `nn` names the service.
pub const HLE_TRAP: u16 = 0xF000;

/// The memory outside the CPU: everything below the on-chip modules (A28-A0 after the cache
/// decision). `now` is the accessing CPU's local cycle count, so devices can catch up to it.
pub trait Sh2Bus {
    fn read8(&mut self, cpu: usize, addr: u32, now: u64) -> u8;
    fn read16(&mut self, cpu: usize, addr: u32, now: u64) -> u16;
    fn read32(&mut self, cpu: usize, addr: u32, now: u64) -> u32;
    fn write8(&mut self, cpu: usize, addr: u32, v: u8, now: u64);
    fn write16(&mut self, cpu: usize, addr: u32, v: u16, now: u64);
    fn write32(&mut self, cpu: usize, addr: u32, v: u32, now: u64);
    /// Extra cycles one external access at `addr` costs (wait states; approximate).
    fn wait(&self, addr: u32) -> u32;
    /// A 16-bit read with no side effects, to look at an instruction before running it.
    fn peek16(&mut self, addr: u32) -> u16;
    /// Diagnostics: CPU `cpu`'s reads from now until `false` are its exception vector fetch,
    /// not data reads (the device summary leaves them out).
    fn vector_fetch(&mut self, _cpu: usize, _on: bool) {}
    /// Diagnostics: CPU `cpu`'s DMAC drives the accesses from now until `false` (the io trace
    /// books them to it, not to the CPU's PC).
    fn dmac(&mut self, _cpu: usize, _on: bool) {}
}

/// What a step ended with, for the scheduler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// An instruction (or an exception entry) ran.
    Ran,
    /// The CPU is in SLEEP with nothing to wake it.
    Sleeping,
    /// The CPU fetched an HLE trap `F0nn` in the BIOS window; PC is still at the trap. The
    /// machine runs service `nn` and then calls [`Sh2::hle_return`].
    Hle(u8),
    /// The instruction would access the cache-through area while `yield_shared` is set: it was
    /// not executed. The scheduler runs the other CPU up to this one's time and steps again
    /// (`docs/M1-SYNC.md`, the shared-access rule).
    Yield,
}

/// An access a CPU address error rejected (diagnostics).
#[derive(Clone, Copy, Debug)]
pub struct Rejected {
    pub addr: u32,
    pub size: u8,
    pub write: bool,
    pub fetch: bool,
}

/// A data access in the watched range (diagnostics).
#[derive(Clone, Copy, Debug)]
pub struct Watched {
    pub pc: u32,
    pub write: bool,
    pub addr: u32,
    pub size: u8,
    pub value: u32,
    pub cycles: u64,
    /// The on-chip DMAC's access (its channel's transfer), not the CPU's own; `pc` is then the
    /// instruction the CPU was at.
    pub dma: bool,
    /// The CPU's own vector fetch on taking an exception or interrupt (VBR + 4 x vector), not a
    /// data read by the program; `pc` is then the instruction it interrupted.
    pub vector: bool,
}

pub struct Sh2 {
    /// Diagnostics, off when None: data reads and writes of (start, length) (addresses without their
    /// partition bits) are recorded. Not saved in states.
    pub watch: Option<(u32, u32, Vec<Watched>)>,
    pub r: [u32; 16],
    pub sr: u32,
    pub gbr: u32,
    pub vbr: u32,
    pub mach: u32,
    pub macl: u32,
    pub pr: u32,
    /// The address of the next instruction to execute.
    pub pc: u32,
    /// Local time in CPU clock cycles.
    pub cycles: u64,
    pub cache: Cache,
    pub onchip: OnChip,
    /// Which CPU this is (0 master, 1 slave): passed to the bus.
    pub id: usize,
    /// An external interrupt request from the SCU: (level 1-15, vector). Level 0 = none.
    pub irl: (u8, u8),
    /// Set when an IRL interrupt was taken (the SCU's acknowledge), cleared by the machine.
    pub irl_taken: bool,
    /// NMI requested (edge, consumed when taken).
    pub nmi: bool,
    pub sleeping: bool,
    /// Interrupts are not accepted before the next instruction (after LDC/LDS/STC/STS).
    int_block: bool,
    /// While executing a delay slot: the branch target (for slot-illegal and PC-relative).
    slot_target: Option<u32>,
    /// A CPU address error raised by the current instruction.
    address_error: bool,
    /// Diagnostics: the last access a CPU address error rejected (Table 4.6), for the log at the
    /// unhandled trap. Not saved in states.
    pub rejected: Option<Rejected>,
    /// Diagnostics: the next watched read is the exception's vector fetch (`Watched::vector`).
    fetching_vector: bool,
    /// Instructions executed (for MIPS numbers and traces).
    pub instructions: u64,
    /// Set by the scheduler while the other CPU is behind this one in time: an access to the
    /// cache-through area (shared memory, MINIT/SINIT, the SMPC and SCU registers) yields first.
    pub yield_shared: bool,
    /// The engine check's reference (M6): every shortcut of the fast path off (the yield judge and
    /// the on-chip check on every instruction). Not saved.
    pub reference: bool,
    /// The on-chip check's shortcut (M6): before this time no on-chip module can request an
    /// interrupt, at any level, unless something below resets it to 0. Set only by a check that
    /// found no request at all, to `OnChip::next_event` (the earliest compare match, overflow,
    /// WDT overflow or division end). Reset (`onchip_changed`) by every on-chip register write
    /// (DMA runs included), an FRT capture, power-on, a state load and any change from outside
    /// (`onchip_mut`). Not saved.
    pub onchip_quiet: u64,
    /// The time of the latest skipped check: where the reference would have synced the FRT and
    /// the WDT. They are synced to it (`onchip_flush`) before anything reads them. Not saved.
    onchip_lazy: Option<u64>,
}

impl Sh2 {
    pub fn new(id: usize) -> Sh2 {
        Sh2 {
            r: [0; 16],
            sr: IMASK,
            gbr: 0,
            vbr: 0,
            mach: 0,
            macl: 0,
            pr: 0,
            pc: 0,
            cycles: 0,
            cache: Cache::default(),
            onchip: OnChip::default(),
            id,
            irl: (0, 0),
            irl_taken: false,
            watch: None,
            nmi: false,
            sleeping: false,
            int_block: false,
            slot_target: None,
            address_error: false,
            rejected: None,
            fetching_vector: false,
            instructions: 0,
            yield_shared: false,
            reference: false,
            onchip_quiet: 0,
            onchip_lazy: None,
        }
    }

    /// Power-on reset (SH7604 §4.2): PC and SP from the vector table at 0 and 4, VBR 0, SR.I
    /// 1111, the on-chip modules initialised, CCR.CE cleared (the cache's tags are not).
    pub fn power_on<B: Sh2Bus>(&mut self, bus: &mut B) {
        self.onchip = OnChip::default();
        self.onchip_changed();
        self.cache.ccr = 0;
        self.vbr = 0;
        self.sr = IMASK;
        self.sleeping = false;
        self.int_block = false;
        self.slot_target = None;
        self.pc = bus.read32(self.id, 0, self.cycles);
        self.r[15] = bus.read32(self.id, 4, self.cycles);
    }

    #[inline]
    pub fn t(&self) -> bool {
        self.sr & T != 0
    }

    #[inline]
    pub fn set_t(&mut self, v: bool) {
        self.sr = (self.sr & !T) | v as u32;
    }

    /// The interrupt mask (SR.I3-I0).
    pub fn imask(&self) -> u32 {
        (self.sr & IMASK) >> 4
    }

    // ---- memory ------------------------------------------------------------------------------

    fn misaligned(&mut self, addr: u32, size: u32, write: bool) -> bool {
        if addr & (size - 1) != 0 {
            self.address_error = true;
            self.rejected = Some(Rejected { addr, size: size as u8, write, fetch: false });
            return true;
        }
        false
    }

    /// A line fill from external memory into way `w`: four longwords, the requested one last
    /// (Fig 8.4).
    fn fill<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, w: usize) {
        let base = addr & 0x1FFF_FFF0;
        let at = Cache::line(addr, w);
        let crit = addr & 0xC;
        for k in 1..=4u32 {
            let off = (crit + 4 * k) & 0xC;
            let v = bus.read32(self.id, base | off, self.cycles);
            self.cycles += 1 + bus.wait(base) as u64;
            self.cache.data[at + off as usize..at + off as usize + 4].copy_from_slice(&v.to_be_bytes());
        }
    }

    /// The cache line holding `addr` (filling it on a miss), or None to go to memory.
    #[inline]
    fn cached_line<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, fetch: bool) -> Option<usize> {
        match self.cache.lookup(addr, fetch) {
            Lookup::Hit(w) => Some(Cache::line(addr, w)),
            Lookup::Fill(w) => {
                self.fill(bus, addr, w);
                Some(Cache::line(addr, w))
            }
            Lookup::Bypass => None,
        }
    }

    /// Records a data access in the watched range (diagnostics; `watch`).
    fn watched(&mut self, addr: u32, size: u8, v: u32) {
        self.watched_access(addr, size, v, false);
    }

    fn watched_access(&mut self, addr: u32, size: u8, v: u32, write: bool) {
        if let Some((start, len, log)) = self.watch.as_mut() {
            if (addr & 0x07FF_FFFF).wrapping_sub(*start) < *len {
                log.push(Watched { pc: self.pc, write, addr, size, value: v, cycles: self.cycles, dma: false, vector: self.fetching_vector });
            }
        }
    }

    /// Records a DMAC access in the watched range (diagnostics; `watch`).
    fn watched_dma(&mut self, addr: u32, size: u8, v: u32, write: bool) {
        if let Some((start, len, log)) = self.watch.as_mut() {
            if (addr & 0x07FF_FFFF).wrapping_sub(*start) < *len {
                log.push(Watched { pc: self.pc, write, addr, size, value: v, cycles: self.cycles, dma: true, vector: false });
            }
        }
    }

    pub fn read8<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u8 {
        let v = self.read8_raw(bus, addr);
        if self.watch.is_some() {
            self.watched(addr, 1, v as u32);
        }
        v
    }

    pub fn read16<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u16 {
        let v = self.read16_raw(bus, addr);
        if self.watch.is_some() {
            self.watched(addr, 2, v as u32);
        }
        v
    }

    pub fn read32<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u32 {
        let v = self.read32_raw(bus, addr);
        if self.watch.is_some() {
            self.watched(addr, 4, v);
        }
        v
    }

    fn read8_raw<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u8 {
        match addr >> 29 {
            0 if self.cache.enabled() => match self.cached_line(bus, addr, false) {
                Some(l) => self.cache.data[l + (addr & 15) as usize],
                None => self.ext_read8(bus, addr),
            },
            0 | 1 => self.ext_read8(bus, addr),
            6 => self.cache.data[(addr & 0xFFF) as usize],
            7 => self.onchip_read(addr, 1) as u8,
            _ => 0,
        }
    }

    fn read16_raw<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u16 {
        if self.misaligned(addr, 2, false) {
            return 0;
        }
        match addr >> 29 {
            0 if self.cache.enabled() => match self.cached_line(bus, addr, false) {
                Some(l) => {
                    let i = l + (addr & 15) as usize;
                    u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]])
                }
                None => self.ext_read16(bus, addr),
            },
            0 | 1 => self.ext_read16(bus, addr),
            6 => {
                let i = (addr & 0xFFF) as usize;
                u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]])
            }
            7 => self.onchip_read(addr, 2) as u16,
            _ => 0,
        }
    }

    fn read32_raw<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u32 {
        if self.misaligned(addr, 4, false) {
            return 0;
        }
        match addr >> 29 {
            0 if self.cache.enabled() => match self.cached_line(bus, addr, false) {
                Some(l) => {
                    let i = l + (addr & 15) as usize;
                    u32::from_be_bytes(self.cache.data[i..i + 4].try_into().unwrap())
                }
                None => self.ext_read32(bus, addr),
            },
            0 | 1 => self.ext_read32(bus, addr),
            3 => self.cache.read_address_array(addr),
            6 => {
                let i = (addr & 0xFFF) as usize;
                u32::from_be_bytes(self.cache.data[i..i + 4].try_into().unwrap())
            }
            7 => self.onchip_read(addr, 4),
            _ => 0,
        }
    }

    /// The instruction at `addr` (fetches go through the cache with the ID bit).
    #[inline]
    fn fetch<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u16 {
        if addr & 1 != 0 || addr >> 29 == 7 {
            self.address_error = true;
            self.rejected = Some(Rejected { addr, size: 2, write: false, fetch: true });
            return 0x0009; // NOP; the address error is taken after it
        }
        if addr >> 29 == 0
            && self.cache.enabled()
            && let Some(l) = self.cached_line(bus, addr, true)
        {
            let i = l + (addr & 15) as usize;
            return u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]]);
        }
        match addr >> 29 {
            0 | 1 => self.ext_read16(bus, addr),
            6 => {
                let i = (addr & 0xFFF) as usize;
                u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]])
            }
            _ => 0,
        }
    }

    /// The instruction at `addr` as `fetch` would see it, without its time or cache effects.
    fn peek<B: Sh2Bus>(&self, bus: &mut B, addr: u32) -> Option<u16> {
        if addr & 1 != 0 {
            return None;
        }
        if addr >> 29 == 0
            && self.cache.enabled()
            && let Some(l) = self.cache.peek(addr)
        {
            let i = l + (addr & 15) as usize;
            return Some(u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]]));
        }
        match addr >> 29 {
            0 | 1 => Some(bus.peek16(addr & 0x1FFF_FFFF)),
            6 => {
                let i = (addr & 0xFFF) as usize;
                Some(u16::from_be_bytes([self.cache.data[i], self.cache.data[i + 1]]))
            }
            _ => None,
        }
    }

    fn ext_read8<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u8 {
        let a = addr & 0x1FFF_FFFF;
        self.cycles += bus.wait(a) as u64;
        bus.read8(self.id, a, self.cycles)
    }
    fn ext_read16<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u16 {
        let a = addr & 0x1FFF_FFFF;
        self.cycles += bus.wait(a) as u64;
        bus.read16(self.id, a, self.cycles)
    }
    fn ext_read32<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) -> u32 {
        let a = addr & 0x1FFF_FFFF;
        self.cycles += bus.wait(a) as u64;
        bus.read32(self.id, a, self.cycles)
    }

    /// Writes go to memory; a cached-area write that hits also updates the data array (p235).
    /// A cache-through write never touches the data array (p236).
    pub fn write8<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, v: u8) {
        if self.watch.is_some() {
            self.watched_access(addr, 1, v as u32, true);
        }
        match addr >> 29 {
            0 | 1 => {
                if addr >> 29 == 0
                    && self.cache.enabled()
                    && let Some(w) = self.cache.write_hit(addr)
                {
                    self.cache.data[Cache::line(addr, w) + (addr & 15) as usize] = v;
                }
                let a = addr & 0x1FFF_FFFF;
                self.cycles += bus.wait(a) as u64;
                bus.write8(self.id, a, v, self.cycles);
            }
            6 => self.cache.data[(addr & 0xFFF) as usize] = v,
            7 => self.onchip_write(bus, addr, v as u32, 1),
            _ => {}
        }
    }

    pub fn write16<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, v: u16) {
        if self.watch.is_some() {
            self.watched_access(addr, 2, v as u32, true);
        }
        if self.misaligned(addr, 2, true) {
            return;
        }
        match addr >> 29 {
            0 | 1 => {
                if addr >> 29 == 0
                    && self.cache.enabled()
                    && let Some(w) = self.cache.write_hit(addr)
                {
                    let i = Cache::line(addr, w) + (addr & 15) as usize;
                    self.cache.data[i..i + 2].copy_from_slice(&v.to_be_bytes());
                }
                let a = addr & 0x1FFF_FFFF;
                self.cycles += bus.wait(a) as u64;
                bus.write16(self.id, a, v, self.cycles);
            }
            2 => self.cache.purge_line(addr),
            6 => {
                let i = (addr & 0xFFF) as usize;
                self.cache.data[i..i + 2].copy_from_slice(&v.to_be_bytes());
            }
            7 if addr >= 0xFFFF_FE00 => {
                self.onchip_write(bus, addr, v as u32, 2);
            } // FFFF8000-FFFFBFFF: the SDRAM mode register writes, nothing to model
            _ => {}
        }
    }

    pub fn write32<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, v: u32) {
        if self.watch.is_some() {
            self.watched_access(addr, 4, v, true);
        }
        if self.misaligned(addr, 4, true) {
            return;
        }
        match addr >> 29 {
            0 | 1 => {
                if addr >> 29 == 0
                    && self.cache.enabled()
                    && let Some(w) = self.cache.write_hit(addr)
                {
                    let i = Cache::line(addr, w) + (addr & 15) as usize;
                    self.cache.data[i..i + 4].copy_from_slice(&v.to_be_bytes());
                }
                let a = addr & 0x1FFF_FFFF;
                self.cycles += bus.wait(a) as u64;
                bus.write32(self.id, a, v, self.cycles);
            }
            2 => self.cache.purge_line(addr),
            3 => self.cache.write_address_array(addr, v),
            6 => {
                let i = (addr & 0xFFF) as usize;
                self.cache.data[i..i + 4].copy_from_slice(&v.to_be_bytes());
            }
            7 => self.onchip_write(bus, addr, v, 4),
            _ => {}
        }
    }

    /// On-chip registers at FFFFFE00h-FFFFFFFFh. Byte access to FFFFFF00h and up, and longword
    /// access below it, are CPU address errors (Table 4.6).
    fn onchip_read(&mut self, addr: u32, size: u32) -> u32 {
        if addr < 0xFFFF_FE00 {
            return 0;
        }
        if (addr >= 0xFFFF_FF00 && size == 1) || (addr < 0xFFFF_FF00 && size == 4) {
            self.address_error = true;
            self.rejected = Some(Rejected { addr, size: size as u8, write: false, fetch: false });
            return 0;
        }
        if addr == 0xFFFF_FE92 {
            return self.cache.ccr as u32;
        }
        self.onchip_flush();
        let (v, stall) = self.onchip.read(addr, size, self.cycles);
        self.cycles += stall;
        v
    }

    fn onchip_write<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32, v: u32, size: u32) {
        if addr < 0xFFFF_FE00 {
            return;
        }
        if (addr >= 0xFFFF_FF00 && size == 1) || (addr < 0xFFFF_FF00 && size == 4) {
            self.address_error = true;
            self.rejected = Some(Rejected { addr, size: size as u8, write: true, fetch: false });
            return;
        }
        if addr == 0xFFFF_FE92 {
            self.cache.write_ccr(v as u8);
            return;
        }
        self.onchip_changed();
        self.cycles += self.onchip.write(addr, v, size, self.cycles);
        if self.onchip.dma_kick {
            self.run_dma(bus);
        }
    }

    /// Runs the auto-request DMA channels to completion (SH7604 §9). The transfers happen at
    /// once and their bus time is charged to this CPU; the channel's TE and DEI follow. External
    /// memory only (the DMAC cannot reach the cache, p301); a channel aimed at the on-chip area is
    /// stopped with an address error. Approximate timing: M8 revisits it if a title depends on it.
    fn run_dma<B: Sh2Bus>(&mut self, bus: &mut B) {
        self.onchip.dma_kick = false;
        for ch in 0..2 {
            let c = self.onchip.dma[ch];
            if c.chcr & 0x203 != 0x201 || self.onchip.dmaor & 7 != 1 {
                continue;
            }
            let ts = c.chcr >> 10 & 3;
            let unit = [1u32, 2, 4, 16][ts as usize];
            let step = |mode: u32, unit: u32| -> u32 {
                match mode {
                    1 => unit,
                    2 => unit.wrapping_neg(),
                    _ => 0,
                }
            };
            let (mut sar, mut dar) = (c.sar, c.dar);
            let mut tcr = if c.tcr == 0 { 0x100_0000 } else { c.tcr };
            bus.dmac(self.id, true);
            let (dm, sm) = (c.chcr >> 14 & 3, c.chcr >> 12 & 3);
            while tcr > 0 {
                if sar >> 29 >= 2 || dar >> 29 >= 2 {
                    self.onchip.dmaor |= 4; // AE
                    break;
                }
                let (s, d) = (sar & 0x1FFF_FFFF, dar & 0x1FFF_FFFF);
                let now = self.cycles;
                match ts {
                    0 => {
                        let v = bus.read8(self.id, s, now);
                        bus.write8(self.id, d, v, now);
                        if self.watch.is_some() {
                            self.watched_dma(s, 1, v as u32, false);
                            self.watched_dma(d, 1, v as u32, true);
                        }
                    }
                    1 => {
                        let v = bus.read16(self.id, s, now);
                        bus.write16(self.id, d, v, now);
                        if self.watch.is_some() {
                            self.watched_dma(s, 2, v as u32, false);
                            self.watched_dma(d, 2, v as u32, true);
                        }
                    }
                    2 => {
                        let v = bus.read32(self.id, s, now);
                        bus.write32(self.id, d, v, now);
                        if self.watch.is_some() {
                            self.watched_dma(s, 4, v, false);
                            self.watched_dma(d, 4, v, true);
                        }
                    }
                    _ => {
                        // 16 bytes: four longword reads then four writes; TCR counts longwords
                        let mut b = [0u32; 4];
                        for (i, x) in b.iter_mut().enumerate() {
                            *x = bus.read32(self.id, s + 4 * i as u32, now);
                        }
                        let writes = tcr.min(4);
                        for (i, x) in b.iter().take(writes as usize).enumerate() {
                            bus.write32(self.id, d + 4 * i as u32, *x, now);
                        }
                        if self.watch.is_some() {
                            for (i, x) in b.iter().enumerate() {
                                self.watched_dma(s + 4 * i as u32, 4, *x, false);
                            }
                            for (i, x) in b.iter().take(writes as usize).enumerate() {
                                self.watched_dma(d + 4 * i as u32, 4, *x, true);
                            }
                        }
                    }
                }
                self.cycles += 2 + bus.wait(s) as u64 + bus.wait(d) as u64;
                // the source of a 16-byte transfer always advances by 16 (p254)
                sar = sar.wrapping_add(if ts == 3 { 16 } else { step(sm, unit) });
                dar = dar.wrapping_add(step(dm, unit));
                tcr -= if ts == 3 { tcr.min(4) } else { 1 };
            }
            bus.dmac(self.id, false);
            let c = &mut self.onchip.dma[ch];
            c.sar = sar;
            c.dar = dar;
            c.tcr = tcr & 0xFF_FFFF;
            if tcr == 0 {
                c.chcr |= 2; // TE
            }
        }
    }

    // ---- exceptions --------------------------------------------------------------------------

    /// Pushes SR and `ret`, then jumps through VBR + 4 * `vec` (SH7604 §4.1.2, Fig 5.6).
    fn exception<B: Sh2Bus>(&mut self, bus: &mut B, vec: u32, ret: u32) {
        let sp = self.r[15].wrapping_sub(4);
        self.write32(bus, sp, self.sr);
        let sp = sp.wrapping_sub(4);
        self.write32(bus, sp, ret);
        self.r[15] = sp;
        // no further address errors are accepted during the sequence (§4.8)
        self.address_error = false;
        self.fetching_vector = true;
        bus.vector_fetch(self.id, true);
        self.pc = self.read32(bus, self.vbr.wrapping_add(vec * 4));
        bus.vector_fetch(self.id, false);
        self.fetching_vector = false;
        self.address_error = false;
        self.cycles += 8;
    }

    /// The highest-priority interrupt that SR's mask accepts: (level, vector). NMI is level 16
    /// and sets the mask to 15 (p89). IRL wins ties with on-chip modules (Table 4.1's order).
    fn pending_interrupt(&mut self) -> Option<(u32, u32)> {
        if self.nmi {
            return Some((16, vector::NMI));
        }
        let mask = self.imask();
        let mut best = None;
        if self.irl.0 as u32 > mask {
            best = Some((self.irl.0 as u32, self.irl.1 as u32));
        }
        if let Some((lvl, vec)) = self.onchip_pending()
            && lvl > mask
            && best.is_none_or(|(b, _)| lvl > b)
        {
            best = Some((lvl, vec));
        }
        best
    }

    /// The on-chip modules' highest request (`OnChip::pending`), or None at once while
    /// `onchip_quiet` says none can have arisen: then the time is noted for the lazy sync.
    #[inline]
    fn onchip_pending(&mut self) -> Option<(u32, u32)> {
        if !self.reference && self.cycles < self.onchip_quiet {
            self.onchip_lazy = Some(self.cycles);
            return None;
        }
        // `pending` syncs to now, at or past any noted time
        self.onchip_lazy = None;
        let p = self.onchip.pending(self.cycles);
        if p.is_none() && !self.reference {
            // the WDT's watchdog mode (WT/IT = 1, timer on): its overflow (a reset) is not
            // modelled in either engine, so nothing is hidden here; flagged where a debug run
            // meets it
            debug_assert!(self.onchip.wdt.wtcsr & 0x60 != 0x60, "WDT watchdog mode: its overflow is not modelled");
            self.onchip_quiet = self.onchip.next_event();
        }
        p
    }

    /// The FRT and the WDT synced to where the reference last synced them (`onchip_lazy`), before
    /// they are read.
    #[inline]
    pub fn onchip_flush(&mut self) {
        if let Some(t) = self.onchip_lazy.take() {
            self.onchip.sync_timers(t);
        }
    }

    /// The on-chip state changed: the shortcut is checked again at the next instruction.
    #[inline]
    fn onchip_changed(&mut self) {
        self.onchip_flush();
        self.onchip_quiet = 0;
    }

    /// The on-chip modules for a change from outside the CPU (the boot's settings): synced first,
    /// and the shortcut reset.
    pub fn onchip_mut(&mut self) -> &mut OnChip {
        self.onchip_changed();
        &mut self.onchip
    }

    /// An FRT input capture at `now` (MINIT/SINIT, `Saturn::events`).
    pub fn frt_capture(&mut self, now: u64) {
        self.onchip_changed();
        self.onchip.frt.capture(now);
    }

    /// After a state load: nothing noted, the shortcut reset.
    pub fn onchip_loaded(&mut self) {
        self.onchip_lazy = None;
        self.onchip_quiet = 0;
    }

    /// The time the next on-chip event (FRT, DIVU, WDT, DMAC) is due, for the scheduler.
    pub fn next_onchip_event(&mut self) -> u64 {
        self.onchip_flush();
        self.onchip.next_event()
    }

    /// Runs one instruction (with its delay slot, if a branch) or takes one exception.
    pub fn step<B: Sh2Bus>(&mut self, bus: &mut B) -> Step {
        // An input-capture interrupt the other CPU may still raise must not be missed: with ICIE
        // on, a CPU ahead of the other waits for it before every instruction.
        if self.yield_shared && self.onchip.frt.tier & 0x80 != 0 {
            return Step::Yield;
        }
        if !self.int_block
            && let Some((lvl, vec)) = self.pending_interrupt()
        {
            if lvl == 16 {
                self.nmi = false;
            } else if (lvl, vec) == (self.irl.0 as u32, self.irl.1 as u32) {
                self.irl_taken = true;
            }
            self.sleeping = false;
            let pc = self.pc;
            self.exception(bus, vec, pc);
            self.sr = (self.sr & !IMASK) | (lvl.min(15) << 4);
            return Step::Ran;
        }
        if self.sleeping {
            return Step::Sleeping;
        }
        self.int_block = false;
        let pc = self.pc;
        // judged before the fetch, which costs time and may fill the cache: a yielded step has
        // no effect at all
        if self.yield_shared
            && let Some(op) = self.peek(bus, pc)
            && (self.reference || exec::may_touch_shared(op))
            && self.touches_shared(op, pc, || self.peek(bus, pc.wrapping_add(2)).unwrap_or(0x0009))
        {
            return Step::Yield;
        }
        let op = self.fetch(bus, pc);
        if op & 0xFF00 == HLE_TRAP && pc < 0x0008_0000 {
            return Step::Hle(op as u8);
        }
        self.instructions += 1;
        self.cycles += 1;
        self.pc = pc.wrapping_add(2);
        self.execute(bus, op, pc);
        if self.address_error {
            self.address_error = false;
            let ret = self.pc;
            self.exception(bus, vector::CPU_ADDRESS_ERROR, ret);
        }
        Step::Ran
    }

    /// After the machine ran HLE service `nn`: return to PR, as the trampoline's `RTS` would.
    pub fn hle_return(&mut self) {
        self.pc = self.pr;
        self.cycles += 4;
    }

    /// Runs the instruction in the delay slot at `slot` for a branch to `target`. Branches
    /// and undefined codes there raise a slot illegal instruction exception, which saves the
    /// branch target (§4.5, Table 4.11).
    fn delay_slot<B: Sh2Bus>(&mut self, bus: &mut B, slot: u32, target: u32) {
        let op = self.fetch(bus, slot);
        self.instructions += 1;
        self.cycles += 1;
        if exec::changes_pc(op) || exec::is_illegal(op) {
            self.exception(bus, vector::SLOT_ILLEGAL, target);
            return;
        }
        // The branch completes after its slot: PC is the target while the slot runs (a
        // PC-relative slot instruction uses the target, below), and the slot cannot branch.
        self.slot_target = Some(target);
        self.pc = target;
        self.execute(bus, op, slot);
        self.slot_target = None;
    }

    /// The `PC` an instruction at `addr` computes with: its address + 4, or in a delay slot the
    /// branch destination + 2 (Programming Manual p.110, p.118: "the PC points to an address
    /// specified by (the starting address of the branch destination) + 2"; the worked example on
    /// p.111 agrees). Only PC-relative loads and MOVA read it in a slot (the rest cannot be
    /// there). CLEAN-ROOM "Choices on ambiguities".
    #[inline]
    fn pc_of(&self, addr: u32) -> u32 {
        match self.slot_target {
            Some(t) => t.wrapping_add(2),
            None => addr.wrapping_add(4),
        }
    }
}
