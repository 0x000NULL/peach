//! The SCU DSP: program RAM, four data RAM pages, the control ports and the instruction set
//! (SCU User's Manual ST-097 chapters 2.3, 3.3 and 4; ST-210 No.26, 27, 36).
//!
//! STUB: the interface the SCU uses. The interpreter arrives in this file.

/// The DSP's view of the outside world, for its DMA command: long-word accesses to the SCU's
/// external buses (work RAM-H, the A-bus, the B-bus), addresses as the DSP gives them.
pub trait DspBus {
    fn read32(&mut self, addr: u32) -> u32;
    fn write32(&mut self, addr: u32, v: u32);
}

#[derive(Default)]
pub struct Dsp {
    /// The program counter and the stop address the CPU reads back in PPAF.
    pub pc: u8,
    /// EX: the program is running.
    pub running: bool,
    /// E: the program ended with ENDI (cleared by reading PPAF).
    pub end_flag: bool,
}

impl Dsp {
    /// PPAF (25FE0080h) read.
    pub fn read_ppaf(&mut self) -> u32 {
        let v = (self.end_flag as u32) << 18 | (self.running as u32) << 16 | self.pc as u32;
        self.end_flag = false;
        v
    }

    /// PPAF write.
    pub fn write_ppaf(&mut self, v: u32) {
        if v & 1 << 15 != 0 && !self.running {
            self.pc = v as u8;
        }
        self.running = v & 1 << 16 != 0;
    }

    /// PPD (25FE0084h) write: one program word at the program RAM address, which counts up.
    pub fn write_ppd(&mut self, _v: u32) {}

    /// PDA (25FE0088h) write: the data RAM page (bits 7-6) and address (bits 5-0).
    pub fn write_pda(&mut self, _v: u32) {}

    /// PDD (25FE008Ch) read and write: one data RAM word, the address counts up.
    pub fn read_pdd(&mut self) -> u32 {
        0
    }
    pub fn write_pdd(&mut self, _v: u32) {}

    /// Runs up to `steps` instructions while EX is set. Returns true when the program ended
    /// with ENDI during the run (the SCU raises the DSP-end interrupt).
    pub fn run(&mut self, _steps: u32, _bus: &mut dyn DspBus) -> bool {
        false
    }
}
