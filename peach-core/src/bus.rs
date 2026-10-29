//! The Saturn's memory map as the SH-2s see it below the cache (A28-A0). Sources: the SCU User's
//! Manual's address maps (Figs 1.3/1.5), the Overview Manual and the Dual CPU Guide (notes
//! `saturn-system.md` §1-2). Devices that later milestones model (SCU, VDP1, VDP2, SCSP, the CD
//! block) are plain memory and register files until then, so writes and reads round-trip.
//!
//! Wait states are approximate (no permitted document gives the bus timings); they are one table
//! here, to be measured against titles at M8.

use crate::cart::{self, Cart};
use crate::scu::{self, Scu};
use crate::sh2::Sh2Bus;
use crate::smpc::Smpc;
use crate::sound::Sound;
use crate::vdp1::Vdp1;
use crate::vdp2::{self, Vdp2};

pub const BIOS_SIZE: usize = 0x8_0000;
pub const WRAM_SIZE: usize = 0x10_0000;

/// One SH-2's FRT input capture, requested by the other CPU's write to MINIT or SINIT at `time`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capture {
    pub cpu: usize,
    pub time: u64,
}

pub struct Bus {
    pub bios: Box<[u8]>,
    pub wram_l: Box<[u8]>,
    pub wram_h: Box<[u8]>,
    /// The backup RAM window (64 KB; 32 KB of data on the odd bytes, by observation pending).
    pub backup: Box<[u8]>,
    pub smpc: Smpc,
    pub scu: Scu,
    pub vdp1: Vdp1,
    pub vdp2: Vdp2,
    /// The sound side: the SCSP, sound RAM and the 68000.
    pub sound: Sound,
    /// The A-bus cartridge slot (cart.rs).
    pub cart: Cart,
    /// The CD block window: what is not modelled yet is plain storage (`cdb`), the rest is the
    /// device (`cd`).
    pub cdb: Box<[u8]>,
    pub cd: crate::cdb::Cdb,
    /// The CD block window's trace, when on (cdb/mod.rs).
    pub cdb_trace: Option<Box<crate::cdb::Trace>>,
    /// The device-register summary (`io_trace`), on while Some.
    pub io_trace: Option<Box<crate::io_trace::IoTrace>>,
    /// Every SCU DMA start (level, mode, addresses, count), when on (diagnostics).
    pub dma_log: Option<Vec<String>>,
    /// FRT captures requested since the scheduler last looked.
    pub captures: Vec<Capture>,
    /// A device register was written since the scheduler last ran its events: what is due may
    /// have changed (`Saturn::events`). Set at every device write, never by memory.
    pub sched_dirty: bool,
    /// The events as they fire, (what, when), for the A/B check of the event schedule
    /// (`Saturn::event_log_on`); None: off.
    pub event_log: Option<Vec<(u32, u64)>>,
    /// A CPU touched something that ends its slice early (MINIT/SINIT, SMPC COMREG).
    pub sync_request: bool,
    /// Accesses to unmapped addresses, for diagnostics.
    pub unmapped: u64,
    /// Accesses (reads, writes) to the backup RAM window, for diagnostics: a title that reads
    /// it raw instead of through the backup library fixes its layout (HLE-BIOS.md "Backup RAM").
    /// Not saved.
    pub backup_accesses: [u64; 2],
    /// FRT input captures signalled to each CPU (SINIT to the master, MINIT to the slave), for
    /// diagnostics.
    pub init_writes: [u64; 2],
    /// Who drives the access now: a CPU, its DMAC, SCU DMA or the SCU DSP's DMA (diagnostics; the
    /// io trace books a DMA's accesses to it). Not saved.
    pub master: crate::io_trace::Master,
    /// Diagnostics, off when None: the SCU's DMA and DSP-DMA accesses of (start, length) (addresses
    /// without partition bits). The CPUs' and their DMACs' are in each `Sh2::watch`. Not saved.
    pub watch: Option<(u32, u32, Vec<BusWatched>)>,
}

