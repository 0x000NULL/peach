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

/// One register's counts.
#[derive(Default, Debug)]
pub struct Register {
    pub reads: u64,
    pub writes: u64,
    pub last_read: u32,
    /// Reads by PC (the reading CPU's PC as a location).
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
}

impl IoTrace {
    pub fn note(&mut self, cpu: usize, addr: u32, width: u8, write: bool, value: u32) {
        if !self.on || Device::of(addr).is_none() {
            return;
        }
        let r = self.regs.entry((addr & 0x07FF_FFFF, width)).or_default();
        if write {
            r.writes += 1;
        } else {
            r.reads += 1;
            r.last_read = value;
            *r.read_pcs.entry((cpu as u8, self.pc[cpu & 1])).or_default() += 1;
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
            let labels: Vec<String> = by.iter().take(3).map(|((c, pc), n)| format!("cpu{c}@{pc:08X}:{n}")).collect();
            out.push(format!(
                "io {:?} {addr:08X}.{width} reads {} writes {} last-read {:X} {}",
                Device::of(*addr).unwrap(),
                r.reads,
                r.writes,
                r.last_read,
                labels.join(" ")
            ));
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
        t.on = false;
        t.note(0, 0x25F8_0004, 2, false, 1);
        assert_eq!(t.regs[&(0x05F8_0004, 2)].reads, 2, "nothing counted while off");
    }
}
