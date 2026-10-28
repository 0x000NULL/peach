//! The CD block's host interface, the A-bus CS2 window at 25800000h (docs/CD-BLOCK.md).
//!
//! `device` is the block; `regs` its wire format as observed; this module also holds the runtime
//! trace that the wire format is observed with: every access a title makes to the window, with
//! the time, the CPU and its PC (the ruling, 2026-10-18: values from bus accesses at
//! run time only, never from disassembling the title's linked library; live register state no
//! longer, CLEAN-ROOM's amended line of 2026-10-28).

pub mod device;
pub mod regs;

pub use device::{Cdb, toc_words};

/// Who made an access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Master,
    Slave,
    /// SCU DMA (its reads run on the master's timeline).
    ScuDma,
}

/// One access to the CS2 window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    /// SH-2 master cycles.
    pub time: u64,
    pub source: Source,
    /// The instruction's PC (0 for SCU DMA).
    pub pc: u32,
    /// A28-A0.
    pub addr: u32,
    /// 1, 2 or 4 bytes.
    pub width: u8,
    pub write: bool,
    pub value: u32,
}

impl std::fmt::Display for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let who = match self.source {
            Source::Master => "M",
            Source::Slave => "S",
            Source::ScuDma => "D",
        };
        let digits = self.width as usize * 2;
        write!(
            f,
            "{:>12} {who} pc {:08X} {} {:08X}.{} {:0digits$X}",
            self.time,
            self.pc,
            if self.write { "W" } else { "R" },
            self.addr,
            self.width,
            self.value,
        )
    }
}

/// The trace of the CS2 window, on while `Bus::cdb_trace` is Some.
#[derive(Default)]
pub struct Trace {
    /// Each CPU's PC at the instruction now running (set by the machine before each step).
    pub pc: [u32; 2],
    /// SCU DMA is running: its accesses are its own.
    pub dma: bool,
    pub log: Vec<Access>,
    /// Kept when the log is full (`LIMIT` entries); a poll loop can make millions.
    pub dropped: u64,
    /// Also log the SMPC's registers (20100000h-2010007Fh): the CD block's traffic is often
    /// interleaved with the title's SMPC commands.
    pub smpc: bool,
}

impl Trace {
    pub const LIMIT: usize = 4_000_000;

    pub fn note(&mut self, cpu: usize, addr: u32, width: u8, write: bool, value: u32, time: u64) {
        if self.log.len() >= Self::LIMIT {
            self.dropped += 1;
            return;
        }
        let (source, pc) = match (self.dma, cpu) {
            (true, _) => (Source::ScuDma, 0),
            (false, 0) => (Source::Master, self.pc[0]),
            _ => (Source::Slave, self.pc[1]),
        };
        self.log.push(Access { time, source, pc, addr: addr & 0x07FF_FFFF, width, write, value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_access_prints_as_one_line() {
        let a = Access { time: 1234, source: Source::Master, pc: 0x0600_4010, addr: 0x0589_0008, width: 2, write: false, value: 0x0001 };
        assert_eq!(a.to_string(), "        1234 M pc 06004010 R 05890008.2 0001");
    }
}