/// An SCU DMA or SCU DSP DMA access in the bus watch's range (diagnostics).
#[derive(Clone, Copy, Debug)]
pub struct BusWatched {
    pub master: crate::io_trace::Master,
    pub write: bool,
    pub addr: u32,
    pub size: u8,
    pub value: u32,
    pub cycles: u64,
}

fn mem(n: usize) -> Box<[u8]> {
    vec![0u8; n].into_boxed_slice()
}

impl Default for Bus {
    fn default() -> Self {
        Bus {
            bios: mem(BIOS_SIZE),
            wram_l: mem(WRAM_SIZE),
            wram_h: mem(WRAM_SIZE),
            backup: mem(0x1_0000),
            smpc: Smpc::default(),
            scu: Scu::default(),
            vdp1: Vdp1::default(),
            vdp2: Vdp2::default(),
            sound: Sound::default(),
            cart: Cart::default(),
            cdb: mem(0x10_0000),
            cd: crate::cdb::Cdb::default(),
            cdb_trace: None,
            io_trace: None,
            dma_log: None,
            captures: Vec::new(),
            sched_dirty: true,
            event_log: None,
            sync_request: false,
            unmapped: 0,
            backup_accesses: [0; 2],
            init_writes: [0; 2],
            master: crate::io_trace::Master::Cpu,
            watch: None,
        }
    }
}

/// Where an address lands: a slice and the offset in it, or a device with side effects.
enum Target<'a> {
    Mem(&'a mut [u8], usize),
    Smpc(u32),
    Init(usize),
    Scu(u32),
    Vdp1(usize),
    Vdp2(usize),
    /// VDP2 VRAM or CRAM: writes are logged for the render worker.
    Vdp2Mem(vdp2::Mem, usize),
    /// An SCSP register (the offset from 25B00000h).
    Scsp(u32),
    /// The CD block window (cdb/mod.rs): plain storage for now, traced when asked.
    Cdb(usize),
    /// A-bus cartridge space with no cartridge: reads all ones.
    Open,
    /// The cartridge's ID word (cart.rs): its low byte is the ID.
    CartId(u8),
    None,
}

