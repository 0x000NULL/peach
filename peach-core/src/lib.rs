//! Peach: a from-scratch Sega Saturn emulator core (Fruit Basket No. 13).
//!
//! No BIOS, no CD block ROM and no SMPC ROM, ever: the boot and those firmwares are HLE'd
//! (`docs/HLE-BIOS.md`, `docs/CD-BLOCK.md`). The machine arrives milestone by milestone
//! (`peach-prompt.md`). The two SH-2s are scheduled as `docs/M1-SYNC.md` describes: one clock,
//! an exact reference schedule and a sliced one that must give the same results.

pub mod bios;
pub mod bup;
pub mod bus;
pub mod cart;
pub mod cdb;
pub mod disc;
pub mod io_trace;
pub mod m68k;
pub mod scsp;
pub mod scu;
pub mod sh2;
pub mod smpc;
pub mod sound;
pub mod state;
pub mod vdp1;
pub mod vdp2;

use bus::Bus;
use sh2::{Sh2, Step};

/// The picture the machine shows: width, height and RGBA8 rows, VDP2's last completed field
/// (black 320 x 224 until the first V-blank-in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

crate::fields!(Picture { width, height, rgba });

impl Picture {
    pub fn black(width: u32, height: u32) -> Picture {
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Picture { width, height, rgba }
    }
}

/// How the two SH-2s are interleaved (`docs/M1-SYNC.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    /// The reference: always step the CPU whose local time is lowest, one instruction at a time.
    Exact,
    /// The master runs a slice of this many cycles (cut short at sync points), then the slave
    /// catches up to it.
    Slices(u32),
}

impl Sync {
    /// The default, or `PEACH_SYNC=exact` / `PEACH_SYNC=<cycles>`.
    pub fn from_env() -> Sync {
        match std::env::var("PEACH_SYNC").as_deref() {
            Ok("exact") => Sync::Exact,
            Ok(n) => n.parse().map(Sync::Slices).unwrap_or(Sync::Slices(64)),
            Err(_) => Sync::Slices(64),
        }
    }
}

/// CPU clocks (SMPC p13): the 320 and 352 modes, NTSC and PAL.
pub const CLOCK_320_NTSC: u64 = 26_874_100;
pub const CLOCK_352_NTSC: u64 = 28_636_400;
pub const CLOCK_320_PAL: u64 = 26_687_500;
pub const CLOCK_352_PAL: u64 = 28_437_500;

/// The machine's TV standard: a PAL Saturn has the PAL clocks (SMPC p13), TVSTAT's PAL flag and
/// 313-line fields (`vdp2::LINES_PAL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tv {
    Ntsc,
    Pal,
}

impl Tv {
    /// For a disc's IP.BIN area symbols (ST-040): PAL only for a disc that lists E and none of J,
    /// T and U (a CHOICE, 2026-10-28; the disc can't say which machine it's in),
    /// unless `PEACH_REGION=pal` or `ntsc` says otherwise.
    pub fn for_areas(areas: &str) -> Tv {
        match std::env::var("PEACH_REGION").as_deref() {
            Ok("pal") => return Tv::Pal,
            Ok("ntsc") => return Tv::Ntsc,
            _ => {}
        }
        if areas.contains('E') && !areas.contains(['J', 'T', 'U']) { Tv::Pal } else { Tv::Ntsc }
    }
}

/// The TTY mailbox our test programs write (tests/roms/common/mrt.h).
pub const TTY_ADDR: u32 = 0x060F_F000;

/// Our test programs' mailbox, read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tty {
    pub status: u32,
    pub heartbeat: u32,
    pub text: String,
}

/// One instruction as it was about to run: its PC, and the CPU's registers then at a boundary.
#[derive(Clone, Debug)]
pub struct Insn {
    pub cpu: u8,
    pub time: u64,
    pub pc: u32,
    /// The opcode, only when `insn_opcodes` asked for it: our own programs only. A title's code
    /// is never decoded, so its traces carry PCs and register values alone (CLEAN-ROOM).
    pub op: Option<u16>,
    /// The registers, only at a trap or service boundary (a step in Peach's ROM, or the first
    /// step back out of it) or with `insn_opcodes`: a title's trace is never a register stream
    /// that could be stepped to reconstruct its instructions (CLEAN-ROOM, 2026-10-28).
    pub regs: Option<InsnRegs>,
}

/// The registers an [`Insn`] carries at a boundary.
#[derive(Clone, Debug)]
pub struct InsnRegs {
    pub r: [u32; 16],
    pub pr: u32,
    pub sr: u32,
}

/// Whether `pc` is in the BIOS ROM window (Peach's own image: its traps, trampolines and
/// dispatcher), any partition.
fn in_rom(pc: u32) -> bool {
    pc & 0x07FF_FFFF < 0x0010_0000
}

impl std::fmt::Display for Insn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:>12} {} {:08X} ", self.time, self.cpu, self.pc)?;
        match self.op {
            Some(op) => write!(f, "{op:04X}")?,
            None => write!(f, "----")?,
        }
        if let Some(g) = &self.regs {
            write!(f, " pr {:08X} sr {:03X} r", g.pr, g.sr)?;
            for x in g.r {
                write!(f, " {x:08X}")?;
            }
        }
        Ok(())
    }
}

pub struct Saturn {
    pub cpu: [Sh2; 2],
    pub bus: Bus,
    pub slave_on: bool,
    pub sync: Sync,
    ip: Option<disc::ip::IpHeader>,
    frame: u64,
    clock: u64,
    /// Where the current frame ends, in master cycles.
    frame_end: u64,
    /// The screen timing's next event: the H-blank-in of `line` (false) or the start of the
    /// line after it (true).
    line: u32,
    hblank_done: bool,
    /// CPUs parked on an exception nobody handled.
    halted: [bool; 2],
    /// HLE and diagnostic events, in order.
    pub log: Vec<String>,
    /// FNV-1a 64 over every step (CPU, PC, cycles) when enabled: the determinism check.
    pub trace: Option<u64>,
    /// The last `insn_limit` instructions run (diagnostics: what a title does at run time,
    /// docs/CD-BLOCK.md).
    pub insns: Option<std::collections::VecDeque<Insn>>,
    pub insn_limit: usize,
    /// Record each traced instruction's opcode (`Insn::op`): for our own programs only, never a
    /// title (CLEAN-ROOM: a title's code is not decoded). Off by default.
    pub insn_opcodes: bool,
    /// Per CPU: whether its last traced step was in the ROM window (its next step is then a
    /// boundary: a return from a trap or service, or a handler's entry).
    insn_was_rom: [bool; 2],
    /// The handlers set with SYS_SETSINT, by dispatcher index (`bios::dispatch_index`); 0 = none.
    int_handlers: [u32; 256],
    /// The semaphores of `bios::service::SEM_ACQUIRE`, a bit per number, shared by both CPUs.
    semaphores: [u32; 8],
    /// Per CPU: IMS just before its most recent `bios::service::SCU_MASK_SET` (u32::MAX: none).
    ims_before_set: [u32; 2],
    /// Per CPU: the SR interrupt mask at its most recent service call made below mask Fh
    /// (u32::MAX: none). Both for `bios::service::PRIORITY_CHANGE`'s return.
    sr_below_f: [u32; 2],
    /// Per CPU: the slot of its most recent BIOS service call, and the IMS its most recent
    /// `bios::service::SCU_MASK_SET` wrote (u32::MAX: none). The restore applies only right after
    /// such a call that wrote the R4 the priority change is given.
    last_service: [u32; 2],
    ims_set_to: [u32; 2],
    /// Log every BIOS service call, known ones too (diagnostics).
    pub log_services: bool,
    /// Entries into the ignored-interrupt trap per CPU and vector (index = vector - 40h): the
    /// first is logged; the counts show a storm (an interrupt that keeps coming back).
    pub ignored: [[u64; 64]; 2],
    /// Calls of SYS_SETSINT handlers through the dispatcher, per dispatcher index (master
    /// 0-7Fh, slave 80h-FFh), for diagnostics.
    pub dispatched: [u64; 256],
    /// The field VDP2 is drawing, a line at each visible line's H-blank-in, and the last field
    /// completed (shown from V-blank-in).
    drawing: Picture,
    shown: Picture,
    /// VDP2's render worker (`vdp2::worker`); None draws the lines on this thread.
    worker: Option<vdp2::worker::Worker>,
    /// The sound side's sample clock: sample `sound_n` ends at `sound_base + sound_n * clock /
    /// 44100` (rebased at a clock change).
    sound_base: u64,
    sound_n: u64,
    /// The SCSP's interrupt line to the SCU as last seen (it requests on the rising edge).
    sound_irq: bool,
    /// The earliest time anything in `events` is due (`next_due`); before it, and with no
    /// device written since (`Bus::sched_dirty`), `events` has nothing to do but the
    /// per-instruction work. Not saved: recomputed after a load (every frame starts dirty).
    next_due: u64,
    /// PEACH_EVENTS_EVERY=1: the full `events` after every instruction, as before the gate (the
    /// A/B check's reference, `events_check`).
    events_every: bool,
    /// PEACH_SH2_ENGINE=step: the scheduler steps one instruction at a time, as before `run_cpu`
    /// (the engine check's reference, `engine_check`).
    engine_step: bool,
    /// Steps per CPU (every `Sh2::step`, whatever it returned): the engine check's clock. Not
    /// saved.
    steps: [u64; 2],
    /// The engine check's record (`engine_check`); None when off.
    pub engine_log: Option<EngineLog>,
}

/// One CPU's registers and time, as the engine check compares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuPoint {
    pub cpu: u8,
    pub step: u64,
    pub pc: u32,
    pub sr: u32,
    pub r: [u32; 16],
    /// GBR, VBR, MACH, MACL, PR
    pub regs: [u32; 5],
    pub cycles: u64,
}

impl CpuPoint {
    fn of(c: usize, step: u64, s: &Sh2) -> CpuPoint {
        CpuPoint { cpu: c as u8, step, pc: s.pc, sr: s.sr, r: s.r, regs: [s.gbr, s.vbr, s.mach, s.macl, s.pr], cycles: s.cycles }
    }
}

/// The engine check's record (`Saturn::engine_check`): the fast engine notes a CPU's point at the
/// end of every run; the reference notes its own at the same steps (`want`, per CPU, in order).
#[derive(Default)]
pub struct EngineLog {
    pub points: Vec<CpuPoint>,
    pub want: [std::collections::VecDeque<u64>; 2],
}

impl EngineLog {
    #[inline]
    fn after_step(&mut self, c: usize, step: u64, s: &Sh2) {
        if self.want[c].front() == Some(&step) {
            self.want[c].pop_front();
            self.points.push(CpuPoint::of(c, step, s));
        }
    }
}

