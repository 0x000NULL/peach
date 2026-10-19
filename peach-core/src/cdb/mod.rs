//! The CD block's host interface, the A-bus CS2 window at 25800000h (docs/CD-BLOCK.md).
//!
//! Until the HLE lands, the window is plain storage, and this module holds the runtime trace that
//! the HLE's wire format is observed with: every access a title makes to the window, with the
//! time, the CPU and its PC (the ruling, 2026-10-18: values from bus accesses and
//! live register state at run time only, never from disassembling the title's linked library).

pub mod regs;

/// The CD block as the host sees it: the registers observed so far (`regs`); the rest of the
/// window stays plain storage until it is observed.
pub struct Cdb {
    /// The interrupt causes (ST-38's HIRQREQ): the host writes 0 to clear a bit.
    pub hirq: u16,
    /// What the host reads from CR1-CR4: the last response or the periodic report.
    pub cr: [u16; 4],
    /// What the host last wrote to CR1-CR4.
    pub cmd: [u16; 4],
    /// Words waiting at the data port.
    pub xfer: std::collections::VecDeque<u16>,
    /// EXPERIMENT: the disc's table of contents as 102 four-byte entries (tracks 1-99 as
    /// CTRL/ADR and FAD, the rest FFFFFFFFh), set when a disc is in.
    pub toc: Vec<u16>,
}

impl Default for Cdb {
    fn default() -> Self {
        // EXPERIMENT (not a recorded fact): the periodic report's status byte, to watch how a
        // title's library treats it
        let status = std::env::var("PEACH_CDB_STATUS").ok().and_then(|v| u8::from_str_radix(&v, 16).ok()).unwrap_or(0);
        let hirq = std::env::var("PEACH_CDB_HIRQ").ok().and_then(|v| u16::from_str_radix(&v, 16).ok()).unwrap_or(0);
        Cdb { hirq, cr: [(status as u16) << 8, 0, 0, 0], cmd: [0; 4], xfer: Default::default(), toc: Vec::new() }
    }
}

impl Cdb {
    /// A 16-bit read of `a` (A28-A0), or None where nothing is modelled yet.
    pub fn read16(&mut self, a: u32) -> Option<u16> {
        match a {
            regs::HIRQ => Some(self.hirq),
            regs::DATA => Some(self.xfer.pop_front().unwrap_or(0)),
            _ => regs::CR.iter().position(|&r| r == a).map(|i| self.cr[i]),
        }
    }

    /// A 16-bit write; false where nothing is modelled yet.
    pub fn write16(&mut self, a: u32, v: u16) -> bool {
        match a {
            regs::HIRQ => self.hirq &= v,
            _ => match regs::CR.iter().position(|&r| r == a) {
                Some(i) => {
                    self.cmd[i] = v;
                    // EXPERIMENT (not a recorded fact): answer every command at once with the
                    // status, CMOK and PEACH_CDB_DONE's bits, to watch what the library does next
                    if i == 3
                        && let Ok(done) = std::env::var("PEACH_CDB_DONE")
                    {
                        let done = u16::from_str_radix(&done, 16).unwrap_or(0);
                        self.cr = [self.cr[0] & !0x2000, self.cr[1], self.cr[2], self.cr[3]];
                        // PEACH_CDB_RESP_<code> = "cr1,cr2,cr3,cr4" (hex) overrides a response
                        if let Ok(r) = std::env::var(format!("PEACH_CDB_RESP_{:02X}", self.cmd[0] >> 8)) {
                            for (i, w) in r.split(',').enumerate().take(4) {
                                self.cr[i] = u16::from_str_radix(w.trim(), 16).unwrap_or(0);
                            }
                        }
                        if self.cmd[0] >> 8 == 0x02 && std::env::var("PEACH_CDB_TOC").is_ok() {
                            self.xfer = self.toc.iter().copied().collect();
                            self.cr[1] = self.toc.len() as u16;
                        }
                        self.hirq |= 1 | done;
                    }
                }
                None => return false,
            },
        }
        true
    }
}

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

/// EXPERIMENT: a disc's table of contents in the standard CD form (CTRL/ADR, then the FAD),
/// tracks 1-99 then three spare entries, as words.
pub fn toc_words(disc: &crate::disc::Disc) -> Vec<u16> {
    let mut e = vec![0xFFFF_FFFFu32; 102];
    for t in &disc.tracks {
        let ctrl_adr: u32 = if t.kind == crate::disc::TrackKind::Audio { 0x01 } else { 0x41 };
        if (1..=99).contains(&t.number) {
            e[t.number as usize - 1] = ctrl_adr << 24 | (t.start + 150);
        }
    }
    e.iter().flat_map(|v| [(v >> 16) as u16, *v as u16]).collect()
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