impl Bus {
    #[inline]
    fn target(&mut self, a: u32) -> Target<'_> {
        let a = a & 0x07FF_FFFF;
        match a >> 16 {
            0x000..=0x00F => Target::Mem(&mut self.bios, a as usize & (BIOS_SIZE - 1)),
            0x010 => Target::Smpc(a & 0x7F),
            0x018 => Target::Mem(&mut self.backup, a as usize & 0xFFFF),
            0x020..=0x02F => Target::Mem(&mut self.wram_l, a as usize & (WRAM_SIZE - 1)),
            0x100..=0x107 => Target::Init(1), // MINIT: signals the slave
            0x180..=0x187 => Target::Init(0), // SINIT: signals the master
            0x240..=0x27F => match self.cart.ram_offset(a) {
                Some(i) => Target::Mem(&mut self.cart.ram, i),
                None => Target::Open,
            },
            0x4FF => match self.cart.kind.id() {
                Some(id) if a | 3 == cart::ID_ADDR => Target::CartId(id),
                _ => Target::Open,
            },
            0x200..=0x57F => Target::Open,
            0x580..=0x58F => Target::Cdb(a as usize & 0xF_FFFF),
            // sound RAM (512 KB, mirrored) and the SCSP's registers (ST-077 Fig 4.1)
            0x5A0..=0x5AF => Target::Mem(&mut self.sound.side.scsp.ram, a as usize & (crate::scsp::RAM_SIZE - 1)),
            0x5B0..=0x5BF => Target::Scsp(a & 0xFFF),
            0x5C0..=0x5C7 => Target::Mem(&mut self.vdp1.vram, a as usize & 0x7_FFFF),
            // the CPU sees the framebuffer being drawn (p38)
            0x5C8..=0x5CF => Target::Mem(&mut self.vdp1.fb[self.vdp1.draw_fb], a as usize & 0x3_FFFF),
            0x5D0 => Target::Vdp1(a as usize & 0x1F),
            0x5E0..=0x5EF => Target::Vdp2Mem(vdp2::Mem::Vram, a as usize & 0x7_FFFF),
            0x5F0..=0x5F7 => Target::Vdp2Mem(vdp2::Mem::Cram, a as usize & 0xFFF),
            0x5F8 => Target::Vdp2(a as usize & 0x1FF),
            0x5FE => Target::Scu(a & 0xFF),
            // Work RAM-H; 06100000h-07FFFFFFh taken as its mirror (the map does not say)
            0x600..=0x7FF => Target::Mem(&mut self.wram_h, a as usize & (WRAM_SIZE - 1)),
            _ => Target::None,
        }
    }

    /// An SCU register read at `now`. The DSP is brought up to `now` first (it is slaved to
    /// whoever looks at it, docs/M1-SYNC.md).
    fn scu_read(&mut self, o: u32, now: u64) -> u32 {
        if matches!(o & 0xFC, 0x80 | 0x8C) {
            self.run_dsp(now);
        }
        self.scu.read(o)
    }

    fn scu_write(&mut self, o: u32, v: u32, size: u32, now: u64) {
        self.sched_dirty = true;
        if matches!(o & 0xFC, 0x80..=0x8C) {
            self.run_dsp(now);
        }
        let act = if size == 4 { self.scu.write(o, v) } else { self.scu.write_part(o, v, size) };
        match act {
            scu::Action::None => {}
            scu::Action::StartDma(l) => self.scu_dma_start(l, now),
        }
    }

    fn vdp1_write(&mut self, o: usize, v: u16, now: u64) {
        self.sched_dirty = true;
        if self.vdp1.write(o, v) {
            self.vdp1_start_draw(now);
        }
    }

    /// Starts a VDP1 drawing at `now`: drawn at once, its end is an event.
    pub fn vdp1_start_draw(&mut self, now: u64) {
        let cycles = self.vdp1.start_draw();
        self.vdp1.draw_ends = Some(now + cycles);
    }

    /// Notes a CD block window access in the trace, when it is on.
    #[inline]
    fn cdb_note(&mut self, cpu: usize, a: u32, width: u8, write: bool, v: u32, now: u64) {
        if let Some(t) = self.cdb_trace.as_mut() {
            t.note(cpu, a, width, write, v, now);
        }
    }

    fn init_write(&mut self, cpu: usize, now: u64) {
        self.sched_dirty = true;
        self.init_writes[cpu] += 1;
        self.captures.push(Capture { cpu, time: now });
        self.sync_request = true;
    }
}

#[inline]
fn rd<const N: usize>(m: &[u8], i: usize) -> [u8; N] {
    let mut b = [0u8; N];
    if i + N <= m.len() {
        b.copy_from_slice(&m[i..i + N]);
    }
    b
}

#[inline]
fn wr(m: &mut [u8], i: usize, v: &[u8]) {
    if i + v.len() <= m.len() {
        m[i..i + v.len()].copy_from_slice(v);
    }
}