impl Saturn {
    fn new() -> Saturn {
        let mut bus = Bus { bios: bios::image(), ..Default::default() };
        // the worker by default; PEACH_VDP2_WORKER=0 draws on the emulation thread (the same
        // pictures: vdp2::worker)
        let worker = (std::env::var("PEACH_VDP2_WORKER").as_deref() != Ok("0")).then(vdp2::worker::Worker::new);
        if worker.is_some() {
            bus.vdp2.log = Some(Vec::new());
        }
        let clock = CLOCK_320_NTSC;
        let mut s = Saturn {
            cpu: [Sh2::new(0), Sh2::new(1)],
            bus,
            slave_on: false,
            sync: Sync::from_env(),
            ip: None,
            frame: 0,
            clock,
            frame_end: vdp2::LINES_NTSC as u64 * vdp2::LINE_CYCLES_320,
            line: 0,
            hblank_done: false,
            halted: [false; 2],
            log: Vec::new(),
            trace: None,
            insns: None,
            insn_was_rom: [false; 2],
            insn_limit: 0,
            insn_opcodes: false,
            log_services: false,
            ignored: [[0; 64]; 2],
            dispatched: [0; 256],
            int_handlers: [0; 256],
            semaphores: [0; 8],
            ims_before_set: [u32::MAX; 2],
            sr_below_f: [u32::MAX; 2],
            last_service: [u32::MAX; 2],
            ims_set_to: [u32::MAX; 2],
            drawing: Picture::black(320, 224),
            shown: Picture::black(320, 224),
            worker,
            sound_base: 0,
            sound_n: 0,
            sound_irq: false,
            next_due: 0,
            events_every: std::env::var("PEACH_EVENTS_EVERY").as_deref() == Ok("1"),
            engine_step: false,
            steps: [0; 2],
            engine_log: None,
        };
        // PEACH_SH2_ENGINE=step: the reference engine, every fast-path shortcut off
        if std::env::var("PEACH_SH2_ENGINE").as_deref() == Ok("step") {
            s.engine_check(true, false);
        }
        s
    }

    /// The engine check: `step` runs the reference (one instruction per scheduler turn); `log`
    /// keeps the record (`EngineLog`).
    pub fn engine_check(&mut self, step: bool, log: bool) {
        self.engine_step = step;
        for c in &mut self.cpu {
            c.reference = step;
        }
        self.engine_log = log.then(EngineLog::default);
    }

    /// Whether the fast engine (`run_cpu`) runs: not with a per-step diagnostic on or the
    /// reference engine chosen.
    fn fast_engine(&self) -> bool {
        !self.engine_step
            && self.trace.is_none()
            && self.bus.cdb_trace.is_none()
            && self.bus.io_trace.is_none()
            && !(self.insns.is_some() && self.insn_limit > 0)
            && self.cpu.iter().all(|c| c.watch.is_none())
    }

    /// The fast engine (M6): CPU `c` runs until its time reaches `target` or a step yields,
    /// exactly as the scheduler's loop would run it a step at a time (`step_cpu`, then
    /// `events`), less the per-step work that provably does nothing: the diagnostics (off, by
    /// `fast_engine`), and the call to `events` when its gate would return at once (the same test:
    /// the earlier CPU's time short of `next_due`, nothing dirty, no capture). A step that writes a device or
    /// queues an FRT capture (`Bus::sched_dirty`, `Bus::captures`) gets its full pass after it and
    /// before the next instruction, as before. The SCU's level is copied to the master after every
    /// step either way, as `events` does.
    fn run_cpu(&mut self, c: usize, target: u64) -> Step {
        loop {
            self.cpu[c].yield_shared = c == 0 && self.slave_on && self.cpu[1].cycles < self.cpu[0].cycles;
            let r = if self.halted[c] {
                self.step_cpu(c, target)
            } else {
                let r = self.cpu[c].step(&mut self.bus);
                self.after_step(c, r, target)
            };
            if r == Step::Yield {
                return r;
            }
            if self.cpu[c].cycles >= target
                && let Some(log) = self.engine_log.as_mut()
            {
                // the engine check: a run exit (before the pass, as the reference notes it)
                log.points.push(CpuPoint::of(c, self.steps[c], &self.cpu[c]));
            }
            // the gate in `events`, with its other conditions inline
            if self.now() >= self.next_due || self.bus.sched_dirty || !self.bus.captures.is_empty() || self.events_every {
                self.events();
            } else {
                self.cpu[0].irl = self.bus.scu.irl;
            }
            if self.cpu[c].cycles >= target {
                return r;
            }
        }
    }

    /// The event schedule's A/B check: `every` runs the full `events` after every instruction
    /// (the reference); `log` records each event as it fires (`Bus::event_log`).
    pub fn events_check(&mut self, every: bool, log: bool) {
        self.events_every = every;
        self.bus.event_log = log.then(Vec::new);
    }

    /// A machine with the disc in the tray, booted through the HLE BIOS: the disc's IP.BIN and
    /// first-read file are loaded and the master enters the IP code.
    pub fn with_disc(disc: disc::Disc) -> Result<Saturn, disc::DiscError> {
        Saturn::with_disc_tv(disc, None)
    }

    /// `with_disc` in the machine `tv`, or the one the disc's areas pick (`Tv::for_areas`).
    pub fn with_disc_tv(mut disc: disc::Disc, tv: Option<Tv>) -> Result<Saturn, disc::DiscError> {
        let ip = disc::ip::read_header(&mut disc)?;
        let mut s = Saturn::new();
        s.set_tv(tv.unwrap_or_else(|| Tv::for_areas(&ip.areas)));
        s.bus.cart = cart::Cart::new(cart::CartKind::for_peripherals(&ip.peripherals));
        s.bus.cd = cdb::Cdb::with_disc(disc, s.clock);
        s.ip = Some(ip);
        s.boot_master()?;
        Ok(s)
    }

    /// Makes this a `tv` machine, at power-on (time 0, before the first field).
    fn set_tv(&mut self, tv: Tv) {
        let pal = tv == Tv::Pal;
        self.bus.vdp2.pal = pal;
        self.clock = if pal { CLOCK_320_PAL } else { CLOCK_320_NTSC };
        self.bus.cd.clock = self.clock;
        self.frame_end = self.bus.vdp2.field_start + self.bus.vdp2.field_cycles();
    }

    /// The machine's TV standard.
    pub fn tv(&self) -> Tv {
        if self.bus.vdp2.pal { Tv::Pal } else { Tv::Ntsc }
    }

    /// A machine with no disc (the tray empty): the master parks in Peach's BIOS.
    pub fn empty() -> Saturn {
        let mut s = Saturn::new();
        s.cpu[0].power_on(&mut s.bus);
        s
    }

    /// Puts `kind` in the cartridge slot (an empty RAM cart), replacing the one the disc chose.
    /// Made before the first frame, as plugging a cart in on hardware is made with the power off.
    pub fn set_cart(&mut self, kind: cart::CartKind) {
        self.bus.cart = cart::Cart::new(kind);
    }

    /// The disc's IP.BIN header, if a disc is in.
    pub fn ip(&self) -> Option<&disc::ip::IpHeader> {
        self.ip.as_ref()
    }

    pub fn disc_mut(&mut self) -> Option<&mut disc::Disc> {
        self.bus.cd.disc.as_mut()
    }

    /// Opens the tray by hand: the disc comes out, the drive reports <OPEN> and raises DCHG
    /// (`Cdb::open_tray`, docs/CD-BLOCK.md "The tray").
    pub fn open_tray(&mut self) -> Option<disc::Disc> {
        self.bus.cd.open_tray()
    }

    /// Closes the tray by hand on `disc` (or on nothing): the drive reads its TOC and pauses, and
    /// [`Saturn::ip`] becomes the new disc's header (an empty tray keeps the last one, so a state's
    /// identity stays the game's). The cartridge stays (chosen at power-on). Which discs may go
    /// in is the caller's rule (the apps': docs/ffi-v1.8.md rule (g)).
    pub fn close_tray(&mut self, mut disc: Option<disc::Disc>) {
        if let Some(h) = disc.as_mut().and_then(|d| disc::ip::read_header(d).ok()) {
            self.ip = Some(h);
        }
        let now = self.now();
        self.bus.cd.close_tray(disc, now);
    }

    /// The HLE boot of the master (ST-079B's flow, ST-040's IP): load the IP and the first-read
    /// file, set the state the boot leaves, enter the IP code. The security and area checks are
    /// not made: Peach plays the disc in its own region (`docs/HLE-BIOS.md`).
    fn boot_master(&mut self) -> Result<(), disc::DiscError> {
        let (ip_bytes, first, header) = {
            let disc = self.bus.cd.disc.as_mut().expect("boot needs a disc");
            let header = self.ip.clone().expect("header read");
            let ip_bytes = disc::ip::read_ip(disc, &header)?;
            let first = first_read_file(disc)?;
            (ip_bytes, first, header)
        };
        let wram = &mut self.bus.wram_h;
        let at = (bios::IP_ADDR & 0xF_FFFF) as usize;
        wram[at..at + ip_bytes.len()].copy_from_slice(&ip_bytes);
        if header.first_read_addr != 0 {
            let a = (header.first_read_addr & 0xF_FFFF) as usize;
            let n = first.len().min(wram.len() - a);
            wram[a..a + n].copy_from_slice(&first[..n]);
        }
        bios::fill_vectors(&mut self.bus, bios::MASTER_VBR);
        bios::fill_vectors(&mut self.bus, bios::SLAVE_VBR);
        bios::fill_services(&mut self.bus);
        let m = &mut self.cpu[0];
        m.power_on(&mut self.bus);
        m.vbr = bios::MASTER_VBR;
        m.r[15] = if header.master_stack != 0 { header.master_stack } else { bios::MASTER_SP_DEFAULT };
        m.sr = sh2::IMASK;
        m.pc = if bios::FIRST_READ_ENTRY.contains(&header.product.as_str()) && header.first_read_addr != 0 {
            self.log.push(format!("boot: first-read fallback, entering {:08X}", header.first_read_addr));
            header.first_read_addr
        } else {
            bios::IP_ENTRY
        };
        // the boot enables the FRT input capture on the master too (ST-202 p10); the other
        // on-chip vectors as observed (bios::boot_vectors)
        bios::boot_vectors(m.onchip_mut());
        // SCU RSEL = 1: the boot ROM sets the SDRAM size (ST-210 No.34)
        self.bus.scu.rsel = 1;
        // NBG0/NBG1 coordinate increments 1.0 (ZMXIN/ZMYIN): their power-on 0 shows one
        // coordinate across the screen (ST-058 p.127); what the boot ROM leaves is not
        // documented (CLEAN-ROOM "Choices on ambiguities")
        for r in [0x78, 0x7C, 0x88, 0x8C] {
            self.bus.vdp2.write(r, 1);
        }
        self.bus.smpc.area = area_code(&header.areas);
        self.log.push(format!(
            "boot: {} {} loaded, IP {:#x} bytes, first read {:#x} bytes at {:08X}",
            header.product,
            header.version,
            ip_bytes.len(),
            first.len(),
            header.first_read_addr
        ));
        Ok(())
    }

