//! A summary of the CPUs' accesses to the devices' registers, on while `Bus::io_trace` is Some
//! (`peach-test --trace-io`): per register, its reads and writes, the last value read and the PCs
//! that read it; and per CPU, how often each PC ran. A bus trace with PCs as locations only, never
//! registers (CLEAN-ROOM, the amended 2026-10-21 rule): what a title waits on when it stops.
//! RAM and VRAM are not counted, and the CD block's window has its own trace (`cdb::Trace`).

use std::collections::HashMap;

/// The devices whose registers are counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Device {
    Smpc,
    /// The A-bus: the cartridge slot (CS0/CS1) and the dummy area, not CS2.
    ABus,
    /// CS2, the CD block's window.
    Cd,
    Scsp,
    Vdp1,
    Vdp2,
    Scu,
}

impl Device {
    /// The device a register address (any partition) belongs to, or None for memory.
    pub fn of(addr: u32) -> Option<Device> {
        match addr & 0x07FF_FFFF {
            0x0010_0000..=0x0010_007F => Some(Device::Smpc),
            0x0200_0000..=0x057F_FFFF => Some(Device::ABus),
            0x0580_0000..=0x058F_FFFF => Some(Device::Cd),
            0x05B0_0400..=0x05B0_0FFF => Some(Device::Scsp),
            0x05D0_0000..=0x05D0_001F => Some(Device::Vdp1),
            0x05F8_0000..=0x05F8_011F => Some(Device::Vdp2),
            0x05FE_0000..=0x05FE_00FF => Some(Device::Scu),
            _ => None,
        }
    }
}

/// Who drives a bus access (diagnostics): a CPU, a CPU's DMAC, the SCU's DMA or the SCU DSP's DMA.
/// The bus knows; the CPU-side watch sees only the first two, the bus watch the SCU's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Master {
    #[default]
    Cpu,
    Dmac,
    ScuDma,
    ScuDsp,
}

impl Master {
    /// The prefix of a watch line's access kind ("" for a CPU's own: `read32`, `dma-read32`, ...).
    pub fn prefix(self) -> &'static str {
        match self {
            Master::Cpu => "",
            Master::Dmac => "dma-",
            Master::ScuDma => "scu-dma-",
            Master::ScuDsp => "dsp-dma-",
        }
    }
}

/// One register's counts.
#[derive(Default, Debug)]
pub struct Register {
    pub reads: u64,
    pub writes: u64,
    pub last_read: u32,
    /// Reads by who read: (CPU 0/1, its PC as a location), or a DMA master's code ([`IoTrace::label`]).
    pub read_pcs: HashMap<(u8, u32), u64>,
}

#[derive(Default)]
pub struct IoTrace {
    /// Each CPU's PC at the instruction now running (set by the machine before each step).
    pub pc: [u32; 2],
    /// Counting is on (the harness turns it on from a chosen frame).
    pub on: bool,
    /// By (address without partition bits, width).
    pub regs: HashMap<(u32, u8), Register>,
    /// Per CPU, how often each PC ran while counting was on.
    pub pcs: [HashMap<u32, u64>; 2],
    /// Also count the CPUs' reads of work RAM (`ram_reads`): what a loop polls.
    pub ram: bool,
    /// Work RAM reads while counting was on, by address (without partition bits).
    pub ram_reads: HashMap<u32, Register>,
    /// Per CPU, its reads now are an exception's vector fetch (VBR + 4n), not data reads.
    pub vector: [bool; 2],
}

/// Whether `addr` (any partition) is in work RAM (low: 00200000h-002FFFFFh, high: 06000000h-06FFFFFFh).
pub fn is_work_ram(addr: u32) -> bool {
    matches!(addr & 0x07FF_FFFF, 0x0020_0000..=0x002F_FFFF | 0x0600_0000..=0x06FF_FFFF)
}