impl Bus {
    fn read8_raw(&mut self, cpu: usize, a: u32, now: u64) -> u8 {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[0] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => m[i],
            Target::Cdb(i) => {
                let v = self.cdb[i];
                self.cdb_note(cpu, a, 1, false, v as u32, now);
                v
            }
            Target::Smpc(r) => {
                let v = self.smpc.read(r, now);
                if self.cdb_trace.as_ref().is_some_and(|t| t.smpc) {
                    self.cdb_note(cpu, a, 1, false, v as u32, now);
                }
                v
            }
            Target::Scu(o) => (self.scu_read(o, now) >> ((3 - (o & 3)) * 8)) as u8,
            Target::Vdp1(o) => (self.vdp1.read(o) >> ((1 - (o & 1)) * 8)) as u8,
            Target::Vdp2(o) => (self.vdp2.read(o, now) >> ((1 - (o & 1)) * 8)) as u8,
            Target::Vdp2Mem(m, i) => self.vdp2.mem(m)[i],
            Target::Scsp(o) => (self.sound.side.scsp.read(o) >> ((1 - (o & 1)) * 8)) as u8,
            Target::Open => 0xFF,
            Target::CartId(id) => {
                if a & 3 == 3 {
                    id
                } else {
                    0xFF
                }
            }
            Target::Init(_) => 0,
            Target::None => {
                self.unmapped += 1;
                0
            }
        }
    }

    fn read16_raw(&mut self, cpu: usize, a: u32, now: u64) -> u16 {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[0] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => u16::from_be_bytes(rd(m, i)),
            Target::Cdb(i) => {
                let v = self.cd.read16(a & 0x07FF_FFFF).unwrap_or_else(|| u16::from_be_bytes(rd(&self.cdb, i)));
                self.cdb_note(cpu, a, 2, false, v as u32, now);
                v
            }
            Target::Smpc(_) => u16::from_be_bytes([0, self.read8(cpu, a | 1, now)]),
            Target::Scu(o) => (self.scu_read(o, now) >> ((2 - (o & 2)) * 8)) as u16,
            Target::Vdp1(o) => self.vdp1.read(o),
            Target::Vdp2(o) => self.vdp2.read(o, now),
            Target::Vdp2Mem(m, i) => u16::from_be_bytes(rd(self.vdp2.mem(m), i)),
            Target::Scsp(o) => self.sound.side.scsp.read(o),
            Target::Open => 0xFFFF,
            Target::CartId(id) => {
                if a & 2 != 0 {
                    0xFF00 | id as u16
                } else {
                    0xFFFF
                }
            }
            Target::Init(_) => 0,
            Target::None => {
                self.unmapped += 1;
                0
            }
        }
    }

    fn read32_raw(&mut self, cpu: usize, a: u32, now: u64) -> u32 {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[0] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => u32::from_be_bytes(rd(m, i)),
            Target::Cdb(i) => {
                let v = self.cd.read32(a & 0x07FF_FFFF).unwrap_or_else(|| u32::from_be_bytes(rd(&self.cdb, i)));
                self.cdb_note(cpu, a, 4, false, v, now);
                v
            }
            Target::Smpc(_) => (self.read16(cpu, a, now) as u32) << 16 | self.read16(cpu, a + 2, now) as u32,
            Target::Scu(o) => self.scu_read(o, now),
            Target::Vdp1(o) => (self.vdp1.read(o) as u32) << 16 | self.vdp1.read(o + 2) as u32,
            Target::Vdp2(o) => (self.vdp2.read(o, now) as u32) << 16 | self.vdp2.read(o + 2, now) as u32,
            Target::Vdp2Mem(m, i) => u32::from_be_bytes(rd(self.vdp2.mem(m), i)),
            Target::Scsp(o) => {
                let s = &self.sound.side.scsp;
                (s.read(o) as u32) << 16 | s.read(o + 2) as u32
            }
            Target::Open => 0xFFFF_FFFF,
            Target::CartId(id) => 0xFFFF_FF00 | id as u32,
            Target::Init(_) => 0,
            Target::None => {
                self.unmapped += 1;
                0
            }
        }
    }

    fn write8_raw(&mut self, cpu: usize, a: u32, v: u8, now: u64) {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[1] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => {
                if a & 0x07FF_FFFF >= 0x0010_0000 {
                    m[i] = v;
                } // the BIOS ROM is read only
            }
            Target::Cdb(i) => {
                self.sched_dirty = true;
                self.cdb[i] = v;
                self.cdb_note(cpu, a, 1, true, v as u32, now);
            }
            Target::Smpc(r) => {
                self.sched_dirty = true;
                if self.cdb_trace.as_ref().is_some_and(|t| t.smpc) {
                    self.cdb_note(cpu, a, 1, true, v as u32, now);
                }
                if self.smpc.write(r, v, now) {
                    self.sync_request = true;
                }
            }
            Target::Init(cpu) => self.init_write(cpu, now),
            Target::Scu(o) => self.scu_write(o, v as u32, 1, now),
            Target::Vdp1(_) => {} // word access only (p23)
            Target::Vdp2(o) => {
                self.sched_dirty = true;
                // a byte write to a VDP2 register: merged with the other byte
                let old = self.vdp2.reg16(o);
                let v = if o & 1 == 0 { (old & 0xFF) | (v as u16) << 8 } else { (old & 0xFF00) | v as u16 };
                self.vdp2.write(o, v);
            }
            Target::Vdp2Mem(m, i) => self.vdp2.poke(m, i, &[v]),
            Target::Scsp(o) => {
                self.sched_dirty = true;
                let sh = (1 - (o & 1)) * 8;
                self.sound.side.scsp.write(o, (v as u16) << sh, 0xFF << sh);
            }
            Target::Open | Target::CartId(_) => {}
            Target::None => self.unmapped += 1,
        }
    }

    fn write16_raw(&mut self, cpu: usize, a: u32, v: u16, now: u64) {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[1] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => {
                if a & 0x07FF_FFFF >= 0x0010_0000 {
                    wr(m, i, &v.to_be_bytes());
                }
            }
            Target::Cdb(i) => {
                self.sched_dirty = true;
                if !self.cd.write16(a & 0x07FF_FFFF, v, now) {
                    wr(&mut self.cdb, i, &v.to_be_bytes());
                }
                self.cdb_note(cpu, a, 2, true, v as u32, now);
            }
            Target::Smpc(_) => self.write8(cpu, a | 1, v as u8, now),
            Target::Init(c) => self.init_write(c, now),
            Target::Scu(o) => self.scu_write(o, v as u32, 2, now),
            Target::Vdp1(o) => self.vdp1_write(o, v, now),
            Target::Vdp2(o) => {
                self.sched_dirty = true;
                self.vdp2.write(o, v);
            }
            Target::Vdp2Mem(m, i) => self.vdp2.poke(m, i, &v.to_be_bytes()),
            Target::Scsp(o) => {
                self.sched_dirty = true;
                self.sound.side.scsp.write(o, v, 0xFFFF);
            }
            Target::Open | Target::CartId(_) => {}
            Target::None => self.unmapped += 1,
        }
    }

    fn write32_raw(&mut self, cpu: usize, a: u32, v: u32, now: u64) {
        if a & 0x07FF_0000 == 0x0018_0000 {
            self.backup_accesses[1] += 1;
        }
        match self.target(a) {
            Target::Mem(m, i) => {
                if a & 0x07FF_FFFF >= 0x0010_0000 {
                    wr(m, i, &v.to_be_bytes());
                }
            }
            Target::Cdb(i) => {
                self.sched_dirty = true;
                wr(&mut self.cdb, i, &v.to_be_bytes());
                self.cdb_note(cpu, a, 4, true, v, now);
            }
            Target::Smpc(_) => {
                self.write16(cpu, a, (v >> 16) as u16, now);
                self.write16(cpu, a + 2, v as u16, now);
            }
            Target::Init(c) => self.init_write(c, now),
            Target::Scu(o) => self.scu_write(o, v, 4, now),
            Target::Vdp1(o) => {
                // long writes are not allowed (ST-210 No.03); taken as two words
                self.vdp1_write(o, (v >> 16) as u16, now);
                self.vdp1_write(o + 2, v as u16, now);
            }
            Target::Vdp2(o) => {
                self.sched_dirty = true;
                self.vdp2.write(o, (v >> 16) as u16);
                self.vdp2.write(o + 2, v as u16);
            }
            Target::Vdp2Mem(m, i) => self.vdp2.poke(m, i, &v.to_be_bytes()),
            Target::Scsp(o) => {
                self.sched_dirty = true;
                self.sound.side.scsp.write(o, (v >> 16) as u16, 0xFFFF);
                self.sound.side.scsp.write(o + 2, v as u16, 0xFFFF);
            }
            Target::Open | Target::CartId(_) => {}
            Target::None => self.unmapped += 1,
        }
    }

    /// Notes an access in the summary and, for the SCU's DMA masters, the bus watch, when on.
    #[inline]
    fn io_note(&mut self, cpu: usize, a: u32, width: u8, write: bool, v: u32, now: u64) {
        if let Some(t) = self.io_trace.as_mut() {
            t.note_by(cpu, self.master, a, width, write, v);
        }
        if let Some((start, len, log)) = self.watch.as_mut() {
            use crate::io_trace::Master;
            if matches!(self.master, Master::ScuDma | Master::ScuDsp) && (a & 0x07FF_FFFF).wrapping_sub(*start) < *len {
                log.push(BusWatched { master: self.master, write, addr: a, size: width, value: v, cycles: now });
            }
        }
    }
}