    /// The slave's boot (ST-202 p8): VBR 06000400h, SP 06001000h (or the IP's STACK-S), only the
    /// FRT input capture enabled (vector 64h, level 1), then its entry: the long in
    /// `bios::SLAVE_ENTRY_SLOT` when a title set one (observed), else the function registered
    /// with SYS_SETSINT(164h), which is the slave's vector 64h, else Peach's idle loop. Entered
    /// directly, not through an interrupt (CLEAN-ROOM "Choices on ambiguities").
    fn boot_slave(&mut self) {
        let sp = self.ip.as_ref().map_or(0, |h| h.slave_stack);
        let entry_at = ((bios::SLAVE_VBR + bios::FRT_IC_VECTOR * 4) & 0xF_FFFF) as usize;
        let entry = match self.int_handlers[bios::dispatch_index(0x100 | bios::FRT_IC_VECTOR)] {
            // set with SYS_SETSINT (ST-202 §4.3)
            0 => u32::from_be_bytes(self.bus.wram_h[entry_at..entry_at + 4].try_into().unwrap()),
            f => f,
        };
        // the entry a title set in the slave-entry slot comes first (bios::SLAVE_ENTRY_SLOT); its
        // own trampoline there means none was set
        let entry = match self.read_long(bios::SLAVE_ENTRY_SLOT) {
            e if e == 0 || e == bios::service_trampoline(bios::SLAVE_ENTRY_SLOT) => entry,
            e => e,
        };
        let s = &mut self.cpu[1];
        s.vbr = bios::SLAVE_VBR;
        s.r[15] = if sp != 0 { sp } else { bios::SLAVE_SP };
        let o = s.onchip_mut();
        o.iprb = 0x0100;
        bios::boot_vectors(o);
        o.frt.tier = 0x81;
        s.sr = 0;
        // no entry set yet: idle until one is (bios::SLAVE_IDLE)
        s.pc = if bios::is_default_vector(entry) || entry == 0 { bios::SLAVE_IDLE } else { entry };
        self.log.push(format!("slave: boot, entry {entry:08X}"));
    }

    /// Runs one HLE trap on CPU `c`.
    fn hle(&mut self, c: usize, n: u8) {
        match n {
            bios::trap::BOOT if c == 1 => self.boot_slave(),
            bios::trap::BOOT => {
                if self.bus.cd.disc.is_some() {
                    let _ = self.boot_master();
                } else {
                    self.halted[0] = true;
                }
            }
            bios::trap::SERVICE => self.service(c),
            bios::trap::DISPATCH => self.dispatch(c),
            bios::trap::DISPATCH_RETURN => self.dispatch_return(c),
            bios::trap::ROM_ENTRY => {
                let slot = bios::rom_entry_slot(self.cpu[c].pc);
                let cpu = &self.cpu[c];
                self.log.push(format!(
                    "cpu {c}: BIOS ROM entry {:08X} (r4 {:08X} r5 {:08X} r6 {:08X} r7 {:08X}) from {:08X}",
                    slot, cpu.r[4], cpu.r[5], cpu.r[6], cpu.r[7], cpu.pr
                ));
                self.cpu[c].r[0] = 0;
            }
            bios::trap::IGNORED => {
                let v = bios::ignored_vector(self.cpu[c].pc);
                let n = &mut self.ignored[c][(v - bios::FIRST_INTERRUPT_VECTOR) as usize];
                *n += 1;
                if *n == 1 {
                    self.log.push(format!("cpu {c}: interrupt vector {v:02X}h has no handler: ignored (logged once)"));
                }
                // RTE: the stacked PC and SR
                let cpu = &mut self.cpu[c];
                let sp = cpu.r[15];
                cpu.pc = cpu.read32(&mut self.bus, sp);
                cpu.sr = cpu.read32(&mut self.bus, sp.wrapping_add(4)) & sh2::SR_MASK;
                cpu.r[15] = sp.wrapping_add(8);
            }
            bios::trap::INTERRUPT_STUB => {
                // called as a function (through the dispatcher, or directly): returns to PR like
                // the services
                let v = bios::stub_vector(self.cpu[c].pc);
                let n = &mut self.ignored[c][(v - bios::FIRST_INTERRUPT_VECTOR) as usize];
                *n += 1;
                if *n == 1 {
                    self.log.push(format!("cpu {c}: interrupt vector {v:02X}h has no handler: its stub returned (logged once)"));
                }
            }
            bios::trap::BUP => {
                let offset = bup::entry_offset(self.cpu[c].pc);
                let cpu = &self.cpu[c];
                self.log.push(format!(
                    "cpu {c}: BUP entry +{offset:02X}h (r4 {:08X} r5 {:08X} r6 {:08X} r7 {:08X}) from {:08X} at frame {}",
                    cpu.r[4], cpu.r[5], cpu.r[6], cpu.r[7], cpu.pr, self.frame
                ));
                // EXPERIMENT (diagnostics only, off by default): PEACH_BUP_DUMP=1 logs 32 bytes at
                // R5, R6 and R7; PEACH_BUP_RET_<offset> = a result for one entry, to observe what
                // the title does with it (bup.rs: results are learned this way, never guessed)
                if std::env::var_os("PEACH_BUP_DUMP").is_some() {
                    for i in 5..8 {
                        let a = self.cpu[c].r[i];
                        let words: Vec<String> = (0..8).map(|k| format!("{:08X}", self.read_long(a.wrapping_add(4 * k)))).collect();
                        self.log.push(format!("cpu {c}:   r{i} @{a:08X}: {}", words.join(" ")));
                    }
                }
                let result = self.bup_file(c, offset);
                // EXPERIMENT (diagnostics only, off by default): PEACH_BUP_FILL_<offset>=<off>:<long>,...
                // writes longs at R6 + off after the entry, to vary what it leaves in the caller's
                // buffer and watch what the caller does (learning an entry, bup.rs)
                if let Ok(spec) = std::env::var(format!("PEACH_BUP_FILL_{offset:02X}")) {
                    let r6 = self.cpu[c].r[6];
                    for (o, v) in spec.split(',').filter_map(|p| p.split_once(':')) {
                        if let (Ok(o), Ok(v)) = (u32::from_str_radix(o, 16), u32::from_str_radix(v, 16)) {
                            self.cpu[c].write32(&mut self.bus, r6.wrapping_add(o), v);
                        }
                    }
                }
                self.cpu[c].r[0] = std::env::var(format!("PEACH_BUP_RET_{offset:02X}"))
                    .ok()
                    .and_then(|v| u32::from_str_radix(&v, 16).ok())
                    .unwrap_or(result);
            }
            _ => {
                let sp = self.cpu[c].r[15];
                let ret = self.read_long(sp);
                let sr = self.read_long(sp.wrapping_add(4));
                let vector = match bios::unhandled_vector(self.cpu[c].pc) {
                    Some(v) => format!("vector {v:02X}h"),
                    None => "no vector".to_string(),
                };
                self.log.push(format!("cpu {c}: unhandled exception, {vector}, return PC {ret:08X}, SR {sr:08X}"));
                // a CPU address error: the access it rejected
                if bios::unhandled_vector(self.cpu[c].pc) == Some(sh2::vector::CPU_ADDRESS_ERROR)
                    && let Some(r) = self.cpu[c].rejected
                {
                    let kind = if r.fetch { "fetch" } else if r.write { "write" } else { "read" };
                    self.log.push(format!("cpu {c}:   address error: {kind} of {} bytes at {:08X}", r.size, r.addr));
                }
                // vector 0 is no exception: an on-chip source whose vector register holds 0
                if bios::unhandled_vector(self.cpu[c].pc) == Some(0) {
                    let sources = self.cpu[c].onchip.describe_sources();
                    self.log.push(format!("cpu {c}:   on-chip at vector 0: {sources}"));
                }
                self.halted[c] = true;
                // the instruction trace keeps what led here (an idle CPU would push it out)
                self.insn_limit = 0;
            }
        }
    }

    /// The backup library's entries as observed (`bup::READ`, `bup::WRITE`, `bup::SPACE`; R4 =
    /// 0, the internal RAM), against the files kept in the backup window's data bytes. Memory
    /// goes through CPU `c`, as the library's own code would. Other entries answer 0.
    fn bup_file(&mut self, c: usize, offset: u32) -> u32 {
        let [r4, r5, r6] = [4, 5, 6].map(|i| self.cpu[c].r[i]);
        if r4 != 0 {
            return 0;
        }
        if offset == bup::SPACE {
            let data: Vec<u8> = self.bus.backup.iter().skip(1).step_by(2).copied().collect();
            let free = bup::free_bytes(&data) as u32;
            let blocks = bup::free_blocks(&data) as u32;
            self.cpu[c].write32(&mut self.bus, r6 + bup::FREE_BYTES_AT, free);
            self.cpu[c].write32(&mut self.bus, r6 + bup::FREE_BLOCKS_AT, blocks);
            self.cpu[c].write32(&mut self.bus, r6 + bup::FREE_BLOCKS_10_AT, blocks);
            self.log.push(format!("cpu {c}:   BUP space: {free:X}h bytes free, {blocks:X}h blocks"));
            return 0;
        }
        if offset != bup::READ && offset != bup::WRITE {
            return 0;
        }
        let name: Vec<u8> = (0..bup::NAME_LEN as u32).map(|i| self.cpu[c].read8(&mut self.bus, r5 + i)).collect();
        let key = bup::name_key(&name);
        let mut data: Vec<u8> = self.bus.backup.iter().skip(1).step_by(2).copied().collect();
        let result = if offset == bup::READ {
            match bup::read_file(&data, &key) {
                Some(file) => {
                    for (i, b) in file.iter().enumerate() {
                        self.cpu[c].write8(&mut self.bus, r6 + i as u32, *b);
                    }
                    0
                }
                None => bup::NOT_FOUND,
            }
        } else {
            let size = (self.cpu[c].read32(&mut self.bus, r5 + bup::SIZE_AT) as usize).min(data.len());
            let file: Vec<u8> = (0..size as u32).map(|i| self.cpu[c].read8(&mut self.bus, r6 + i)).collect();
            if bup::write_file(&mut data, &key, &file) {
                for (w, d) in self.bus.backup.iter_mut().skip(1).step_by(2).zip(&data) {
                    *w = *d;
                }
                0
            } else {
                bup::NO_ROOM
            }
        };
        let shown = String::from_utf8_lossy(&key).trim_end_matches('\0').to_string();
        let op = if offset == bup::READ { "read" } else { "write" };
        self.log.push(format!("cpu {c}:   BUP file {shown:?}: {op}, result {result}"));
        result
    }

