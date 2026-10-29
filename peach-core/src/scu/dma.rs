//! The SCU's DMA transfers and the DSP's catch-up, run against the bus (SCU User's Manual ST-097
//! §2.1 and §3.2; SCU Precautions ST-210 No.01-04, 16-25).
//!
//! Choices (CLEAN-ROOM "Choices on ambiguities"): a transfer moves its data at once when it
//! starts and its end interrupt fires after an estimated duration (each long word costs a read
//! and a write at the bus's wait states; B-bus writes are two 16-bit writes). While a level is
//! "running" in that window a new start factor is held once (No.22). A count of 0 is the
//! largest count (1 MB at level 0, 4 KB at levels 1-2); an indirect table's counts are 20 bits
//! at every level (`table_count`). Direct transfers that read the VDP2
//! area or work RAM-L, or write the A-bus or work RAM-L (No.01, 02, 04), raise DMA-illegal
//! instead and move nothing; indirect ones never do (No.24).

use super::dsp::CYCLES_PER_STEP as DSP_CYCLES_PER_STEP;
use super::irq;
use crate::bus::Bus;
use crate::sh2::Sh2Bus;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    WramH,
    WramL,
    ABus,
    Vdp2,
    BBus,
    Other,
}

fn area(a: u32) -> Area {
    match a & 0x07FF_FFFF {
        0x0600_0000..=0x07FF_FFFF => Area::WramH,
        0x0020_0000..=0x002F_FFFF => Area::WramL,
        0x0200_0000..=0x058F_FFFF => Area::ABus,
        0x05E0_0000..=0x05FB_FFFF => Area::Vdp2,
        0x05A0_0000..=0x05DF_FFFF => Area::BBus,
        _ => Area::Other,
    }
}

fn b_bus(a: Area) -> bool {
    matches!(a, Area::BBus | Area::Vdp2)
}

impl Bus {
    /// Starts DMA level `l` at `now` (a start factor arrived with the level enabled).
    pub fn scu_dma_start(&mut self, l: usize, now: u64) {
        if self.scu.dma[l].ends.is_some() {
            self.scu.dma[l].held = true;
            return;
        }
        // its accesses are SCU DMA's, for the diagnostics (a start can come in the middle of a
        // CPU's write)
        let master = std::mem::replace(&mut self.master, crate::io_trace::Master::ScuDma);
        self.scu_dma_run(l, now);
        self.master = master;
    }

    fn scu_dma_run(&mut self, l: usize, now: u64) {
        let d = self.scu.dma[l];
        if let Some(log) = self.dma_log.as_mut() {
            let kind = if d.indirect() { "indirect, table" } else { "direct" };
            log.push(format!("{now}: scu dma {l} {kind} r {:08X} w {:08X} c {:08X} -> {:X} bytes", d.r, d.w, d.c, count(l, d.c)));
        }
        if let Some(t) = self.cdb_trace.as_mut() {
            t.dma = true;
        }
        let cycles = if d.indirect() {
            let mut t = d.w;
            let mut cycles = 0;
            // a table is at most 1 MB of work RAM; stop runaway tables there
            for _ in 0..0x1_5556 {
                let c = self.read32(0, t, now);
                let w = self.read32(0, t + 4, now);
                let r = self.read32(0, t + 8, now);
                t += 12;
                if let Some(log) = self.dma_log.as_mut() {
                    log.push(format!("  entry r {r:08X} w {w:08X} c {c:08X} -> {:X} bytes", table_count(l, c)));
                }
                let (_, _, n) = self.dma_copy(r & 0x07FF_FFFF, w & 0x07FF_FFFF, table_count(l, c), &d, now);
                cycles += n;
                if r & 0x8000_0000 != 0 {
                    break;
                }
            }
            if d.write_update() {
                self.scu.dma[l].w = t & 0x07FF_FFFF;
            }
            cycles
        } else {
            let (src, dst) = (area(d.r), area(d.w));
            let legal = matches!(src, Area::WramH | Area::ABus | Area::BBus) && matches!(dst, Area::WramH | Area::BBus | Area::Vdp2);
            if !legal {
                self.scu.raise(irq::DMA_ILLEGAL);
                self.cdb_dma_done();
                return;
            }
            let (r, w, n) = self.dma_copy(d.r, d.w, count(l, d.c), &d, now);
            if d.read_update() {
                self.scu.dma[l].r = r;
            }
            if d.write_update() {
                self.scu.dma[l].w = w;
            }
            n
        };
        self.cdb_dma_done();
        self.scu.dma[l].ends = Some(now + cycles.max(1));
    }

    /// SCU DMA's accesses are over: the CD block trace's next ones are the CPUs'.
    fn cdb_dma_done(&mut self) {
        if let Some(t) = self.cdb_trace.as_mut() {
            t.dma = false;
        }
    }