impl Sh2Bus for Bus {
    fn vector_fetch(&mut self, cpu: usize, on: bool) {
        if let Some(t) = self.io_trace.as_mut() {
            t.vector[cpu & 1] = on;
        }
    }
    fn dmac(&mut self, _cpu: usize, on: bool) {
        self.master = if on { crate::io_trace::Master::Dmac } else { crate::io_trace::Master::Cpu };
    }
    fn read8(&mut self, cpu: usize, a: u32, now: u64) -> u8 {
        let v = self.read8_raw(cpu, a, now);
        self.io_note(cpu, a, 1, false, v as u32, now);
        v
    }
    fn read16(&mut self, cpu: usize, a: u32, now: u64) -> u16 {
        let v = self.read16_raw(cpu, a, now);
        self.io_note(cpu, a, 2, false, v as u32, now);
        v
    }
    fn read32(&mut self, cpu: usize, a: u32, now: u64) -> u32 {
        let v = self.read32_raw(cpu, a, now);
        self.io_note(cpu, a, 4, false, v, now);
        v
    }
    fn write8(&mut self, cpu: usize, a: u32, v: u8, now: u64) {
        self.io_note(cpu, a, 1, true, v as u32, now);
        self.write8_raw(cpu, a, v, now)
    }
    fn write16(&mut self, cpu: usize, a: u32, v: u16, now: u64) {
        self.io_note(cpu, a, 2, true, v as u32, now);
        self.write16_raw(cpu, a, v, now)
    }
    fn write32(&mut self, cpu: usize, a: u32, v: u32, now: u64) {
        self.io_note(cpu, a, 4, true, v, now);
        self.write32_raw(cpu, a, v, now)
    }
    /// Approximate wait states per region (see the module note).
    #[inline]
    fn peek16(&mut self, a: u32) -> u16 {
        match self.target(a) {
            Target::Mem(m, i) => u16::from_be_bytes(rd(m, i)),
            Target::Vdp2Mem(m, i) => u16::from_be_bytes(rd(self.vdp2.mem(m), i)),
            Target::Cdb(i) => u16::from_be_bytes(rd(&self.cdb, i)),
            Target::Open => 0xFFFF,
            Target::CartId(id) => {
                if a & 2 != 0 {
                    0xFF00 | id as u16
                } else {
                    0xFFFF
                }
            }
            _ => 0,
        }
    }

    fn wait(&self, a: u32) -> u32 {
        match (a & 0x07FF_FFFF) >> 16 {
            0x600..=0x7FF => 1, // Work RAM-H (SDRAM)
            0x000..=0x00F => 2, // BIOS ROM
            0x020..=0x02F => 3, // Work RAM-L (DRAM)
            0x010 | 0x018 => 4, // SMPC, backup RAM
            0x200..=0x58F => 8, // A-bus
            0x5A0..=0x5FD => 6, // B-bus
            _ => 3,
        }
    }
}

// the BIOS image is fixed by construction
crate::fields!(Capture { cpu, time });
