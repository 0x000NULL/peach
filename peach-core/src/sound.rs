//! The sound side: the SCSP, its 512 KB of sound RAM and the 68000 (MC68EC000 at 11.2896 MHz,
//! ST-077 Table 2.1) that runs from it.
//!
//! The side advances in whole samples, at sample events on the SH-2 timeline (docs/M1-SYNC.md
//! "As built: the sound side"): each sample runs the 68000 for its 256 clocks, then the SCSP's
//! slots, mixer and timers. The SH-2s reach the sound RAM and registers between samples, in the
//! order both schedules give their shared accesses.
//!
//! The 68000's map (Figs 4.1, 4.58): sound RAM at 000000h-07FFFFh (mirrored to 0FFFFFh), the
//! registers at 100000h-100EE3h (mirrored through 1FFFFFh); the whole repeats every 2 MB. Its
//! bus has no wait states yet (the SCSP's memory priorities, pp.20-21, are an M5 item).

use crate::m68k::{self, M68k};
use crate::scsp::{CLOCKS_PER_SAMPLE, Scsp};

/// What the 68000 sees: the SCSP and its clock.
pub struct Side {
    pub scsp: Scsp,
    /// 68000 clocks since power-on.
    pub clock: u64,
}

impl m68k::Bus for Side {
    fn read_word(&mut self, a: u32) -> u16 {
        self.clock += 4;
        if a & 0x10_0000 == 0 { self.scsp.ram16(a) } else { self.scsp.read(a & 0xFFF) }
    }

    fn read_byte(&mut self, a: u32) -> u8 {
        self.clock += 4;
        if a & 0x10_0000 == 0 {
            self.scsp.ram[a as usize & (crate::scsp::RAM_SIZE - 1)]
        } else {
            let w = self.scsp.read(a & 0xFFE);
            if a & 1 == 0 { (w >> 8) as u8 } else { w as u8 }
        }
    }

    fn write_word(&mut self, a: u32, v: u16) {
        self.clock += 4;
        if a & 0x10_0000 == 0 { self.scsp.set_ram16(a, v) } else { self.scsp.write(a & 0xFFF, v, 0xFFFF) }
    }

    fn write_byte(&mut self, a: u32, v: u8) {
        self.clock += 4;
        if a & 0x10_0000 == 0 {
            self.scsp.ram[a as usize & (crate::scsp::RAM_SIZE - 1)] = v;
        } else {
            let sh = if a & 1 == 0 { 8 } else { 0 };
            self.scsp.write(a & 0xFFE, (v as u16) << sh, 0xFF << sh);
        }
    }

    fn idle(&mut self, clocks: u32) {
        self.clock += clocks as u64;
    }
}

pub struct Sound {
    pub cpu: M68k,
    pub side: Side,
    /// The 68000 is out of reset (SMPC SNDON; held in reset at power-on, ST-169 Table 1.1).
    pub on: bool,
    /// Where the current sample's 68000 time ends.
    target: u64,
    /// Samples produced since the host last took them.
    pub out: Vec<[i16; 2]>,
}

/// The most samples kept for a host that never drains them (10 s).
const OUT_LIMIT: usize = 441_000;

impl Default for Sound {
    fn default() -> Self {
        Sound { cpu: M68k::new(), side: Side { scsp: Scsp::default(), clock: 0 }, on: false, target: 0, out: Vec::new() }
    }
}

impl Sound {
    pub fn scsp(&mut self) -> &mut Scsp {
        &mut self.side.scsp
    }

    /// SNDON: the 68000 leaves reset and fetches its vectors from sound RAM.
    pub fn sound_on(&mut self) {
        self.on = true;
        self.cpu = M68k::new();
        self.cpu.reset(&mut self.side);
    }

    /// SNDOFF: the 68000 is held in reset; sound RAM is kept (ST-169 p.26). The SCSP keeps
    /// running (our reading: SNDOFF names only the CPU).
    pub fn sound_off(&mut self) {
        self.on = false;
    }

    /// One sample: the 68000's 256 clocks, then the SCSP's output.
    pub fn run_sample(&mut self) {
        self.target += CLOCKS_PER_SAMPLE;
        if self.on {
            while self.side.clock < self.target {
                self.cpu.ipl = self.side.scsp.ipl;
                self.cpu.step(&mut self.side);
            }
        } else {
            self.side.clock = self.side.clock.max(self.target);
        }
        let s = self.side.scsp.sample();
        if self.out.len() >= OUT_LIMIT {
            self.out.drain(..OUT_LIMIT / 2);
        }
        self.out.push(s);
    }
}

// `out` is the host's (audio not yet drained)
crate::fields!(Side { scsp, clock });
crate::fields!(Sound { cpu, side, on, target });