impl IoTrace {
    pub fn note(&mut self, cpu: usize, addr: u32, width: u8, write: bool, value: u32) {
        self.note_by(cpu, Master::Cpu, addr, width, write, value);
    }

    /// An access by `master`; a DMA's reads are booked to the master, not to CPU `cpu`'s PC.
    pub fn note_by(&mut self, cpu: usize, master: Master, addr: u32, width: u8, write: bool, value: u32) {
        if !self.on {
            return;
        }
        let who = match master {
            Master::Cpu => (cpu as u8 & 1, self.pc[cpu & 1]),
            Master::Dmac => (2 + (cpu as u8 & 1), 0),
            Master::ScuDma => (4, 0),
            Master::ScuDsp => (5, 0),
        };
        // an instruction fetch (at the PC, or PC + 2 for a delay slot) is not a data read
        let pc = self.pc[cpu & 1] & 0x07FF_FFFF;
        let fetch = master == Master::Cpu && !write && width == 2 && matches!((addr & 0x07FF_FFFF).wrapping_sub(pc), 0 | 2);
        if self.ram && !write && !fetch && is_work_ram(addr) {
            if master == Master::Cpu && self.vector[cpu & 1] {
                return;
            }
            let r = self.ram_reads.entry(addr & 0x07FF_FFFF).or_default();
            r.reads += 1;
            r.last_read = value;
            *r.read_pcs.entry(who).or_default() += 1;
            return;
        }
        if Device::of(addr).is_none() {
            return;
        }
        let r = self.regs.entry((addr & 0x07FF_FFFF, width)).or_default();
        if write {
            r.writes += 1;
        } else {
            r.reads += 1;
            r.last_read = value;
            *r.read_pcs.entry(who).or_default() += 1;
        }
    }

    /// A reader's label: "cpu0@06004000" for a CPU at its PC, "dmac0"/"dmac1", "scu-dma", "dsp-dma".
    pub fn label(&self, (c, pc): (u8, u32)) -> String {
        match c {
            0 | 1 => format!("cpu{c}@{pc:08X}"),
            2 | 3 => format!("dmac{}", c - 2),
            4 => "scu-dma".into(),
            _ => "dsp-dma".into(),
        }
    }

    /// Notes that CPU `c` is about to run the instruction at `pc`.
    pub fn step(&mut self, c: usize, pc: u32) {
        self.pc[c] = pc;
        if self.on {
            *self.pcs[c].entry(pc).or_default() += 1;
        }
    }