    /// Copies `n` bytes from `r` to `w` with the level's add values. Returns the read and write
    /// addresses after the transfer and its estimated cycles.
    fn dma_copy(&mut self, r: u32, w: u32, n: u32, d: &super::DmaLevel, now: u64) -> (u32, u32, u64) {
        let (radd, wadd) = (d.read_add(), d.write_add());
        let wait_r = self.wait(r) as u64 + 1;
        let wait_w = self.wait(w) as u64 + 1;
        // the source as a byte stream: contiguous with a read add of 4, else the same long
        // word over and over (an I/O port in A-bus CS2)
        let mut src = Vec::with_capacity(n as usize);
        if radd == 4 {
            for k in 0..n {
                src.push(self.read8(0, r.wrapping_add(k), now));
            }
        } else {
            let mut long = [0u8; 4];
            for k in 0..n {
                if k % 4 == 0 {
                    long = self.read32(0, r & !3, now).to_be_bytes();
                }
                src.push(long[(k % 4) as usize]);
            }
        }
        let longs = n.div_ceil(4) as u64;
        let mut wa = w;
        let write_cycles;
        if b_bus(area(w)) {
            // 16-bit units on the B-bus, the write address advancing by the add value per unit
            // (Figs 3.6-3.8)
            for pair in src.chunks(2) {
                let v = u16::from_be_bytes([pair[0], *pair.get(1).unwrap_or(&0)]);
                self.write16(0, wa, v, now);
                wa = wa.wrapping_add(wadd);
            }
            write_cycles = n.div_ceil(2) as u64 * wait_w;
        } else if wadd == 2 || wadd == 4 {
            // off the B-bus 001b (the manual's "normal" 101h) moves long words like 010b, the only
            // value ST-210 No.18 allows there (CLEAN-ROOM "Choices on ambiguities")
            for (k, &b) in src.iter().enumerate() {
                self.write8(0, wa.wrapping_add(k as u32), b, now);
            }
            wa = wa.wrapping_add(n);
            write_cycles = longs * wait_w;
        } else {
            for chunk in src.chunks(4) {
                let mut b = [0u8; 4];
                b[..chunk.len()].copy_from_slice(chunk);
                self.write32(0, wa, u32::from_be_bytes(b), now);
                wa = wa.wrapping_add(wadd);
            }
            write_cycles = longs * wait_w;
        }
        let r_end = if radd == 4 { r.wrapping_add(n) } else { r };
        (r_end & 0x07FF_FFFF, wa & 0x07FF_FFFF, longs * wait_r + write_cycles)
    }

    /// The SCU's timed work due by `now`: DMA ends (their interrupts, then any held start).
    pub fn scu_events(&mut self, now: u64) {
        for l in (0..3).rev() {
            if let Some(t) = self.scu.dma[l].ends
                && t <= now
            {
                self.scu.dma[l].ends = None;
                if let Some(log) = self.event_log.as_mut() {
                    log.push((0x100 | l as u32, t));
                }
                self.scu.raise([irq::DMA0_END, irq::DMA1_END, irq::DMA2_END][l]);
                if std::mem::take(&mut self.scu.dma[l].held) {
                    self.scu_dma_start(l, t);
                }
            }
        }
        self.run_dsp(now);
    }

    /// Runs the DSP up to `now` (two system clocks a step), raising DSP-end if it ends.
    pub fn run_dsp(&mut self, now: u64) {
        if now <= self.scu.dsp_time {
            return;
        }
        let steps = (now - self.scu.dsp_time) / DSP_CYCLES_PER_STEP;
        self.scu.dsp_time += steps * DSP_CYCLES_PER_STEP;
        if steps == 0 || !self.scu.dsp.active() {
            return;
        }
        let mut dsp = std::mem::take(&mut self.scu.dsp);
        let ended = dsp.run(steps.min(u32::MAX as u64) as u32, &mut DspPort { bus: self, now });
        self.scu.dsp = dsp;
        if ended {
            if let Some(log) = self.event_log.as_mut() {
                log.push((0x200, now));
            }
            self.scu.raise(irq::DSP_END);
        }
    }
}

/// An indirect table entry's byte count: 20 bits at every level, 0 meaning the level's largest.
/// ST-097 gives levels 1-2 a 12-bit count register (D1C/D2C, p.42); neither it nor ST-210 No.25
/// limits a table's count. Observed at run time: one level 1-2
/// table entry moves a title's 320 x 224 picture (23000h bytes) into VDP1 VRAM, and with the count cut
/// to 12 bits only its first 4 KB arrived (CLEAN-ROOM "Choices on ambiguities").
fn table_count(l: usize, c: u32) -> u32 {
    match c & 0xF_FFFF {
        0 => count(l, 0),
        n => n,
    }
}