    /// A synthetic call of the backup table's entry `offset` (`bup::READ`, `bup::WRITE`,
    /// `bup::SPACE`) on the master with R4-R6 as given, as a title's call reaches it: for tests of
    /// the backup RAM's round trip (docs/ffi-v1.8.md), never used by the machine itself.
    #[doc(hidden)]
    pub fn bup_call(&mut self, offset: u32, r4: u32, r5: u32, r6: u32) -> u32 {
        self.cpu[0].r[4] = r4;
        self.cpu[0].r[5] = r5;
        self.cpu[0].r[6] = r6;
        self.bup_file(0, offset)
    }

    /// A BIOS service call (`bios::service`), with the arguments in R4-R7 and the result in R0.
    fn service(&mut self, c: usize) {
        let slot = bios::service_slot(self.cpu[c].pc);
        let [r4, r5, r6, r7] = [4, 5, 6, 7].map(|i| self.cpu[c].r[i]);
        if self.log_services {
            self.log.push(format!("cpu {c}: service {slot:08X} r4 {r4:08X} r5 {r5:08X} from {:08X}", self.cpu[c].pr));
        }
        let mask = (self.cpu[c].sr >> 4) & 0xF;
        if mask < 0xF {
            self.sr_below_f[c] = mask;
        }
        let mut result = 0;
        match slot {
            bios::service::PRIORITY_CHANGE => {
                self.log.push(format!("cpu {c}: priority change 0600026C (r4 {r4:08X} r5 {r5:08X}) from {:08X}", self.cpu[c].pr));
                // only right after the caller's own SCU_MASK_SET of this R4 (the
                // narrowing, 2026-10-28); otherwise it returns as the caller left it
                if self.last_service[c] == bios::service::SCU_MASK_SET && self.ims_set_to[c] == r4 {
                    if self.ims_before_set[c] != u32::MAX {
                        self.bus.scu.write(0xA0, self.ims_before_set[c]);
                        self.cpu[0].irl = self.bus.scu.irl;
                    }
                    if self.sr_below_f[c] != u32::MAX {
                        self.cpu[c].sr = (self.cpu[c].sr & !0xF0) | self.sr_below_f[c] << 4;
                    }
                    self.log.push(format!("cpu {c}:   priority change restores IMS {:X} and the SR mask {:X}", self.ims_before_set[c], self.sr_below_f[c]));
                }
            }
            bios::service::SEM_ACQUIRE => {
                let (w, bit) = ((r4 as usize & 0xFF) / 32, 1 << (r4 & 31));
                result = (self.semaphores[w] & bit == 0) as u32;
                self.semaphores[w] |= bit;
            }
            bios::service::SEM_RELEASE => {
                self.semaphores[(r4 as usize & 0xFF) / 32] &= !(1 << (r4 & 31));
            }
            bios::service::SINT_REFERENCE => {
                let vbr = if r4 & 0x100 != 0 { bios::SLAVE_VBR } else { bios::MASTER_VBR };
                result = match self.int_handlers[bios::dispatch_index(r4)] {
                    0 => self.read_long(vbr + (r4 & 0x7F) * 4),
                    f => f,
                };
                // an interrupt with no function: its callable stub, not the RTE-style trap
                // the vector holds (bios::INTERRUPT_STUB_ROM, an observed contract)
                let n = r4 & 0x7F;
                if (bios::FIRST_INTERRUPT_VECTOR..0x80).contains(&n) && result == bios::default_vector(n) {
                    result = bios::interrupt_stub(n);
                }
            }
            bios::service::SYS_SETSINT => {
                let vbr = if r4 & 0x100 != 0 { bios::SLAVE_VBR } else { bios::MASTER_VBR };
                let i = bios::dispatch_index(r4);
                self.int_handlers[i] = r5;
                let entry = if r5 == 0 { bios::default_vector(r4 & 0x7F) } else { bios::DISPATCH_ROM + 2 * i as u32 };
                let a = (vbr + (r4 & 0x7F) * 4) as usize & 0xF_FFFF;
                self.bus.wram_h[a..a + 4].copy_from_slice(&entry.to_be_bytes());
            }
            bios::service::CPU_VECTOR_SET => {
                let vbr = if r4 & 0x100 != 0 { bios::SLAVE_VBR } else { bios::MASTER_VBR };
                let a = (vbr + (r4 & 0xFF) * 4) as usize & 0xF_FFFF;
                let n = r4 & 0xFF;
                let f = if r5 != 0 {
                    r5
                } else if (bios::FIRST_INTERRUPT_VECTOR..0x80).contains(&n) && self.int_handlers[bios::dispatch_index(r4)] != 0 {
                    // an SCU vector restored to the BIOS's own entry: its dispatcher, which runs
                    // the function SYS_SETSINT set (bios::service::CPU_VECTOR_SET)
                    bios::DISPATCH_ROM + 2 * bios::dispatch_index(r4) as u32
                } else {
                    bios::default_vector(n)
                };
                self.bus.wram_h[a..a + 4].copy_from_slice(&f.to_be_bytes());
            }
            bios::service::SCU_MASK_SET | bios::service::SCU_MASK_CHANGE => {
                if slot == bios::service::SCU_MASK_SET {
                    self.ims_before_set[c] = self.bus.scu.ims;
                    self.ims_set_to[c] = r4;
                }
                let ims = if slot == bios::service::SCU_MASK_SET { r4 } else { (self.bus.scu.ims & r4) | r5 };
                self.bus.scu.write(0xA0, ims);
                self.cpu[0].irl = self.bus.scu.irl;
            }
            _ => {
                self.log.push(format!(
                    "cpu {c}: unknown BIOS service {slot:08X} (r4 {r4:08X} r5 {r5:08X} r6 {r6:08X} r7 {r7:08X}) from {:08X}",
                    self.cpu[c].pr
                ));
                // the backup library's start: device 0 (the internal backup RAM) present
                // (bup::DEVICE_PRESENT); the rest of the call is still unknown
                if slot == bup::INIT {
                    self.cpu[c].write16(&mut self.bus, r6, bup::DEVICE_PRESENT);
                }
                // EXPERIMENT (diagnostics only, off by default): PEACH_SERVICE_DUMP=1 logs 32
                // bytes at R4-R7 of an unknown service, to see what a title hands it
                if std::env::var_os("PEACH_SERVICE_DUMP").is_some() {
                    for (i, a) in [(4, r4), (5, r5), (6, r6), (7, r7)] {
                        let words: Vec<String> = (0..8).map(|k| format!("{:08X}", self.read_long(a.wrapping_add(4 * k)))).collect();
                        self.log.push(format!("cpu {c}:   r{i} @{a:08X}: {}", words.join(" ")));
                    }
                }
                // EXPERIMENT (diagnostics only, off by default): PEACH_SERVICE_CLOCK_<slot>=1 runs
                // the SMPC's clock change as an unknown service is called (R4 bit 0 set: the 352
                // clock, CKCHG352; clear: CKCHG320), to test whether a title expects that service
                // to be ST-079B's "system clock change"
                if std::env::var_os(format!("PEACH_SERVICE_CLOCK_{slot:08X}")).is_some() {
                    let at = self.cpu[c].cycles;
                    self.smpc_effect(if r4 & 1 != 0 { smpc::cmd::CKCHG352 } else { smpc::cmd::CKCHG320 }, at);
                    self.log.push(format!("cpu {c}:   EXPERIMENT: clock change to {}", if r4 & 1 != 0 { 352 } else { 320 }));
                }
                // EXPERIMENT (diagnostics only, off by default): PEACH_SERVICE_SR_<slot>=<level>
                // (hex) sets the caller's interrupt mask (SR I3-I0) as an unknown service returns,
                // to see whether a title expects that service to leave it changed
                if let Ok(v) = std::env::var(format!("PEACH_SERVICE_SR_{slot:08X}")) {
                    if let Ok(level) = u32::from_str_radix(&v, 16) {
                        self.cpu[c].sr = (self.cpu[c].sr & !0xF0) | ((level & 0xF) << 4);
                        self.log.push(format!("cpu {c}:   EXPERIMENT: SR's mask left at {level:X}"));
                    }
                }
                // EXPERIMENT (diagnostics only, off by default): PEACH_SERVICE_IMS_<slot>=<mask>
                // (hex) leaves the SCU's interrupt mask at that value as an unknown service
                // returns, with SR's experiment above, to see what interrupt state a title expects
                if let Ok(v) = std::env::var(format!("PEACH_SERVICE_IMS_{slot:08X}")) {
                    if let Ok(mask) = u32::from_str_radix(&v, 16) {
                        self.bus.scu.write(0xA0, mask);
                        self.cpu[0].irl = self.bus.scu.irl;
                        self.log.push(format!("cpu {c}:   EXPERIMENT: IMS left at {mask:X}"));
                    }
                }
                // EXPERIMENT (diagnostics only, off by default):
                // PEACH_SERVICE_FILL_<slot>=r<n>+<off>:<size>:<value>,... (hex; size 1, 2 or 4)
                // writes into the buffer a register points at as an unknown service returns, to
                // vary what it leaves there and watch what the caller does (learning a service)
                if let Ok(spec) = std::env::var(format!("PEACH_SERVICE_FILL_{slot:08X}")) {
                    for item in spec.split(',') {
                        let f: Vec<&str> = item.split(':').collect();
                        let Some((reg, off)) = f.first().and_then(|r| r.strip_prefix('r')).and_then(|r| r.split_once('+')) else {
                            continue;
                        };
                        let (Ok(reg), Ok(off), Some(Ok(size)), Some(Ok(v))) = (
                            reg.parse::<usize>(),
                            u32::from_str_radix(off, 16),
                            f.get(1).map(|s| s.parse::<u32>()),
                            f.get(2).map(|s| u32::from_str_radix(s, 16)),
                        ) else {
                            continue;
                        };
                        if reg > 15 {
                            continue;
                        }
                        let a = self.cpu[c].r[reg].wrapping_add(off);
                        match size {
                            1 => self.cpu[c].write8(&mut self.bus, a, v as u8),
                            2 => self.cpu[c].write16(&mut self.bus, a, v as u16),
                            4 => self.cpu[c].write32(&mut self.bus, a, v),
                            _ => continue,
                        }
                        self.log.push(format!("cpu {c}:   EXPERIMENT: wrote {v:X} ({size} bytes) at {a:08X}"));
                    }
                }
            }
        }
        self.cpu[c].r[0] = result;
        self.last_service[c] = slot;
    }