    /// The summary as lines: registers by reads (most first), then each CPU's most frequent PCs.
    pub fn summary(&self, regs: usize, pcs: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut rs: Vec<_> = self.regs.iter().collect();
        rs.sort_by(|a, b| (b.1.reads, b.1.writes).cmp(&(a.1.reads, a.1.writes)).then(a.0.cmp(b.0)));
        for ((addr, width), r) in rs.into_iter().take(regs) {
            let mut by: Vec<_> = r.read_pcs.iter().collect();
            by.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let labels: Vec<String> = by.iter().take(3).map(|(k, n)| format!("{}:{n}", self.label(**k))).collect();
            out.push(format!(
                "io {:?} {addr:08X}.{width} reads {} writes {} last-read {:X} {}",
                Device::of(*addr).unwrap(),
                r.reads,
                r.writes,
                r.last_read,
                labels.join(" ")
            ));
        }
        if self.ram {
            // the RAM words each CPU's most frequent PCs read: what its loop polls ("ram" the
            // master's, "ram1" the slave's)
            for cpu in 0..2usize {
                let mut hot: Vec<_> = self.pcs[cpu].iter().collect();
                hot.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                let hot: Vec<u32> = hot.iter().take(32).map(|(pc, _)| **pc).collect();
                let mut polled: Vec<_> = self
                    .ram_reads
                    .iter()
                    .map(|(a, r)| (a, r, r.read_pcs.iter().filter(|((c, pc), _)| *c as usize == cpu && hot.contains(pc)).map(|(_, n)| n).sum::<u64>()))
                    .filter(|(_, _, n)| *n > 0)
                    .collect();
                polled.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(b.0)));
                let tag = if cpu == 0 { "ram" } else { "ram1" };
                for (addr, r, n) in polled.into_iter().take(8) {
                    let mut by: Vec<_> = r.read_pcs.iter().collect();
                    by.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                    let labels: Vec<String> = by.iter().take(3).map(|(w, k)| format!("{}:{k}", self.label(**w))).collect();
                    out.push(format!("{tag} {addr:08X} loop-reads {n} reads {} last-read {:X} {}", r.reads, r.last_read, labels.join(" ")));
                }
            }
        }
        for (c, m) in self.pcs.iter().enumerate() {
            let total: u64 = m.values().sum();
            let mut by: Vec<_> = m.iter().collect();
            by.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let top: Vec<String> = by.iter().take(pcs).map(|(pc, n)| format!("{pc:08X}:{n}")).collect();
            out.push(format!("pcs cpu{c} steps {total} distinct {} top {}", m.len(), top.join(" ")));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_are_counted_and_memory_is_not() {
        let mut t = IoTrace { on: true, ..Default::default() };
        t.step(0, 0x0600_4000);
        t.note(0, 0x25F8_0004, 2, false, 0x0008);
        t.note(0, 0x25F8_0004, 2, false, 0x0000);
        t.note(0, 0x0600_1000, 4, false, 1);
        t.note(0, 0x25FE_00A0, 4, true, 0xBFFF);
        let r = &t.regs[&(0x05F8_0004, 2)];
        assert_eq!((r.reads, r.writes, r.last_read), (2, 0, 0));
        assert_eq!(r.read_pcs[&(0, 0x0600_4000)], 2);
        assert_eq!(t.regs[&(0x05FE_00A0, 4)].writes, 1);
        assert!(!t.regs.contains_key(&(0x0600_1000, 4)), "work RAM is not a register");
        assert!(t.ram_reads.is_empty(), "RAM is counted only when asked");
        t.ram = true;
        t.note(0, 0x2600_1000, 4, false, 7);
        t.note(0, 0x0600_4000, 2, false, 0x0009);
        t.note(0, 0x0600_4002, 2, false, 0x0009);
        assert!(!t.ram_reads.contains_key(&0x0600_4000) && !t.ram_reads.contains_key(&0x0600_4002), "fetches at PC and PC + 2 are not data reads");
        assert_eq!((t.ram_reads[&0x0600_1000].reads, t.ram_reads[&0x0600_1000].last_read), (1, 7));
        // an interrupt's vector fetch (VBR + 4n) is the CPU's, not the loop's data read
        t.vector[0] = true;
        t.note(0, 0x0600_0100, 4, false, 0x2080);
        t.vector[0] = false;
        assert!(!t.ram_reads.contains_key(&0x0600_0100), "a vector fetch is not a data read");
        assert!(t.summary(10, 3).iter().any(|l| l.starts_with("ram 06001000 loop-reads 1 ")), "{:?}", t.summary(10, 3));
        // the slave's loop words get their own "ram1" lines, and the master's stay apart
        t.step(1, 0x0600_8000);
        t.note(1, 0x260F_FC48, 4, false, 0x260F_A16C);
        t.note(1, 0x260F_FC48, 4, false, 0x260F_A16C);
        let s = t.summary(10, 3);
        assert!(s.iter().any(|l| l.starts_with("ram1 060FFC48 loop-reads 2 ") && l.contains("cpu1@06008000:2")), "{s:?}");
        assert!(!s.iter().any(|l| l.starts_with("ram 060FFC48")), "{s:?}");
        t.on = false;
        t.note(0, 0x25F8_0004, 2, false, 1);
        assert_eq!(t.regs[&(0x05F8_0004, 2)].reads, 2, "nothing counted while off");
    }
}