/// The level's byte count, 0 meaning the largest.
fn count(l: usize, c: u32) -> u32 {
    let (mask, max) = if l == 0 { (0xF_FFFF, 0x10_0000) } else { (0xFFF, 0x1000) };
    match c & mask {
        0 => max,
        n => n,
    }
}

/// The DSP's DMA, through the bus at the time the DSP was caught up to.
struct DspPort<'a> {
    bus: &'a mut Bus,
    now: u64,
}

impl DspPort<'_> {
    /// Runs `f` with the DSP's DMA as the bus master (diagnostics).
    fn as_dsp<T>(&mut self, f: impl FnOnce(&mut Bus, u64) -> T) -> T {
        let master = std::mem::replace(&mut self.bus.master, crate::io_trace::Master::ScuDsp);
        let v = f(self.bus, self.now);
        self.bus.master = master;
        v
    }
}

impl super::dsp::DspBus for DspPort<'_> {
    fn read32(&mut self, addr: u32) -> u32 {
        self.as_dsp(|bus, now| bus.read32(0, addr & 0x07FF_FFFC, now))
    }
    fn write32(&mut self, addr: u32, v: u32) {
        let a = addr & 0x07FF_FFFC;
        self.as_dsp(|bus, now| {
            if b_bus(area(a)) {
                bus.write16(0, a, (v >> 16) as u16, now);
                bus.write16(0, a + 2, v as u16, now);
            } else {
                bus.write32(0, a, v, now);
            }
        })
    }
    fn write16(&mut self, addr: u32, v: u16) {
        self.as_dsp(|bus, now| bus.write16(0, addr & 0x07FF_FFFE, v, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diagnostics: one access by each bus master (a CPU, its DMAC, SCU DMA, the SCU DSP's DMA)
    /// is seen by the data watch and labelled by its master in the io trace, not booked to
    /// cpu0's PC (the watchgap item, 2026-10-29).
    #[test]
    fn every_bus_master_is_watched_and_labelled() {
        use super::super::dsp::DspBus;
        use crate::io_trace::{IoTrace, Master};
        use crate::sh2::Sh2Bus;
        let mut bus = Bus::default();
        bus.io_trace = Some(Box::new(IoTrace { on: true, ram: true, ..Default::default() }));
        bus.watch = Some((0x0600_1000, 0x10, Vec::new()));
        bus.io_trace.as_mut().unwrap().step(0, 0x0600_4000);
        // the CPU's own read (the CPU-side watch records it; the bus watch leaves it to that)
        bus.read32(0, 0x0600_1000, 10);
        // its DMAC's read
        bus.dmac(0, true);
        bus.read32(0, 0x0600_1004, 20);
        bus.dmac(0, false);
        // SCU DMA level 0, direct, four bytes from 06001008h to 06002000h
        bus.scu.dma[0] = crate::scu::DmaLevel { r: 0x0600_1008, w: 0x0600_2000, c: 4, ad: 0x102, ..Default::default() };
        bus.scu_dma_start(0, 30);
        // the DSP's DMA reading 0600100Ch
        DspPort { bus: &mut bus, now: 40 }.read32(0x0600_100C);
        assert_eq!(bus.master, Master::Cpu, "the master goes back to the CPU after each transfer");
        let t = bus.io_trace.as_ref().unwrap();
        let by = |a: u32| t.ram_reads[&a].read_pcs.keys().map(|k| t.label(*k)).collect::<Vec<_>>();
        assert_eq!(by(0x0600_1000), ["cpu0@06004000"]);
        assert_eq!(by(0x0600_1004), ["dmac0"]);
        assert_eq!(by(0x0600_1008), ["scu-dma"]);
        assert_eq!(by(0x0600_100C), ["dsp-dma"]);
        // the SCU's DMA reads its source a byte at a time with a read add of 4 (`dma_copy`)
        let seen: Vec<_> = bus.watch.as_ref().unwrap().2.iter().map(|w| (w.master, w.write, w.addr, w.size, w.cycles)).collect();
        let scu = |a| (Master::ScuDma, false, a, 1, 30);
        assert_eq!(seen, [scu(0x0600_1008), scu(0x0600_1009), scu(0x0600_100A), scu(0x0600_100B), (Master::ScuDsp, false, 0x0600_100C, 4, 40)]);
    }

    #[test]
    fn table_counts_are_20_bits_at_every_level() {
        // the D1C register would cut it to 12 bits: 0, the largest
        assert_eq!(count(1, 0x2_3000), 0x1000);
        assert_eq!(table_count(1, 0x2_3000), 0x2_3000);
        assert_eq!(table_count(2, 0), 0x1000);
        assert_eq!(table_count(0, 0), 0x10_0000);
    }
}