    /// An interrupt reached a handler set with SYS_SETSINT (`bios::DISPATCH_SAVED`): the CPU has
    /// stacked PC and SR; save the rest, call the handler, return to `DISPATCH_RETURN_ENTRY`.
    fn dispatch(&mut self, c: usize) {
        let i = ((self.cpu[c].pc - bios::DISPATCH_ROM) / 2) as usize;
        self.dispatched[i] += 1;
        let cpu = &mut self.cpu[c];
        let saved = [cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3], cpu.r[4], cpu.r[5], cpu.r[6], cpu.r[7], cpu.pr, cpu.mach, cpu.macl];
        for v in saved {
            cpu.r[15] = cpu.r[15].wrapping_sub(4);
            let sp = cpu.r[15];
            cpu.write32(&mut self.bus, sp, v);
        }
        cpu.pr = bios::DISPATCH_RETURN_ENTRY;
        cpu.pc = self.int_handlers[i];
        cpu.cycles += 2 * bios::DISPATCH_SAVED as u64;
    }

    /// The handler returned: restore what [`Saturn::dispatch`] saved, then RTE.
    fn dispatch_return(&mut self, c: usize) {
        let cpu = &mut self.cpu[c];
        let mut saved = [0u32; bios::DISPATCH_SAVED];
        for v in saved.iter_mut().rev() {
            let sp = cpu.r[15];
            *v = cpu.read32(&mut self.bus, sp);
            cpu.r[15] = sp.wrapping_add(4);
        }
        cpu.r[..8].copy_from_slice(&saved[..8]);
        [cpu.pr, cpu.mach, cpu.macl] = [saved[8], saved[9], saved[10]];
        let sp = cpu.r[15];
        cpu.pc = cpu.read32(&mut self.bus, sp);
        cpu.sr = cpu.read32(&mut self.bus, sp.wrapping_add(4)) & sh2::SR_MASK;
        cpu.r[15] = sp.wrapping_add(8);
        cpu.cycles += 2 * bios::DISPATCH_SAVED as u64 + 4;
    }

    fn read_long(&self, a: u32) -> u32 {
        let i = (a & 0xF_FFFF) as usize;
        if (a >> 24) & 7 == 6 && i + 4 <= self.bus.wram_h.len() {
            u32::from_be_bytes(self.bus.wram_h[i..i + 4].try_into().unwrap())
        } else {
            0
        }
    }

    /// Steps CPU `c` once, handling HLE traps, and the sleeping state up to `limit`.
    #[inline]
    fn step_cpu(&mut self, c: usize, limit: u64) -> Step {
        if self.halted[c] {
            self.cpu[c].cycles = self.cpu[c].cycles.max(limit);
            return Step::Sleeping;
        }
        if let Some(h) = self.trace.as_mut() {
            let cpu = &self.cpu[c];
            for v in [c as u64, cpu.pc as u64, cpu.cycles] {
                *h = (*h ^ v).wrapping_mul(0x100_0000_01B3);
            }
        }
        if let Some(t) = self.bus.cdb_trace.as_mut() {
            t.pc[c] = self.cpu[c].pc;
        }
        if let Some(t) = self.bus.io_trace.as_mut() {
            t.step(c, self.cpu[c].pc);
        }
        if let Some(v) = self.insns.as_mut().filter(|_| self.insn_limit > 0) {
            if v.len() >= self.insn_limit {
                v.pop_front();
            }
            let cpu = &self.cpu[c];
            let op = if self.insn_opcodes { Some(sh2::Sh2Bus::peek16(&mut self.bus, cpu.pc)) } else { None };
            let boundary = in_rom(cpu.pc) || self.insn_was_rom[c];
            self.insn_was_rom[c] = in_rom(cpu.pc);
            let regs = (boundary || self.insn_opcodes).then(|| InsnRegs { r: cpu.r, pr: cpu.pr, sr: cpu.sr });
            v.push_back(Insn { cpu: c as u8, time: cpu.cycles, pc: cpu.pc, op, regs });
        }
        let r = self.cpu[c].step(&mut self.bus);
        self.after_step(c, r, limit)
    }

    /// What the scheduler does after every step of CPU `c` (both engines): the IRL acknowledge,
    /// a sleeping CPU's time, an HLE service; and the engine check's points.
    #[inline]
    fn after_step(&mut self, c: usize, r: Step, limit: u64) -> Step {
        self.steps[c] += 1;
        if self.cpu[c].irl_taken {
            self.cpu[c].irl_taken = false;
            let vector = self.cpu[c].irl.1;
            self.bus.scu.acknowledge(vector);
            self.cpu[0].irl = self.bus.scu.irl;
        }
        match r {
            Step::Ran | Step::Yield => {}
            Step::Sleeping => {
                let cpu = &mut self.cpu[c];
                let wake = limit.min(cpu.next_onchip_event()).max(cpu.cycles + 1);
                cpu.cycles = cpu.cycles.max(wake);
            }
            Step::Hle(n) => {
                // services reach devices directly, not through the bus
                self.bus.sched_dirty = true;
                self.hle(c, n);
                // these set the PC themselves (an entry, a call, an RTE); the rest return to PR
                if !matches!(n, bios::trap::BOOT | bios::trap::DISPATCH | bios::trap::DISPATCH_RETURN | bios::trap::IGNORED) && !self.halted[c] {
                    self.cpu[c].hle_return();
                }
            }
        }
        // the engine check: the reference's points, where the fast engine took its own (here,
        // before the pass that follows the step)
        if let Some(chk) = self.engine_log.as_mut() {
            chk.after_step(c, self.steps[c], &self.cpu[c]);
        }
        r
    }

    /// The earliest time of every running CPU: devices are never ahead of it.
    fn now(&self) -> u64 {
        if self.slave_on { self.cpu[0].cycles.min(self.cpu[1].cycles) } else { self.cpu[0].cycles }
    }

    /// When the next device event is due: the SMPC's command end, the screen timing, Timer 1,
    /// an SCU DMA's end.
    fn next_event(&self) -> u64 {
        let smpc = match self.bus.smpc.pending {
            Some((c, t)) => t + smpc::duration_us(c) * self.clock / 1_000_000,
            None => u64::MAX,
        };
        smpc.min(self.next_video_event())
            .min(self.bus.scu.timer1_at.unwrap_or(u64::MAX))
            .min(self.bus.scu.next_dma_end())
            .min(self.bus.vdp1.draw_ends.unwrap_or(u64::MAX))
            .min(self.next_sample())
    }

    /// When the sound side's next sample is due.
    fn next_sample(&self) -> u64 {
        self.sound_base + (self.sound_n + 1) * self.clock / scsp::SAMPLE_RATE
    }

    /// The sound side's samples due by `now` (each runs the 68000 then the SCSP), and the SCSP's
    /// interrupt to the SCU ("sound request") on its rising edge.
    fn sound_events(&mut self, now: u64) {
        loop {
            let t = self.next_sample();
            if t <= now {
                if let Some(log) = self.bus.event_log.as_mut() {
                    log.push((0x400, t));
                }
                self.sound_n += 1;
                // the CD's audio output into the SCSP's external input, a frame a sample
                self.bus.sound.side.scsp.exts = self.bus.cd.audio.pop_front().unwrap_or([0, 0]);
                self.bus.sound.run_sample();
            }
            let line = self.bus.sound.side.scsp.main_irq();
            if line && !self.sound_irq {
                self.scu_signal(scu::irq::SOUND, scu::factor::SOUND, t.min(now));
            }
            self.sound_irq = line;
            if t > now {
                break;
            }
        }
    }

    fn next_video_event(&self) -> u64 {
        let v = &self.bus.vdp2;
        let line_start = v.field_start + self.line as u64 * v.line_cycles;
        if self.hblank_done { line_start + v.line_cycles } else { line_start + v.hblank_at() }
    }

    /// The screen timing's events due by `now`, in order: H-blank-in (Timer 0 counts, Timer 1
    /// reloads), the start of each line (V-blank-in at the first line past the visible height,
    /// V-blank-out at the field's last line), with their SCU interrupts and DMA start factors.
    fn video_events(&mut self, now: u64) {
        loop {
            let t = self.next_video_event();
            if t > now {
                break;
            }
            if !self.hblank_done {
                self.hblank_done = true;
                let lc = self.bus.vdp2.line_cycles;
                self.draw_line();
                let timer0 = self.bus.scu.hblank_in(t, lc);
                self.scu_signal(scu::irq::HBLANK_IN, scu::factor::HBLANK_IN, t);
                if timer0 {
                    self.scu_signal(scu::irq::TIMER0, scu::factor::TIMER0, t);
                }
                continue;
            }
            self.hblank_done = false;
            self.line += 1;
            // the CD block keeps time by lines (its sectors and reports are ms apart)
            self.bus.cd.advance(t);
            if !self.bus.cd.notes.is_empty() {
                self.log.append(&mut self.bus.cd.notes);
            }
            if self.line == self.bus.vdp2.lines() {
                self.line = 0;
                self.bus.vdp2.field_start = t;
            }
            if self.line == 0 {
                self.bus.vdp2.new_field();
                self.start_field_picture();
            }
            if self.line == self.bus.vdp2.vres() {
                // in double-density interlace the picture is woven: the next field draws its
                // lines over this one's, so the shown frame is the last two fields
                let weave = self.drawing.height > self.bus.vdp2.vres();
                match &self.worker {
                    Some(w) => self.shown = w.end_field(weave),
                    None if weave => self.shown = self.drawing.clone(),
                    None => {
                        // the next field starts black, as the worker's does (save states
                        // carry the field drawn so far)
                        let next = Picture::black(self.drawing.width, self.drawing.height);
                        self.shown = std::mem::replace(&mut self.drawing, next);
                    }
                }
                self.start_field_picture();
                self.bus.smpc.vblank_in();
                self.scu_signal(scu::irq::VBLANK_IN, scu::factor::VBLANK_IN, t);
            }
            if self.line + 1 == self.bus.vdp2.lines() {
                self.scu_signal(scu::irq::VBLANK_OUT, scu::factor::VBLANK_OUT, t);
                if self.bus.scu.vblank_out() {
                    self.scu_signal(scu::irq::TIMER0, scu::factor::TIMER0, t);
                }
                let draw = self.bus.vdp1.field_change();
                if let Some(w) = &self.worker {
                    w.sprite(self.bus.vdp1.display());
                }
                if draw {
                    self.bus.vdp1_start_draw(t);
                }
            }
        }
        if let Some(t) = self.bus.scu.timer1_at
            && t <= now
        {
            self.bus.scu.timer1_at = None;
            self.scu_signal(scu::irq::TIMER1, scu::factor::TIMER1, t);
        }
        if let Some(t) = self.bus.vdp1.draw_ends
            && t <= now
            && self.bus.vdp1.finish_draw()
        {
            self.scu_signal(scu::irq::SPRITE_END, scu::factor::SPRITE_END, t);
        }
    }

    /// An SCU source fires at `t`: its interrupt status, and the DMA levels it starts.
    fn scu_signal(&mut self, bit: u32, factor: u32, t: u64) {
        if let Some(log) = self.bus.event_log.as_mut() {
            log.push((bit, t));
        }
        self.bus.scu.raise(bit);
        let levels: Vec<usize> = self.bus.scu.levels_for(factor).collect();
        for l in levels {
            self.bus.scu_dma_start(l, t);
        }
    }

    /// Delivers the FRT captures (stamped with the writer's time), and completes the SMPC
    /// command once every running CPU has reached its end time.
    ///
    /// Gated: before `next_due`, with no device written since the last full pass, nothing here
    /// can fire, so only the per-instruction work runs (the captures and the SCU's interrupt
    /// level to the master). Everything that can bring an event nearer sets
    /// `Bus::sched_dirty`: every device register write (`bus.rs`: SMPC, INIT, SCU with its DMA
    /// starts, timers and DSP, VDP1, VDP2, SCSP, the CD window), every HLE service (`step_cpu`),
    /// and the start of every frame (whatever was done between frames: a load, a boot, pads).
    /// Events scheduled inside a full pass (Timer 1's reload, DMA starts by factor, VDP1's draw,
    /// a clock change, the slave's start) are covered by recomputing `next_due` at its end.
    fn events(&mut self) {
        if !self.bus.captures.is_empty() {
            for cap in std::mem::take(&mut self.bus.captures) {
                if cap.cpu == 1 && !self.slave_on {
                    continue;
                }
                self.cpu[cap.cpu].frt_capture(cap.time);
            }
        }
        let now = self.now();
        if now < self.next_due && !self.bus.sched_dirty && !self.events_every {
            self.cpu[0].irl = self.bus.scu.irl;
            return;
        }
        self.bus.sched_dirty = false;
        if let Some((c, t)) = self.bus.smpc.pending {
            let due = t + smpc::duration_us(c) * self.clock / 1_000_000;
            if now >= due {
                if let Some(log) = self.bus.event_log.as_mut() {
                    log.push((0x300 | c as u32, due));
                }
                let secs = due / self.clock;
                self.bus.smpc.complete(secs);
                self.smpc_effect(c, due);
            }
        }
        self.video_events(now);
        self.sound_events(now);
        self.bus.scu_events(now);
        self.cpu[0].irl = self.bus.scu.irl;
        // the SCU DSP runs to `now` at every pass while it is on (scu/dma.rs run_dsp), so it
        // keeps the pass every instruction
        self.next_due = if self.bus.scu.dsp.active() { 0 } else { self.next_event() };
    }

    fn smpc_effect(&mut self, c: u8, at: u64) {
        use smpc::cmd;
        match c {
            cmd::SSHON => {
                let mut s = Sh2::new(1);
                s.reference = self.engine_step;
                s.cycles = at;
                s.power_on(&mut self.bus);
                // a data watch (diagnostics) goes on across the reset, with what it recorded
                s.watch = self.cpu[1].watch.take();
                self.cpu[1] = s;
                self.slave_on = true;
                self.halted[1] = false;
            }
            cmd::SSHOFF => self.slave_on = false,
            cmd::NMIREQ => self.cpu[0].nmi = true,
            cmd::SNDON => self.bus.sound.sound_on(),
            cmd::SNDOFF => self.bus.sound.sound_off(),
            cmd::CKCHG320 | cmd::CKCHG352 => {
                let wide = c == cmd::CKCHG352;
                // the sample clock carries on from the last sample in the new clock
                self.sound_base += self.sound_n * self.clock / scsp::SAMPLE_RATE;
                self.sound_n = 0;
                self.clock = match (wide, self.bus.vdp2.pal) {
                    (false, false) => CLOCK_320_NTSC,
                    (true, false) => CLOCK_352_NTSC,
                    (false, true) => CLOCK_320_PAL,
                    (true, true) => CLOCK_352_PAL,
                };
                // the CD block keeps its time in SH-2 cycles too
                self.bus.cd.clock = self.clock;
                // a clock change resets the slave (ST-202 p7); the field restarts in the new
                // line length (the VDPs' and SCU's own resets follow with their state, M2)
                self.slave_on = false;
                let v = &mut self.bus.vdp2;
                v.line_cycles = if wide { vdp2::LINE_CYCLES_352 } else { vdp2::LINE_CYCLES_320 };
                v.field_start = at;
                self.line = 0;
                self.hblank_done = false;
                self.frame_end = at + v.field_cycles();
            }
            cmd::INTBACK | cmd::CONTINUE => self.bus.scu.raise(scu::irq::SMPC),
            _ => {}
        }
        self.log.push(format!("smpc: command {c:02X} done"));
    }

    /// Runs CPU `c` until its time reaches `t` (the other CPU is at or after `t`, so it never
    /// yields).
    fn catch_up(&mut self, c: usize, t: u64) {
        if self.fast_engine() {
            if self.cpu[c].cycles < t {
                self.run_cpu(c, t);
            }
            return;
        }
        while self.cpu[c].cycles < t {
            self.cpu[c].yield_shared = false;
            self.step_cpu(c, t);
            self.events();
        }
    }

    /// Runs one frame: one field of the screen timing (263 lines; PAL 313).
    ///
    /// Both schedules order every cache-through access (shared memory, MINIT/SINIT, the SMPC,
    /// the SCU) after everything the other CPU did before it, and fire every device event when
    /// both CPUs have reached it; so they give the same results (`docs/M1-SYNC.md`).
    pub fn run_frame(&mut self) {
        // whatever was done between frames (a load, a boot, the pads) may have moved what is due
        self.bus.sched_dirty = true;
        let end = self.frame_end;
        match self.sync {
            Sync::Exact => {
                while self.cpu[0].cycles < end {
                    let c = if self.slave_on && self.cpu[1].cycles < self.cpu[0].cycles { 1 } else { 0 };
                    self.cpu[c].yield_shared = false;
                    let lim = self.cpu[c].cycles + 1;
                    self.step_cpu(c, lim);
                    self.events();
                }
            }
            Sync::Slices(s) => {
                while self.cpu[0].cycles < end {
                    let target = (self.cpu[0].cycles + s as u64).min(end).min(self.next_event().max(self.cpu[0].cycles + 1));
                    let fast = self.fast_engine();
                    while fast && self.cpu[0].cycles < target {
                        if self.run_cpu(0, target) == Step::Yield {
                            let t = self.cpu[0].cycles;
                            self.catch_up(1, t);
                        }
                    }
                    while self.cpu[0].cycles < target {
                        self.cpu[0].yield_shared = self.slave_on && self.cpu[1].cycles < self.cpu[0].cycles;
                        if self.step_cpu(0, target) == Step::Yield {
                            let t = self.cpu[0].cycles;
                            self.catch_up(1, t);
                            continue;
                        }
                        self.events();
                    }
                    if self.slave_on {
                        let t = self.cpu[0].cycles;
                        self.catch_up(1, t);
                    }
                    self.events();
                }
            }
        }
        // a full pass at the frame's end: with nothing due it changes nothing but the DSP's
        // clock, which the gated passes leave behind, so the state between frames is the same
        // as with the pass after every instruction
        self.bus.sched_dirty = true;
        self.events();
        // the on-chip timers synced to where the reference last synced them, so the state between
        // frames is the same (the on-chip check's shortcut, `Sh2::onchip_flush`)
        for c in &mut self.cpu {
            c.onchip_flush();
        }
        self.frame += 1;
        self.frame_end += self.bus.vdp2.field_cycles();
    }

    /// The game a save state belongs to: IP.BIN's product number, version and device fields
    /// (so each disc of a set is its own game) and an FNV-1a 64 of its title, or zeros with no
    /// disc.
    pub fn game_id(&self) -> [u8; state::GAME_ID] {
        let mut id = [0u8; state::GAME_ID];
        if let Some(ip) = &self.ip {
            for (field, (at, len)) in [(&ip.product, (0, 10)), (&ip.version, (10, 6)), (&ip.device, (16, 8))] {
                let b = field.as_bytes();
                let n = b.len().min(len);
                id[at..at + n].copy_from_slice(&b[..n]);
            }
            let h = ip.title.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
            id[24..].copy_from_slice(&h.to_le_bytes());
        }
        id
    }

    /// The machine as a save state (`state`), taken between frames.
    pub fn save_state(&mut self) -> Vec<u8> {
        use state::{Field, Writer};
        // the field drawn so far is the worker's when it draws
        let drawing = match &self.worker {
            Some(w) => w.peek(),
            None => self.drawing.clone(),
        };
        let mut w = Writer::new();
        w.bytes(state::MAGIC);
        state::VERSION.put(&mut w);
        self.game_id().put(&mut w);
        w.section(b"SH2M", |w| self.cpu[0].put(w));
        w.section(b"SH2S", |w| self.cpu[1].put(w));
        let b = &self.bus;
        w.section(b"MEM ", |w| {
            b.wram_l.put(w);
            b.wram_h.put(w);
            b.backup.put(w);
            b.cdb.put(w);
            b.captures.put(w);
            b.sync_request.put(w);
            b.unmapped.put(w);
        });
        w.section(b"CART", |w| b.cart.put(w));
        w.section(b"CDB ", |w| b.cd.put(w));
        w.section(b"SMPC", |w| b.smpc.put(w));
        w.section(b"SCU ", |w| b.scu.put(w));
        w.section(b"VDP1", |w| b.vdp1.put(w));
        w.section(b"VDP2", |w| b.vdp2.put(w));
        w.section(b"SND ", |w| b.sound.put(w));
        w.section(b"MISC", |w| {
            self.slave_on.put(w);
            self.frame.put(w);
            self.clock.put(w);
            self.frame_end.put(w);
            self.line.put(w);
            self.hblank_done.put(w);
            self.halted.put(w);
            self.sound_base.put(w);
            self.sound_n.put(w);
            self.sound_irq.put(w);
            self.int_handlers.put(w);
            self.semaphores.put(w);
            self.ims_before_set.put(w);
            self.sr_below_f.put(w);
            self.last_service.put(w);
            self.ims_set_to.put(w);
        });
        w.section(b"PICT", |w| {
            drawing.put(w);
            self.shown.put(w);
        });
        w.buf
    }

    /// Loads a save state. One for another version, game or disc, or that does not parse whole,
    /// is refused and the machine left as it was.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), state::StateError> {
        let backup = self.save_state();
        match self.load_unchecked(data) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.load_unchecked(&backup).expect("the machine's own state loads");
                Err(e)
            }
        }
    }

    fn load_unchecked(&mut self, data: &[u8]) -> Result<(), state::StateError> {
        use state::{Field, Reader, StateError};
        let mut r = Reader::new(data);
        if r.take(8).map_err(|_| StateError::NotAState)? != state::MAGIC {
            return Err(StateError::NotAState);
        }
        let mut version = 0u32;
        version.get(&mut r)?;
        if version != state::VERSION {
            return Err(StateError::Version(version));
        }
        let mut id = [0u8; state::GAME_ID];
        id.get(&mut r)?;
        if id != self.game_id() {
            return Err(StateError::OtherGame(id));
        }
        let (c0, c1) = self.cpu.split_at_mut(1);
        r.section(b"SH2M", |r| c0[0].get(r))?;
        r.section(b"SH2S", |r| c1[0].get(r))?;
        for c in &mut self.cpu {
            c.onchip_loaded();
        }
        let b = &mut self.bus;
        r.section(b"MEM ", |r| {
            b.wram_l.get(r)?;
            b.wram_h.get(r)?;
            b.backup.get(r)?;
            b.cdb.get(r)?;
            b.captures.get(r)?;
            b.sync_request.get(r)?;
            b.unmapped.get(r)
        })?;
        r.section(b"CART", |r| b.cart.get(r))?;
        r.section(b"CDB ", |r| b.cd.get(r))?;
        r.section(b"SMPC", |r| b.smpc.get(r))?;
        r.section(b"SCU ", |r| b.scu.get(r))?;
        r.section(b"VDP1", |r| b.vdp1.get(r))?;
        r.section(b"VDP2", |r| b.vdp2.get(r))?;
        r.section(b"SND ", |r| b.sound.get(r))?;
        r.section(b"MISC", |r| {
            self.slave_on.get(r)?;
            self.frame.get(r)?;
            self.clock.get(r)?;
            self.frame_end.get(r)?;
            self.line.get(r)?;
            self.hblank_done.get(r)?;
            self.halted.get(r)?;
            self.sound_base.get(r)?;
            self.sound_n.get(r)?;
            self.sound_irq.get(r)?;
            self.int_handlers.get(r)?;
            self.semaphores.get(r)?;
            self.ims_before_set.get(r)?;
            self.sr_below_f.get(r)?;
            self.last_service.get(r)?;
            self.ims_set_to.get(r)
        })?;
        r.section(b"PICT", |r| {
            self.drawing.get(r)?;
            self.shown.get(r)
        })?;
        if !r.done() {
            return Err(StateError::Short);
        }
        // the render worker starts over from the loaded state; its log restarts empty
        if let Some(w) = &self.worker {
            self.bus.vdp2.log = Some(Vec::new());
            w.reset(&self.bus.vdp2, self.bus.vdp1.display(), self.drawing.clone());
        }
        self.bus.sound.out.clear();
        Ok(())
    }

    /// The audio produced since the last call: 44.1 kHz stereo.
    pub fn drain_audio(&mut self) -> Vec<[i16; 2]> {
        std::mem::take(&mut self.bus.sound.out)
    }

    /// Frames run since power-on.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The displayed picture: VDP2's screens over its sprite layer, the displayed VDP1 framebuffer.
    pub fn picture(&self) -> Picture {
        self.shown.clone()
    }

    /// The picture `picture` returns, borrowed (no copy).
    pub fn shown(&self) -> &Picture {
        &self.shown
    }

    /// Sets the SMPC's clock to local time (`local_unix_secs`: seconds since 1970-01-01 00:00:00
    /// local time); it reads that now and runs on in emulated time. A time before the SMPC's
    /// cold-reset time (1993-12-31 23:59:59, SMPC p49) reads as it. Save states carry the clock,
    /// so a host sets it again after loading one.
    pub fn set_rtc(&mut self, local_unix_secs: i64) {
        const COLD_RESET: i64 = 757_382_399;
        let since = local_unix_secs.saturating_sub(COLD_RESET).max(0) as u64;
        self.bus.smpc.rtc_base = since.saturating_sub(self.now() / self.clock);
    }

    /// The SMPC's clock now: seconds since its cold-reset time. A power cycle keeps it
    /// (`smpc.rtc_base` of the fresh machine), as the battery-backed RTC runs on.
    pub fn rtc_seconds(&self) -> u64 {
        self.bus.smpc.rtc_base + self.now() / self.clock
    }

    /// Draws VDP2's lines on this thread from now on instead of the worker (the reference path;
    /// both give the same pictures). Takes effect at the next field.
    pub fn without_worker(&mut self) {
        self.worker = None;
        self.bus.vdp2.log = None;
    }

    /// A field picture at the display's current size (the size is taken at line 0; a mode
    /// change within a field shows from the next), twice the lines in double-density interlace.
    fn start_field_picture(&mut self) {
        let (w, _) = self.bus.vdp2.hres();
        let h = self.bus.vdp2.picture_height();
        if (self.drawing.width, self.drawing.height) != (w as u32, h) {
            self.drawing = Picture::black(w as u32, h);
        }
    }

    /// Renders the current line (if visible) from VDP2's registers and memories as they are now,
    /// with the displayed VDP1 framebuffer as the sprite layer.
    fn draw_line(&mut self) {
        if self.line >= self.bus.vdp2.vres() {
            return;
        }
        // the picture's line: the field's, or every other one in double-density interlace.
        // Choice: the odd field scans the picture's even lines (0, 2, 4: the tables' "1st,
        // 3rd" lines, ST-058 §7-8) and the even field its odd ones
        let line = if self.drawing.height > self.bus.vdp2.vres() { 2 * self.line + !self.bus.vdp2.odd as u32 } else { self.line };
        if line >= self.drawing.height {
            return;
        }
        let v1 = &self.bus.vdp1;
        if let Some(w) = &self.worker {
            let writes = self.bus.vdp2.log.as_mut().map(std::mem::take).unwrap_or_default();
            w.line(writes, line, (self.drawing.width, self.drawing.height), v1.fb_width(), v1.eight_bit(), v1.rotated());
            return;
        }
        let row = self.drawing.width as usize * 4;
        let sprite = vdp2::render::SpriteLayer { fb: v1.display(), width: v1.fb_width(), eight_bit: v1.eight_bit(), rotated: v1.rotated() };
        let out = &mut self.drawing.rgba[line as usize * row..(line as usize + 1) * row];
        vdp2::render::render_line(&self.bus.vdp2, &sprite, line, out);
    }

    /// Our test programs' mailbox, if one was written.
    pub fn tty(&self) -> Option<Tty> {
        let at = (TTY_ADDR & 0xF_FFFF) as usize;
        let w = &self.bus.wram_h;
        let long = |i: usize| u32::from_be_bytes(w[at + i..at + i + 4].try_into().unwrap());
        if long(0) != 0x5054_5459 {
            return None;
        }
        let len = (long(12) as usize).min(1008);
        Some(Tty { status: long(4), heartbeat: long(8), text: String::from_utf8_lossy(&w[at + 16..at + 16 + len]).into_owned() })
    }

    /// Total instructions run by each CPU.
    pub fn instructions(&self) -> [u64; 2] {
        [self.cpu[0].instructions, self.cpu[1].instructions]
    }
}

/// The SMPC area code for the disc's area symbols (ST-040 symbols to SMPC codes as inferred in
/// the notes): U before J before T before E, so a multi-region disc runs as North American
/// unless the user picks otherwise.
fn area_code(areas: &str) -> u8 {
    for (sym, code) in [('U', 4), ('J', 1), ('T', 2), ('E', 0xC)] {
        if areas.contains(sym) {
            return code;
        }
    }
    4
}

/// The first-read file: ISO9660 file identifier [2] (ST-040 p35-36), the root's third record,
/// the first after "." and "..".
fn first_read_file(disc: &mut disc::Disc) -> Result<Vec<u8>, disc::DiscError> {
    use disc::iso9660;
    let root = iso9660::root(disc)?;
    let first = iso9660::list(disc, &root)?
        .into_iter()
        .next()
        .filter(|e| !e.is_dir)
        .ok_or_else(|| disc::DiscError::NotFound("the first-read file".into()))?;
    iso9660::read(disc, &first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A master program that sets a V-blank-in function with SYS_SETSINT and spins: the function
    /// (which ends in RTS and clobbers R2) runs once a field through Peach's dispatcher, and the
    /// spin loop carries on with its registers and stack as they were.
    #[test]
    fn the_slave_starts_at_the_entry_slot_when_one_is_set() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::SLAVE_VBR);
        bios::fill_services(&mut s.bus);
        // nothing set: the idle loop
        s.boot_slave();
        assert_eq!(s.cpu[1].pc, bios::SLAVE_IDLE);
        // set through CPU_VECTOR_SET(94h) as Guardian Heroes does: there
        let a = bios::SLAVE_ENTRY_SLOT as usize & 0xF_FFFF;
        s.bus.wram_h[a..a + 4].copy_from_slice(&0x0600_A594u32.to_be_bytes());
        s.boot_slave();
        assert_eq!(s.cpu[1].pc, 0x0600_A594);
    }

    #[test]
    fn sys_setsint_functions_run_through_the_dispatcher() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
        bios::fill_services(&mut s.bus);
        let code: &[(u32, &[u16])] = &[
            // mov.l @(L1),r0; mov.l @r0,r0; mov #40h,r4; mov.l @(L2),r5; jsr @r0; nop;
            // mov #0,r1; ldc r1,sr; bra .; nop; L1: 06000300h; L2: 06004100h
            (0x4000, &[0xD004, 0x6002, 0xE440, 0xD504, 0x400B, 0x0009, 0xE100, 0x410E, 0xAFFE, 0x0009, 0x0600, 0x0300, 0x0600, 0x4100]),
            // mov.l @(L3),r1; mov.l @r1,r0; add #1,r0; mov.l r0,@r1; rts; mov #55h,r2; L3: 06004200h
            (0x4100, &[0xD102, 0x6012, 0x7001, 0x2102, 0x000B, 0xE255, 0x0600, 0x4200]),
        ];
        for (at, words) in code {
            for (i, w) in words.iter().enumerate() {
                let a = *at as usize + 2 * i;
                s.bus.wram_h[a..a + 2].copy_from_slice(&w.to_be_bytes());
            }
        }
        s.bus.scu.write(0xA0, 0xBFFE); // V-blank-in unmasked
        let m = &mut s.cpu[0];
        m.vbr = bios::MASTER_VBR;
        m.sr = sh2::IMASK;
        m.r[15] = 0x0600_2000;
        m.pc = 0x0600_4000;
        s.halted[0] = false;
        for _ in 0..3 {
            s.run_frame();
        }
        let count = u32::from_be_bytes(s.bus.wram_h[0x4200..0x4204].try_into().unwrap());
        assert_eq!(count, 3, "the function ran once a field");
        let m = &s.cpu[0];
        assert!((0x0600_4010..=0x0600_4012).contains(&m.pc), "back in the spin loop at {:08X}", m.pc);
        assert_eq!((m.r[2], m.r[15], m.sr & sh2::IMASK), (0, 0x0600_2000, 0), "registers, stack and mask restored");
        assert!(s.log.iter().all(|l| !l.contains("unhandled")), "{:?}", s.log);
    }

    #[test]
    fn forced_exceptions_are_named_by_their_vector_and_halt() {
        // our own code: an illegal instruction (FFFFh), a slot-illegal one (BRA in BRA's slot), a
        // CPU address error (MOV.L @R1,R0 at an odd address) and TRAPA #25h, each with no handler
        let cases: &[(&[u16], &str)] = &[
            (&[0xFFFF], "vector 04h, return PC 06004000"),
            (&[0xA010, 0xA000], "vector 06h, return PC 06004024"),
            (&[0xE101, 0x6012, 0x0009], "vector 09h, return PC 06004004"),
            (&[0xC325], "vector 25h, return PC 06004002"),
        ];
        for (words, want) in cases {
            let mut s = Saturn::empty();
            bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
            for (i, w) in words.iter().enumerate() {
                let a = 0x4000 + 2 * i;
                s.bus.wram_h[a..a + 2].copy_from_slice(&w.to_be_bytes());
            }
            let m = &mut s.cpu[0];
            m.vbr = bios::MASTER_VBR;
            m.sr = sh2::IMASK;
            m.r[15] = 0x0600_2000;
            m.pc = 0x0600_4000;
            s.halted[0] = false;
            s.run_frame();
            let line = s.log.iter().find(|l| l.contains("unhandled exception")).unwrap_or_else(|| panic!("{:?}", s.log));
            assert!(line.starts_with("cpu 0: ") && line.contains(want), "{line} (want {want})");
            assert!(s.halted[0], "still halts");
        }
    }

    /// An interrupt nobody set a handler for is taken once per raise: H-blank-in unmasked with
    /// vector 42h left at Peach's default (the ignored trap) costs one take per line, never more
    /// (the no-handler path scutest's handlers don't cover; 2026-10-28).
    #[test]
    fn an_ignored_h_blank_in_is_taken_once_per_line() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
        // bra .; nop
        s.bus.wram_h[0x4000..0x4004].copy_from_slice(&[0xAF, 0xFE, 0x00, 0x09]);
        s.bus.scu.write(0xA0, 0xBFFF & !(1 << scu::irq::HBLANK_IN));
        let m = &mut s.cpu[0];
        m.vbr = bios::MASTER_VBR;
        m.sr = 0;
        m.r[15] = 0x0600_2000;
        m.pc = 0x0600_4000;
        s.halted[0] = false;
        s.run_frame();
        s.bus.event_log = Some(Vec::new());
        for _ in 0..3 {
            let before = s.ignored[0][scu::irq::HBLANK_IN as usize];
            s.run_frame();
            let log = s.bus.event_log.replace(Vec::new()).unwrap_or_default();
            let raised = log.iter().filter(|(bit, _)| *bit == scu::irq::HBLANK_IN).count() as u64;
            let taken = s.ignored[0][scu::irq::HBLANK_IN as usize] - before;
            assert_eq!((raised, taken), (263, 263), "one take per line");
        }
        assert!(s.log.iter().all(|l| !l.contains("unhandled")), "{:?}", s.log);
    }

    #[test]
    fn a_cpu_vector_reset_keeps_the_scu_dispatcher_for_a_function_set() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
        bios::fill_services(&mut s.bus);
        let call = |s: &mut Saturn, slot: u32, r4: u32, r5: u32| {
            s.cpu[0].pc = bios::SERVICE_ROM + (slot - bios::SERVICE_PAGE) / 2;
            (s.cpu[0].r[4], s.cpu[0].r[5]) = (r4, r5);
            s.service(0);
        };
        use bios::service::{CPU_VECTOR_SET as CPUVEC, SYS_SETSINT as SET};
        let entry = |s: &Saturn, n: u32| s.read_long(bios::MASTER_VBR + n * 4);
        let dispatcher = bios::DISPATCH_ROM + 2 * bios::dispatch_index(0x4B) as u32;
        // Madden NFL 98's order: SYS_SETSINT(4Bh, f), then 06000310h(4Bh, 0)
        call(&mut s, SET, 0x4B, 0x0603_F048);
        assert_eq!(entry(&s, 0x4B), dispatcher);
        call(&mut s, CPUVEC, 0x4B, 0);
        assert_eq!(entry(&s, 0x4B), dispatcher, "the function SYS_SETSINT set still runs");
        // with no function set it is the default, as before
        call(&mut s, CPUVEC, 0x4A, 0);
        assert_eq!(entry(&s, 0x4A), bios::default_vector(0x4A));
        // outside the SCU vectors, or with a handler given, unchanged
        call(&mut s, CPUVEC, 0x0A, 0);
        assert_eq!(entry(&s, 0x0A), bios::default_vector(0x0A));
        call(&mut s, CPUVEC, 0x4B, 0x0600_9000);
        assert_eq!(entry(&s, 0x4B), 0x0600_9000, "R5 non-zero is written as given");
    }

    #[test]
    fn the_interrupt_reference_answers_the_function_set_or_the_vector() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
        bios::fill_services(&mut s.bus);
        let call = |s: &mut Saturn, slot: u32, r4: u32, r5: u32| {
            s.cpu[0].pc = bios::SERVICE_ROM + (slot - bios::SERVICE_PAGE) / 2;
            (s.cpu[0].r[4], s.cpu[0].r[5]) = (r4, r5);
            s.service(0);
            s.cpu[0].r[0]
        };
        use bios::service::{SINT_REFERENCE as REF, SYS_SETSINT as SET};
        let stub = bios::interrupt_stub(0x41);
        assert_eq!(call(&mut s, REF, 0x41, 0), stub, "nothing set: the callable stub, not the RTE trap");
        call(&mut s, SET, 0x41, 0x0607_122E);
        assert_eq!(call(&mut s, REF, 0x41, 0), 0x0607_122E, "the function SYS_SETSINT set");
        call(&mut s, SET, 0x41, 0);
        assert_eq!(call(&mut s, REF, 0x41, 0), stub, "restored to the default");
        // a handler written straight into the vector (06000310h) is the answer
        call(&mut s, bios::service::CPU_VECTOR_SET, 0x42, 0x0607_2000);
        assert_eq!(call(&mut s, REF, 0x42, 0), 0x0607_2000, "the vector table's entry");
        // the stub set back as a function runs and returns to PR (Olympic Soccer's order)
        call(&mut s, SET, 0x41, stub);
        s.cpu[0].pc = stub;
        s.cpu[0].pr = 0x0600_4000;
        s.hle(0, bios::trap::INTERRUPT_STUB);
        assert!(s.log.iter().any(|l| l.contains("vector 41h has no handler: its stub returned")), "{:?}", s.log);
        assert!(!s.halted[0]);
    }

    #[test]
    fn the_priority_change_returns_with_the_masks_from_before_the_last_mask_set() {
        let mut s = Saturn::empty();
        bios::fill_vectors(&mut s.bus, bios::MASTER_VBR);
        bios::fill_services(&mut s.bus);
        let call = |s: &mut Saturn, slot: u32, r4: u32, r5: u32, mask: u32| {
            s.cpu[0].pc = bios::SERVICE_ROM + (slot - bios::SERVICE_PAGE) / 2;
            (s.cpu[0].r[4], s.cpu[0].r[5]) = (r4, r5);
            s.cpu[0].sr = (s.cpu[0].sr & !0xF0) | mask << 4;
            s.service(0);
        };
        use bios::service::{PRIORITY_CHANGE as PRIO, SCU_MASK_SET as SET};
        // nothing saved yet: returns as the caller left it
        s.bus.scu.write(0xA0, 0xBFFF);
        call(&mut s, PRIO, 0xBFFF, 0x503, 0xF);
        assert_eq!((s.bus.scu.ims, s.cpu[0].sr >> 4 & 0xF), (0xBFFF, 0xF), "no 06000340h: unchanged");
        // Panzer Dragoon II Zwei's order: IMS B7FCh at mask 0, then BFFFh at mask Fh, then the call
        call(&mut s, SET, 0x7000, 0, 0);
        call(&mut s, SET, 0xB7FC, 0, 0);
        call(&mut s, SET, 0xBFFF, 0x503, 0xF);
        call(&mut s, PRIO, 0xBFFF, 0x503, 0xF);
        assert_eq!(s.bus.scu.ims, 0xB7FC, "IMS from before the LAST 06000340h, not the first");
        assert_eq!(s.cpu[0].sr >> 4 & 0xF, 0, "the SR mask of the last service call below Fh");
        // R4 differs from the IMS the 06000340h wrote (Panzer Dragoon Saga disc 2's FFFFFFFFh): as left
        call(&mut s, SET, 0xBFFF, 0, 0xF);
        call(&mut s, PRIO, 0xFFFF_FFFF, 0x0600_5DEC, 0xF);
        assert_eq!((s.bus.scu.ims, s.cpu[0].sr >> 4 & 0xF), (0xBFFF, 0xF), "R4 differs: unchanged");
        // another service between the 06000340h and the call: as left
        call(&mut s, SET, 0xB7FC, 0, 0);
        call(&mut s, SET, 0xBFFF, 0, 0xF);
        call(&mut s, bios::service::SEM_RELEASE, 2, 0, 0xF);
        call(&mut s, PRIO, 0xBFFF, 0x503, 0xF);
        assert_eq!((s.bus.scu.ims, s.cpu[0].sr >> 4 & 0xF), (0xBFFF, 0xF), "a service in between: unchanged");
        // the matching case once more, then the state round trip
        call(&mut s, SET, 0xB7FC, 0, 0);
        call(&mut s, SET, 0xBFFF, 0x503, 0xF);
        let state = s.save_state();
        let mut t = Saturn::empty();
        t.load_state(&state).unwrap();
        call(&mut t, PRIO, 0xBFFF, 0x503, 0xF);
        assert_eq!((t.bus.scu.ims, t.cpu[0].sr >> 4 & 0xF), (0xB7FC, 0), "the match restores, across a save state");
    }

    #[test]
    fn semaphores_are_acquired_once_until_released_and_shared_by_both_cpus() {
        let mut s = Saturn::empty();
        let call = |s: &mut Saturn, c: usize, slot: u32, n: u32| {
            s.cpu[c].pc = bios::SERVICE_ROM + (slot - bios::SERVICE_PAGE) / 2;
            s.cpu[c].r[4] = n;
            s.service(c);
            s.cpu[c].r[0]
        };
        use bios::service::{SEM_ACQUIRE as ACQ, SEM_RELEASE as REL};
        assert_eq!(call(&mut s, 0, ACQ, 2), 1, "clear at power-on: acquired");
        assert_eq!(call(&mut s, 0, ACQ, 2), 0, "held");
        assert_eq!(call(&mut s, 1, ACQ, 2), 0, "held for the other CPU too");
        assert_eq!(call(&mut s, 1, ACQ, 0x0A), 1, "numbers are independent");
        assert_eq!(call(&mut s, 0, REL, 2), 0);
        assert_eq!(call(&mut s, 1, ACQ, 2), 1, "released by one CPU, acquired by the other");
        let state = s.save_state();
        let mut t = Saturn::empty();
        t.load_state(&state).unwrap();
        assert_eq!(call(&mut t, 0, ACQ, 0x0A), 0, "the table is in the save state");
    }
}
