//! The SCU DSP: program RAM, four data RAM pages, the control ports and the instruction set
//! (SCU User's Manual ST-097: §2.3 pp.34-38, §3.3 pp.51-54, chapter 4 pp.75-158; ST-210
//! precautions No.26, 27, 36). Page numbers below are the manual's printed ones.
//!
//! The model is one instruction per step, run by the SCU while EX is set
//! ([`CYCLES_PER_STEP`] master cycles each). Where the manual leaves a detail open, the choice
//! is written next to the code and listed in CLEAN-ROOM "Choices on ambiguities".
//!
//! Instruction classes (bits 31-28, pp.91, 120, 132, 141, 153, 156):
//! `00xx` operation (ALU 29-26, X-bus 25-20, Y-bus 19-14, D1-bus 13-0, all in parallel),
//! `10xx` MVI, `1100` DMA, `1101` JMP, `1110` BTM/LPS, `1111` END/ENDI. `01xx` is not
//! assigned and runs as a no-operation.

/// Master (SH-2) clock cycles per DSP instruction. The X and Y buses run at 14 MHz, half the
/// D0 bus's 28 MHz (p.79); one instruction per X/Y-bus cycle is our choice.
pub const CYCLES_PER_STEP: u64 = 2;

/// The DSP's view of the outside world, for its DMA command: accesses to the SCU's external
/// buses (work RAM-H, the A-bus, the B-bus), byte addresses (A26-A0).
pub trait DspBus {
    fn read32(&mut self, addr: u32) -> u32;
    fn write32(&mut self, addr: u32, v: u32);
    /// A 16-bit write, for DMA to the B-bus, which takes 16-bit units (p.134). The default
    /// merges into the aligned long word.
    fn write16(&mut self, addr: u32, v: u16) {
        let a = addr & !3;
        let old = self.read32(a);
        let new = if addr & 2 == 0 { (old & 0xFFFF) | (v as u32) << 16 } else { (old & 0xFFFF_0000) | v as u32 };
        self.write32(a, new);
    }
}

const MASK48: u64 = (1 << 48) - 1;

/// PPAF bits (p.51-52).
mod ppaf {
    pub const PR: u32 = 1 << 26;
    pub const EP: u32 = 1 << 25;
    pub const T0: u32 = 1 << 23;
    pub const S: u32 = 1 << 22;
    pub const Z: u32 = 1 << 21;
    pub const C: u32 = 1 << 20;
    pub const V: u32 = 1 << 19;
    pub const E: u32 = 1 << 18;
    pub const ES: u32 = 1 << 17;
    pub const EX: u32 = 1 << 16;
    pub const LE: u32 = 1 << 15;
}

/// The address add values of the DMA command, bits 17-15 (p.133).
const DMA_ADD: [u32; 8] = [0, 1, 2, 4, 8, 16, 32, 64];

pub struct Dsp {
    /// The program counter: the program RAM address of PPAF (p.52), the next instruction to
    /// fetch, the stop address the CPU reads back, and the address PPD writes go to.
    pub pc: u8,
    /// EX: the program is running.
    pub running: bool,
    /// E: the program ended with ENDI (cleared by reading PPAF).
    pub end_flag: bool,
    /// Paused by EP while running (cleared by PR, p.51).
    pub paused: bool,
    /// ES was written while stopped: the next `run` executes one instruction.
    step_request: bool,
    pub prog: [u32; 256],
    pub data: [[u32; 64]; 4],
    /// CT0-3: the data RAM addresses (6 bits).
    pub ct: [u8; 4],
    pub rx: u32,
    pub ry: u32,
    /// PH:PL (48 bits).
    pub p: u64,
    /// ACH:ACL (48 bits).
    pub a: u64,
    /// The ALU's output (48 bits): the last result an ALU operation produced.
    pub alu: u64,
    pub ra0: u32,
    pub wa0: u32,
    /// The DMA transfer word counter (TN0).
    pub tn0: u32,
    /// The loop counter (12 bits) and the loop top address.
    pub lop: u16,
    pub top: u8,
    pub s: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    /// T0: a D0-bus DMA is running. DMA is instant here, so it reads 0 between instructions.
    pub t0: bool,
    /// The data RAM port's page and address (PDA, p.53).
    pda: u8,
    /// A delayed jump (JMP, MVI to PC, BTM): taken after the next instruction runs (p.85).
    pending_jump: Option<u8>,
    /// LPS ran: the instruction at `pc` repeats while LOP is not 0 (p.155).
    repeat: bool,
}

impl Default for Dsp {
    fn default() -> Self {
        Dsp {
            pc: 0,
            running: false,
            end_flag: false,
            paused: false,
            step_request: false,
            prog: [0; 256],
            data: [[0; 64]; 4],
            ct: [0; 4],
            rx: 0,
            ry: 0,
            p: 0,
            a: 0,
            alu: 0,
            ra0: 0,
            wa0: 0,
            tn0: 0,
            lop: 0,
            top: 0,
            s: false,
            z: false,
            c: false,
            v: false,
            t0: false,
            pda: 0,
            pending_jump: None,
            repeat: false,
        }
    }
}

/// Sign-extends a 32-bit value into 48 bits (MOV [s],P and MOV [s],A, pp.109, 115).
fn sext48(v: u32) -> u64 {
    v as i32 as i64 as u64 & MASK48
}

/// Sign-extends the low `bits` bits of `v`.
fn sext(v: u32, bits: u32) -> u32 {
    ((v << (32 - bits)) as i32 >> (32 - bits)) as u32
}

impl Dsp {
    /// Power-on state (PPAF and PDA read 0, p.51-53; the RAMs are undefined, zero here).
    pub fn reset(&mut self) {
        *self = Dsp::default();
    }

    /// True when `run` has work to do (EX set and not paused, or a step requested).
    pub fn active(&self) -> bool {
        (self.running && !self.paused) || self.step_request
    }

    /// PPAF (25FE0080h) read: T0, S, Z, C, V, E, EX and the program address (p.51-52).
    /// Reading clears V and E (p.51-52, ST-210 No.36).
    pub fn read_ppaf(&mut self) -> u32 {
        let flag = |b: bool, bit: u32| if b { bit } else { 0 };
        let v = flag(self.t0, ppaf::T0)
            | flag(self.s, ppaf::S)
            | flag(self.z, ppaf::Z)
            | flag(self.c, ppaf::C)
            | flag(self.v, ppaf::V)
            | flag(self.end_flag, ppaf::E)
            | flag(self.running, ppaf::EX)
            | self.pc as u32;
        self.v = false;
        self.end_flag = false;
        v
    }

    /// PPAF write (p.51-52). LE loads the program address only while stopped; EX starts and
    /// stops the program; ES steps once while stopped; EP pauses and PR resumes while running.
    pub fn write_ppaf(&mut self, v: u32) {
        let was_running = self.running;
        if was_running {
            if v & ppaf::EP != 0 {
                self.paused = true;
            }
            if v & ppaf::PR != 0 {
                self.paused = false;
            }
        } else {
            if v & ppaf::LE != 0 {
                self.pc = v as u8;
            }
            if v & ppaf::ES != 0 && v & ppaf::EX == 0 {
                self.step_request = true;
            }
        }
        self.running = v & ppaf::EX != 0;
        if !self.running {
            self.paused = false;
        }
        if self.running && !was_running {
            // a fresh start: no delayed jump or repeat carried over from a stopped program
            self.pending_jump = None;
            self.repeat = false;
        }
    }

    /// PPD (25FE0084h) write: one program word at the program RAM address, which counts up
    /// (p.53). Ignored while the program runs.
    pub fn write_ppd(&mut self, v: u32) {
        if self.running {
            return;
        }
        self.prog[self.pc as usize] = v;
        self.pc = self.pc.wrapping_add(1);
    }

    /// PDA (25FE0088h) write: the data RAM page (bits 7-6) and address (bits 5-0) (p.53).
    /// Ignored while the program runs.
    pub fn write_pda(&mut self, v: u32) {
        if !self.running {
            self.pda = v as u8;
        }
    }

    /// PDD (25FE008Ch) read: one data RAM word, the address counts up within its page (p.54).
    /// While the program runs, access is prohibited: reads give 0 and change nothing.
    pub fn read_pdd(&mut self) -> u32 {
        if self.running {
            return 0;
        }
        let (page, addr) = ((self.pda >> 6) as usize, (self.pda & 63) as usize);
        self.pda = (self.pda & 0xC0) | ((self.pda + 1) & 63);
        self.data[page][addr]
    }

    /// PDD write (p.54); ignored while the program runs.
    pub fn write_pdd(&mut self, v: u32) {
        if self.running {
            return;
        }
        let (page, addr) = ((self.pda >> 6) as usize, (self.pda & 63) as usize);
        self.data[page][addr] = v;
        self.pda = (self.pda & 0xC0) | ((self.pda + 1) & 63);
    }

    /// Runs up to `steps` instructions while EX is set and the program is not paused (one
    /// instruction if ES was written while stopped). Returns true when ENDI raised the end
    /// interrupt during the run: ENDI with E already 1 raises none (ST-210 No.26).
    pub fn run(&mut self, steps: u32, bus: &mut dyn DspBus) -> bool {
        let mut ended = false;
        if self.step_request {
            self.step_request = false;
            if !self.running {
                ended |= self.step(bus);
            }
        }
        let mut n = 0;
        while n < steps && self.running && !self.paused {
            ended |= self.step(bus);
            n += 1;
        }
        ended
    }

    /// One instruction. Returns true when it was ENDI and raised the end interrupt.
    fn step(&mut self, bus: &mut dyn DspBus) -> bool {
        let addr = self.pc;
        let op = self.prog[addr as usize];
        let jump = self.pending_jump.take();
        let repeating = std::mem::take(&mut self.repeat);
        self.pc = addr.wrapping_add(1);
        let mut ended = false;
        match op >> 30 {
            0 => self.operation(op),
            1 => {}
            2 => self.mvi(op),
            _ => match op >> 28 & 3 {
                0 => self.dma(op, bus),
                1 => {
                    if op & 1 << 25 == 0 || self.condition(op >> 19) {
                        self.pending_jump = Some(op as u8);
                    }
                }
                2 => {
                    if op & 1 << 27 != 0 {
                        // LPS: the next instruction runs LOP+1 times (p.89, p.155)
                        self.repeat = true;
                    } else if self.lop != 0 {
                        // BTM: back to TOP, after the pre-fetched instruction (p.86, p.154)
                        self.lop -= 1;
                        self.pending_jump = Some(self.top);
                    }
                }
                _ => {
                    // END / ENDI stop at once; the PC is left after the END (p.88, p.157-158)
                    self.running = false;
                    self.paused = false;
                    if op & 1 << 27 != 0 {
                        ended = !self.end_flag;
                        self.end_flag = true;
                    }
                }
            },
        }
        if repeating && self.lop != 0 {
            self.lop -= 1;
            self.pc = addr;
            self.repeat = true;
        }
        if let Some(t) = jump {
            self.pc = t;
        }
        ended
    }

    /// The conditions of MVI and JMP, bits 24-19 (pp.122-131, 143-152): bit 5 chooses "a flag
    /// is set" (1) or "the flags are all clear" (0); bits 3-0 select T0, C, S and Z.
    fn condition(&self, code: u32) -> bool {
        let flags = (self.t0 as u32) << 3 | (self.c as u32) << 2 | (self.s as u32) << 1 | self.z as u32;
        let hit = flags & code & 15 != 0;
        if code & 0x20 != 0 { hit } else { !hit }
    }

    /// A data RAM source of the X, Y or D1 bus (3 bits: bit 2 = increment CT after, bits 1-0 =
    /// the RAM, pp.107, 112, 119). Returns the word read and the RAM to increment, if any.
    fn ram_source(&self, sel: u32) -> (u32, Option<usize>) {
        let r = (sel & 3) as usize;
        (self.data[r][self.ct[r] as usize], (sel & 4 != 0).then_some(r))
    }

    /// The four parallel parts of an operation command (p.91). Every part reads the state as
    /// it was before the instruction (the multiplier multiplies the old RX and RY); MOV ALU,A
    /// and the D1 bus's ALU sources take this instruction's ALU result. The X and Y buses
    /// write first and the D1 bus last, so a D1 write wins a conflict; each CT counts up at
    /// most once per instruction, and an explicit D1 write to a CT wins over its count.
    fn operation(&mut self, op: u32) {
        let mut inc = [false; 4];
        self.alu_op(op >> 26 & 15);
        let product = (self.rx as i32 as i64).wrapping_mul(self.ry as i32 as i64) as u64 & MASK48;

        // X bus (pp.106-109): bit 25 loads RX, bits 24-23 load P (10 = MUL, 11 = RAM)
        let (xval, xinc) = self.ram_source(op >> 20 & 7);
        let x_rx = op & 1 << 25 != 0;
        let x_p = op >> 23 & 3;
        let x_reads = x_rx || x_p == 3;
        // Y bus (pp.111-115): bit 19 loads RY, bits 18-17 set A (01 = CLR, 10 = ALU, 11 = RAM)
        let (yval, yinc) = self.ram_source(op >> 14 & 7);
        let y_ry = op & 1 << 19 != 0;
        let y_a = op >> 17 & 3;
        let y_reads = y_ry || y_a == 3;
        // D1 bus (pp.117-119): 01 = MOV SImm,[d], 11 = MOV [s],[d]
        let d1 = op >> 12 & 3;
        let mut d1_value = None;
        if d1 == 1 {
            d1_value = Some(sext(op & 0xFF, 8));
        } else if d1 == 3 {
            let s = op & 15;
            d1_value = match s {
                0..=7 => {
                    let (v, i) = self.ram_source(s);
                    if let Some(r) = i {
                        inc[r] = true;
                    }
                    Some(v)
                }
                9 => Some(self.alu as u32),
                // ALH: the ALU's high 16 bits, sign-extended (our choice)
                10 => Some(sext((self.alu >> 32) as u32, 16)),
                // "no field" and the unassigned codes put nothing on the bus
                _ => None,
            };
        }

        if x_reads && let Some(r) = xinc {
            inc[r] = true;
        }
        if y_reads && let Some(r) = yinc {
            inc[r] = true;
        }
        if x_rx {
            self.rx = xval;
        }
        match x_p {
            2 => self.p = product,
            3 => self.p = sext48(xval),
            _ => {}
        }
        if y_ry {
            self.ry = yval;
        }
        match y_a {
            1 => self.a = 0,
            2 => self.a = self.alu,
            3 => self.a = sext48(yval),
            _ => {}
        }
        let ct_written = match d1_value {
            Some(v) => self.store_d1(op >> 8 & 15, v, &mut inc),
            None => None,
        };
        for (r, &i) in inc.iter().enumerate() {
            if i && ct_written != Some(r) {
                self.ct[r] = (self.ct[r] + 1) & 63;
            }
        }
    }

    /// A D1-bus destination (pp.118-119): MC0-3 (written at CT, which then counts up), RX, PL,
    /// RA0, WA0, LOP, TOP, CT0-3. Returns the CT written explicitly, if any.
    fn store_d1(&mut self, d: u32, v: u32, inc: &mut [bool; 4]) -> Option<usize> {
        match d {
            0..=3 => {
                let r = d as usize;
                self.data[r][self.ct[r] as usize] = v;
                inc[r] = true;
            }
            4 => self.rx = v,
            // PL only; PH keeps its value (the manual names PL alone here, our reading)
            5 => self.p = (self.p & !0xFFFF_FFFF) | v as u64,
            6 => self.ra0 = v,
            7 => self.wa0 = v,
            10 => self.lop = v as u16 & 0xFFF,
            11 => self.top = v as u8,
            12..=15 => {
                let r = (d - 12) as usize;
                self.ct[r] = v as u8 & 63;
                return Some(r);
            }
            _ => {}
        }
        None
    }

    /// The ALU (pp.93-104). AND/OR/XOR/ADD/SUB and the shifts work on ACL and PL in 32 bits;
    /// their output's high 16 bits are ACH unchanged (our choice: "normal calculations are
    /// executed at 32 bits", p.78). AD2 adds the 48-bit ACH:ACL and PH:PL. NOP keeps the
    /// previous output and the flags. V is sticky: set by an overflow, cleared only by
    /// reading PPAF (p.51).
    fn alu_op(&mut self, code: u32) {
        let acl = self.a as u32;
        let pl = self.p as u32;
        let high = self.a & !0xFFFF_FFFF;
        let r32 = match code {
            0 => return,
            1 => {
                self.c = false;
                acl & pl
            }
            2 => {
                self.c = false;
                acl | pl
            }
            3 => {
                self.c = false;
                acl ^ pl
            }
            4 => {
                let (r, c) = acl.overflowing_add(pl);
                self.c = c;
                self.v |= (acl as i32).checked_add(pl as i32).is_none();
                r
            }
            5 => {
                // C is the borrow
                let (r, c) = acl.overflowing_sub(pl);
                self.c = c;
                self.v |= (acl as i32).checked_sub(pl as i32).is_none();
                r
            }
            6 => {
                let sum = self.a + self.p;
                let r = sum & MASK48;
                self.c = sum >> 48 != 0;
                let sign = |x: u64| x >> 47 & 1;
                self.v |= sign(self.a) == sign(self.p) && sign(r) != sign(self.a);
                self.s = sign(r) != 0;
                self.z = r == 0;
                self.alu = r;
                return;
            }
            8 => {
                self.c = acl & 1 != 0;
                ((acl as i32) >> 1) as u32
            }
            9 => {
                self.c = acl & 1 != 0;
                acl.rotate_right(1)
            }
            10 => {
                self.c = acl >> 31 != 0;
                acl << 1
            }
            11 => {
                self.c = acl >> 31 != 0;
                acl.rotate_left(1)
            }
            15 => {
                self.c = acl >> 24 & 1 != 0;
                acl.rotate_left(8)
            }
            // 7 and 12-14 are not assigned: no operation
            _ => return,
        };
        self.s = r32 >> 31 != 0;
        self.z = r32 == 0;
        self.alu = high | r32 as u64;
    }

    /// MVI (pp.120-131): bits 29-26 the destination, bit 25 conditional; the immediate is 25
    /// bits (unconditional) or 19 bits (conditional), sign-extended. MVI to PC saves the
    /// address of the next instruction in TOP and jumps after it (p.122).
    fn mvi(&mut self, op: u32) {
        let v = if op & 1 << 25 != 0 {
            if !self.condition(op >> 19) {
                return;
            }
            sext(op & 0x7FFFF, 19)
        } else {
            sext(op & 0x1FF_FFFF, 25)
        };
        match op >> 26 & 15 {
            d @ 0..=3 => {
                let r = d as usize;
                self.data[r][self.ct[r] as usize] = v;
                self.ct[r] = (self.ct[r] + 1) & 63;
            }
            4 => self.rx = v,
            5 => self.p = (self.p & !0xFFFF_FFFF) | v as u64,
            6 => self.ra0 = v,
            7 => self.wa0 = v,
            10 => self.lop = v as u16 & 0xFFF,
            12 => {
                self.top = self.pc;
                self.pending_jump = Some(v as u8);
            }
            _ => {}
        }
    }

    /// DMA and DMAH (pp.87-88, 132-140): bits 17-15 the add value, 14 hold (DMAH), 13 the
    /// count from data RAM (bits 2-0) instead of the immediate (bits 7-0), 12 the direction
    /// (0 = D0 bus to DSP, 1 = DSP to D0 bus), 10-8 the RAM (4 = program RAM, inward only).
    ///
    /// Executed at once, inside the instruction (our choice): T0 is set and cleared within it.
    /// RA0/WA0 hold long-word addresses (p.79). The add value counts 32-bit units on the
    /// A-bus and work RAM, and 16-bit units on the B-bus, where a long word goes out as two
    /// 16-bit writes that far apart (p.134, p.136; ST-210 No.27's 010B for B-bus reads is then
    /// contiguous). Without hold, RA0/WA0 and TN0 end at their final values; with hold they
    /// keep the starting ones. A count of 0 transfers nothing. Program RAM is loaded from
    /// address 0 (our choice; the manual does not say where).
    fn dma(&mut self, op: u32, bus: &mut dyn DspBus) {
        let add = DMA_ADD[(op >> 15 & 7) as usize];
        let hold = op & 1 << 14 != 0;
        let outward = op & 1 << 12 != 0;
        let count = if op & 1 << 13 != 0 {
            let (v, i) = self.ram_source(op & 7);
            if let Some(r) = i {
                self.ct[r] = (self.ct[r] + 1) & 63;
            }
            v
        } else {
            op & 0xFF
        };
        let start = if outward { self.wa0 } else { self.ra0 };
        let mut byte = (start << 2) & 0x07FF_FFFF;
        let b_bus = (0x05A0_0000..0x0600_0000).contains(&byte);
        let unit = if b_bus { 2 } else { 4 };
        let ram = (op >> 8 & 7) as usize;
        self.t0 = true;
        let mut prg = 0u8;
        for _ in 0..count {
            if outward {
                let r = ram & 3;
                let v = self.data[r][self.ct[r] as usize];
                self.ct[r] = (self.ct[r] + 1) & 63;
                if b_bus {
                    bus.write16(byte, (v >> 16) as u16);
                    bus.write16(byte.wrapping_add(2 * add), v as u16);
                    byte = byte.wrapping_add(4 * add);
                } else {
                    bus.write32(byte, v);
                    byte = byte.wrapping_add(4 * add);
                }
            } else {
                let v = bus.read32(byte);
                byte = byte.wrapping_add(unit * add);
                if ram & 4 != 0 {
                    self.prog[prg as usize] = v;
                    prg = prg.wrapping_add(1);
                } else {
                    let r = ram & 3;
                    self.data[r][self.ct[r] as usize] = v;
                    self.ct[r] = (self.ct[r] + 1) & 63;
                }
            }
        }
        self.t0 = false;
        if hold {
            self.tn0 = count;
        } else {
            self.tn0 = 0;
            let end = (byte & 0x07FF_FFFF) >> 2;
            if outward {
                self.wa0 = end;
            } else {
                self.ra0 = end;
            }
        }
    }
}

crate::fields!(Dsp {
    pc,
    running,
    end_flag,
    paused,
    step_request,
    prog,
    data,
    ct,
    rx,
    ry,
    p,
    a,
    alu,
    ra0,
    wa0,
    tn0,
    lop,
    top,
    s,
    z,
    c,
    v,
    t0,
    pda,
    pending_jump,
    repeat
});

#[cfg(test)]
mod tests {
    use super::*;

    /// 64 KB of big-endian memory at address 0, plus a B-bus window at 05A00000h.
    struct Mem {
        ram: Vec<u8>,
        bbus: Vec<u8>,
        writes16: u32,
    }

    impl Mem {
        fn new() -> Mem {
            Mem { ram: vec![0; 0x1_0000], bbus: vec![0; 0x1000], writes16: 0 }
        }
        fn slot(&mut self, addr: u32) -> &mut [u8] {
            if addr >= 0x05A0_0000 { &mut self.bbus[(addr - 0x05A0_0000) as usize..] } else { &mut self.ram[addr as usize..] }
        }
        fn get(&mut self, addr: u32) -> u32 {
            u32::from_be_bytes(self.slot(addr)[..4].try_into().unwrap())
        }
        fn put(&mut self, addr: u32, v: u32) {
            self.slot(addr)[..4].copy_from_slice(&v.to_be_bytes());
        }
    }

    impl DspBus for Mem {
        fn read32(&mut self, addr: u32) -> u32 {
            self.get(addr)
        }
        fn write32(&mut self, addr: u32, v: u32) {
            self.put(addr, v)
        }
        fn write16(&mut self, addr: u32, v: u16) {
            self.writes16 += 1;
            self.slot(addr)[..2].copy_from_slice(&v.to_be_bytes());
        }
    }

    // ---- an assembler for the encodings of chapter 4 ----

    const END: u32 = 0xF000_0000;
    const ENDI: u32 = 0xF800_0000;
    const BTM: u32 = 0xE000_0000;
    const LPS: u32 = 0xE800_0000;

    /// Condition codes (bits 24-19).
    const Z: u32 = 0b100001;
    const NZ: u32 = 0b000001;
    const S: u32 = 0b100010;
    const NS: u32 = 0b000010;
    const C: u32 = 0b100100;
    const NC: u32 = 0b000100;
    const T0: u32 = 0b101000;
    const NT0: u32 = 0b001000;
    const ZS: u32 = 0b100011;
    const NZS: u32 = 0b000011;

    /// ALU codes (bits 29-26).
    mod alu {
        pub const AND: u32 = 1;
        pub const OR: u32 = 2;
        pub const XOR: u32 = 3;
        pub const ADD: u32 = 4;
        pub const SUB: u32 = 5;
        pub const AD2: u32 = 6;
        pub const SR: u32 = 8;
        pub const RR: u32 = 9;
        pub const SL: u32 = 10;
        pub const RL: u32 = 11;
        pub const RL8: u32 = 15;
    }

    /// D1 destinations (bits 11-8) and sources (bits 3-0).
    mod d {
        pub const MC0: u32 = 0;
        pub const MC1: u32 = 1;
        pub const MC2: u32 = 2;
        pub const RX: u32 = 4;
        pub const PL: u32 = 5;
        pub const RA0: u32 = 6;
        pub const WA0: u32 = 7;
        pub const LOP: u32 = 10;
        pub const TOP: u32 = 11;
        pub const CT0: u32 = 12;
        pub const CT1: u32 = 13;
        pub const CT2: u32 = 14;
        pub const CT3: u32 = 15;
        pub const M0: u32 = 0;
        pub const MS0: u32 = 4; // MC0 as a source
        pub const ALL: u32 = 9;
        pub const ALH: u32 = 10;
        // MVI destinations
        pub const PC: u32 = 12;
    }

    fn op(alu: u32) -> u32 {
        alu << 26
    }
    /// X bus: MOV [s],X with source `s` (3 bits).
    fn mov_x(s: u32) -> u32 {
        1 << 25 | s << 20
    }
    fn mov_mul_p() -> u32 {
        2 << 23
    }
    fn mov_p(s: u32) -> u32 {
        3 << 23 | s << 20
    }
    fn mov_y(s: u32) -> u32 {
        1 << 19 | s << 14
    }
    fn clr_a() -> u32 {
        1 << 17
    }
    fn mov_alu_a() -> u32 {
        2 << 17
    }
    fn mov_a(s: u32) -> u32 {
        3 << 17 | s << 14
    }
    fn mov_simm(imm: i8, dst: u32) -> u32 {
        1 << 12 | dst << 8 | imm as u8 as u32
    }
    fn mov_sd(src: u32, dst: u32) -> u32 {
        3 << 12 | dst << 8 | src
    }
    fn mvi(imm: i32, dst: u32) -> u32 {
        0x8000_0000 | dst << 26 | imm as u32 & 0x1FF_FFFF
    }
    fn mvi_if(imm: i32, dst: u32, cond: u32) -> u32 {
        0x8000_0000 | dst << 26 | 1 << 25 | cond << 19 | imm as u32 & 0x7FFFF
    }
    fn jmp(to: u8) -> u32 {
        0xD000_0000 | to as u32
    }
    fn jmp_if(cond: u32, to: u8) -> u32 {
        0xD000_0000 | 1 << 25 | cond << 19 | to as u32
    }
    /// DMA: `add` index (bits 17-15), hold, count from RAM, outward, RAM.
    fn dma(add: u32, hold: bool, from_ram: bool, outward: bool, ram: u32, count: u32) -> u32 {
        0xC000_0000 | add << 15 | (hold as u32) << 14 | (from_ram as u32) << 13 | (outward as u32) << 12 | ram << 8 | count
    }

    /// Loads `prog` through PPAF/PPD as the CPU would (pp.34-35), then starts it at 0.
    fn load(prog: &[u32]) -> Dsp {
        let mut d = Dsp::default();
        d.write_ppaf(ppaf::LE);
        for &w in prog {
            d.write_ppd(w);
        }
        d
    }

    fn start(d: &mut Dsp) {
        d.write_ppaf(ppaf::LE | ppaf::EX);
    }

    fn run(prog: &[u32]) -> (Dsp, Mem, bool) {
        let mut d = load(prog);
        start(&mut d);
        let mut m = Mem::new();
        let ended = d.run(1000, &mut m);
        (d, m, ended)
    }

    /// Runs `alu` on ACL=a, PL=p (set through the D1 bus and MVI) and moves the result to A.
    fn alu_on(code: u32, a: u32, p: u32) -> Dsp {
        let mut d = load(&[op(code) | mov_alu_a(), END]);
        d.a = a as u64;
        d.p = p as u64;
        start(&mut d);
        d.run(10, &mut Mem::new());
        d
    }

    #[test]
    fn logic_ops_set_s_z_and_clear_c() {
        let d = alu_on(alu::AND, 0xF0F0_1234, 0x8F0F_FFFF);
        assert_eq!(d.a, 0x8000_1234);
        assert!(d.s && !d.z && !d.c);
        let d = alu_on(alu::OR, 0x0000_00F0, 0x0000_000F);
        assert_eq!(d.a, 0xFF);
        assert!(!d.s && !d.z);
        let d = alu_on(alu::XOR, 0x1234_5678, 0x1234_5678);
        assert_eq!(d.a, 0);
        assert!(d.z && !d.s && !d.c);
    }

    #[test]
    fn add_and_sub_carry_and_overflow() {
        let d = alu_on(alu::ADD, 0xFFFF_FFFF, 1);
        assert_eq!(d.a as u32, 0);
        assert!(d.c && d.z && !d.v);
        let d = alu_on(alu::ADD, 0x7FFF_FFFF, 1);
        assert_eq!(d.a as u32, 0x8000_0000);
        assert!(!d.c && d.s && d.v);
        let d = alu_on(alu::SUB, 5, 7);
        assert_eq!(d.a as u32, 0xFFFF_FFFE);
        assert!(d.c && d.s && !d.v);
        let d = alu_on(alu::SUB, 0x8000_0000, 1);
        assert_eq!(d.a as u32, 0x7FFF_FFFF);
        assert!(!d.c && d.v && !d.s);
    }

    #[test]
    fn ad2_is_48_bits() {
        let mut d = load(&[op(alu::AD2) | mov_alu_a(), END]);
        d.a = 0x0000_FFFF_FFFF;
        d.p = 0x0000_0000_0001;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!(d.a, 0x0001_0000_0000);
        assert!(!d.c && !d.z && !d.s && !d.v);
        // carry out of bit 47
        let mut d = load(&[op(alu::AD2) | mov_alu_a(), END]);
        d.a = 0xFFFF_FFFF_FFFF;
        d.p = 1;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!(d.a, 0);
        assert!(d.c && d.z);
        // signed overflow at 48 bits
        let mut d = load(&[op(alu::AD2) | mov_alu_a(), END]);
        d.a = 0x7FFF_FFFF_FFFF;
        d.p = 1;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!(d.a, 0x8000_0000_0000);
        assert!(d.v && d.s);
    }

    #[test]
    fn shifts_and_rotates() {
        let d = alu_on(alu::SR, 0x8000_0003, 0);
        assert_eq!(d.a as u32, 0xC000_0001);
        assert!(d.c && d.s);
        let d = alu_on(alu::RR, 0x0000_0001, 0);
        assert_eq!(d.a as u32, 0x8000_0000);
        assert!(d.c && d.s);
        let d = alu_on(alu::SL, 0x8000_0001, 0);
        assert_eq!(d.a as u32, 2);
        assert!(d.c && !d.s);
        let d = alu_on(alu::RL, 0x8000_0001, 0);
        assert_eq!(d.a as u32, 3);
        assert!(d.c);
        let d = alu_on(alu::RL8, 0x0100_0000, 0);
        assert_eq!(d.a as u32, 1);
        assert!(d.c);
        let d = alu_on(alu::RL8, 0x1234_5678, 0);
        assert_eq!(d.a as u32, 0x3456_7812);
        assert!(!d.c);
    }

    #[test]
    fn alu_nop_keeps_flags_and_output() {
        let mut d = load(&[op(alu::XOR) | mov_alu_a(), mov_alu_a(), END]);
        d.a = 7;
        d.p = 7;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert!(d.z);
        assert_eq!(d.a, 0);
    }

    #[test]
    fn v_is_sticky_until_ppaf_is_read() {
        let mut d = load(&[op(alu::ADD), op(alu::ADD), END]);
        d.a = 0x7FFF_FFFF;
        d.p = 1;
        start(&mut d);
        let mut m = Mem::new();
        d.run(1, &mut m);
        assert!(d.v);
        d.p = 0;
        d.run(1, &mut m);
        assert!(d.v, "a later operation without overflow leaves V set");
        let r = d.read_ppaf();
        assert_ne!(r & ppaf::V, 0);
        assert!(!d.v);
    }

    #[test]
    fn parallel_buses_and_the_multiplier() {
        // RAM0 = [3, -4], RAM1 = [10]
        let mut d = load(&[
            // RX <- M0 (CT0++), RY <- M1
            mov_x(4) | mov_y(1),
            // RX <- M0 (CT0++); P <- old RX * RY = 3 * 10
            mov_x(4) | mov_mul_p(),
            // P <- RX * RY = -4 * 10, A <- 0 ... then ALU: ADD of ACL and PL in one go
            mov_mul_p() | clr_a(),
            op(alu::ADD) | mov_alu_a(),
            END,
        ]);
        d.data[0][0] = 3;
        d.data[0][1] = (-4i32) as u32;
        d.data[1][0] = 10;
        start(&mut d);
        let mut m = Mem::new();
        d.run(1, &mut m);
        assert_eq!((d.rx, d.ry, d.ct[0], d.ct[1]), (3, 10, 1, 0));
        d.run(1, &mut m);
        assert_eq!(d.rx as i32, -4);
        assert_eq!(d.p, 30);
        d.run(1, &mut m);
        assert_eq!(d.p, (-40i64) as u64 & MASK48, "48-bit product, PH sign-filled");
        assert_eq!(d.a, 0);
        d.run(2, &mut m);
        assert_eq!(d.a as u32 as i32, -40);
    }

    #[test]
    fn x_and_y_ram_moves_sign_extend() {
        let mut d = load(&[mov_p(1) | mov_a(2), END]);
        d.data[1][0] = 0x8000_0000;
        d.data[2][0] = 0x7FFF_FFFF;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!(d.p, 0xFFFF_8000_0000);
        assert_eq!(d.a, 0x0000_7FFF_FFFF);
        assert_eq!(d.ct, [0; 4], "M1/M2 do not count");
    }

    #[test]
    fn d1_bus_moves() {
        let (d, _, _) = run(&[
            mov_simm(-2, d::RX),
            mov_simm(5, d::CT2),
            mov_simm(0x11, d::MC2),
            mov_simm(0x22, d::MC2),
            mov_simm(9, d::LOP),
            mov_simm(0x30, d::TOP),
            mov_simm(1, d::RA0),
            mov_simm(2, d::WA0),
            mov_simm(-1, d::PL),
            END,
        ]);
        assert_eq!(d.rx, 0xFFFF_FFFE);
        assert_eq!(d.data[2][5..7], [0x11, 0x22]);
        assert_eq!(d.ct[2], 7);
        assert_eq!((d.lop, d.top, d.ra0, d.wa0), (9, 0x30, 1, 2));
        assert_eq!(d.p, 0xFFFF_FFFF);

        // MOV [s],[d]: RAM to RAM, ALU low/high, CT writes
        let mut d = load(&[
            mov_sd(d::MS0, d::MC1),
            mov_sd(d::M0, d::RX),
            op(alu::AD2) | mov_sd(d::ALL, d::MC1),
            mov_sd(d::ALH, d::MC1),
            mov_simm(3, d::CT1) | mov_y(5),
            END,
        ]);
        d.data[0][0] = 0xAAAA_0001;
        d.data[0][1] = 0xBBBB_0002;
        d.a = 0x8000_0000_0000;
        d.p = 0x0000_1234_5678;
        start(&mut d);
        d.run(100, &mut Mem::new());
        assert_eq!(d.data[1][0], 0xAAAA_0001);
        assert_eq!(d.rx, 0xBBBB_0002, "M0 read at CT0 = 1 without counting");
        assert_eq!(d.ct[0], 1);
        assert_eq!(d.data[1][1], 0x1234_5678);
        assert_eq!(d.data[1][2], 0xFFFF_8000, "ALH sign-extended");
        assert_eq!(d.ct[1], 3, "the explicit CT write wins over MC1's count");
        assert_eq!(d.ry, 0, "MOV MC1,Y read data RAM1 at the old CT1 (3), unwritten");
    }

    #[test]
    fn mvi_unconditional_and_conditional() {
        let (d, _, _) = run(&[mvi(-0x100_0000, d::RX), mvi(0x00FF_FFFF, d::RA0), mvi(0x1234, d::MC0), mvi(0xFFF, d::LOP), END]);
        assert_eq!(d.rx, 0xFF00_0000);
        assert_eq!(d.ra0, 0x00FF_FFFF);
        assert_eq!(d.data[0][0], 0x1234);
        assert_eq!(d.ct[0], 1);
        assert_eq!(d.lop, 0xFFF);

        // each condition against a known flag state, taken (1) or not (0)
        let cases = [
            (Z, true, false, false, false, 1),
            (NZ, true, false, false, false, 0),
            (S, false, true, false, false, 1),
            (NS, false, true, false, false, 0),
            (C, false, false, true, false, 1),
            (NC, false, false, true, false, 0),
            (T0, false, false, false, false, 0),
            (NT0, false, false, false, false, 1),
            (ZS, false, true, false, false, 1),
            (ZS, false, false, false, false, 0),
            (NZS, false, false, false, false, 1),
            (NZS, true, false, false, false, 0),
        ];
        for (cond, z, s, c, t0, want) in cases {
            let mut d = load(&[mvi_if(1, d::RX, cond), END]);
            (d.z, d.s, d.c, d.t0) = (z, s, c, t0);
            d.rx = 0;
            start(&mut d);
            d.run(10, &mut Mem::new());
            assert_eq!(d.rx, want, "condition {cond:06b}");
        }
        // the conditional immediate is 19 bits, sign-extended
        let mut d = load(&[mvi_if(-5, d::PL, Z), END]);
        d.z = true;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!(d.p as u32, (-5i32) as u32);
    }

    #[test]
    fn jumps_run_the_prefetched_instruction() {
        let (d, _, _) = run(&[
            jmp(4),
            mov_simm(1, d::RX), // pre-fetched: runs
            mov_simm(2, d::RX), // skipped
            END,
            mov_simm(3, d::PL),
            END,
        ]);
        assert_eq!(d.rx, 1);
        assert_eq!(d.p as u32, 3);
        assert_eq!(d.pc, 6, "the PC stops after the END");

        // conditional: not taken falls through
        let (d, _, _) = run(&[op(alu::OR) | clr_a(), jmp_if(Z, 5), mov_simm(1, d::RX), mov_simm(2, d::PL), END]);
        // OR of ACL=0 and PL=0 sets Z
        assert_eq!((d.rx, d.p), (1, 0), "Z taken: the slot ran, the next one was skipped");
        let (d, _, _) = run(&[jmp_if(NZ, 5), mov_simm(1, d::RX), mov_simm(2, d::PL), END]);
        assert_eq!((d.rx, d.p), (1, 0));
        let mut d = load(&[jmp_if(C, 4), mov_simm(1, d::RX), mov_simm(2, d::PL), END, END]);
        d.c = false;
        start(&mut d);
        d.run(100, &mut Mem::new());
        assert_eq!((d.rx, d.p), (1, 2), "C clear: no jump");
    }

    #[test]
    fn btm_loops_lop_plus_one_times() {
        // TOP = 3, LOP = 4: the body (add 1 to RAM0 via ACL) runs 5 times, the slot after BTM
        // runs each time too
        let mut d = load(&[
            mvi(3, d::LOP),
            mov_simm(3, d::TOP),
            mvi(4, d::LOP),
            // 3: A <- A + PL(1)
            op(alu::ADD) | mov_alu_a(),
            BTM,
            mov_sd(d::ALL, d::MC1), // the slot: records A each pass
            END,
        ]);
        d.p = 1;
        start(&mut d);
        d.run(1000, &mut Mem::new());
        assert_eq!(d.a, 5);
        assert_eq!(d.data[1][..5], [1, 2, 3, 4, 5]);
        assert_eq!(d.lop, 0);
        assert!(!d.running);
    }

    #[test]
    fn lps_repeats_the_next_instruction() {
        let mut d = load(&[mvi(3, d::LOP), LPS, op(alu::ADD) | mov_alu_a(), END]);
        d.p = 2;
        start(&mut d);
        d.run(1000, &mut Mem::new());
        assert_eq!(d.a, 8, "LOP=3 runs it 4 times");
        // LOP = 0: once
        let mut d = load(&[LPS, op(alu::ADD) | mov_alu_a(), END]);
        d.p = 2;
        start(&mut d);
        d.run(1000, &mut Mem::new());
        assert_eq!(d.a, 2);
    }

    #[test]
    fn mvi_pc_is_a_subroutine_call() {
        // Figure 4.4 (p.90): LOP = 1, MVI to PC saves the return in TOP; BTM returns
        let (d, _, _) = run(&[
            mov_simm(1, d::LOP),
            mvi(5, d::PC),
            mov_simm(1, d::MC0), // runs before the call and again after the return
            END,
            END,
            // 5: the subroutine
            mov_simm(7, d::RX),
            BTM,
            mov_simm(2, d::MC0), // the slot after BTM
        ]);
        assert_eq!(d.top, 2);
        assert_eq!(d.rx, 7);
        assert_eq!(d.data[0][..3], [1, 2, 1]);
        assert_eq!(d.pc, 4);
    }

    #[test]
    fn dma_in_from_the_d0_bus() {
        let mut m = Mem::new();
        for i in 0..4 {
            m.put(0x1000 + i * 4, 0x100 + i);
        }
        let mut d = load(&[mov_simm(2, d::CT1), mvi(0x1000 >> 2, d::RA0), dma(1, false, false, false, 1, 4), END]);
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(d.data[1][2..6], [0x100, 0x101, 0x102, 0x103]);
        assert_eq!(d.ct[1], 6);
        assert_eq!(d.ra0, (0x1000 + 16) >> 2, "RA0 ends past the block");
        assert!(!d.t0);

        // add value 0: the same word four times; DMAH keeps RA0
        let mut d = load(&[mvi(0x1004 >> 2, d::RA0), dma(0, true, false, false, 0, 3), END]);
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(d.data[0][..3], [0x101; 3]);
        assert_eq!(d.ra0, 0x1004 >> 2);
        assert_eq!(d.tn0, 3);

        // the count from data RAM (MC2: counts CT2), into program RAM
        let mut d = load(&[mvi(0x1000 >> 2, d::RA0), dma(1, false, true, false, 4, 0b110), END]);
        d.data[2][0] = 2;
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(d.prog[..2], [0x100, 0x101]);
        assert_eq!(d.ct[2], 1);
    }

    #[test]
    fn dma_out_to_the_d0_bus() {
        let mut m = Mem::new();
        let mut d = load(&[mvi(0x2000 >> 2, d::WA0), dma(1, false, false, true, 3, 3), END]);
        d.data[3][..3].copy_from_slice(&[0xA, 0xB, 0xC]);
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!([m.get(0x2000), m.get(0x2004), m.get(0x2008)], [0xA, 0xB, 0xC]);
        assert_eq!(d.wa0, 0x200C >> 2);
        assert_eq!(d.ct[3], 3);

        // the B-bus: 16-bit halves 2N bytes apart (add value 1 = contiguous)
        let mut d = load(&[mvi(0x05A0_0000 >> 2, d::WA0), dma(1, false, false, true, 0, 2), END]);
        d.data[0][..2].copy_from_slice(&[0x1111_2222, 0x3333_4444]);
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(m.writes16, 4);
        assert_eq!([m.get(0x05A0_0000), m.get(0x05A0_0004)], [0x1111_2222, 0x3333_4444]);
        // add value 2 (index 2): halves 4 bytes apart, long words 8 apart
        let mut d = load(&[mvi(0x05A0_0100 >> 2, d::WA0), dma(2, false, false, true, 0, 1), END]);
        d.data[0][0] = 0xAAAA_BBBB;
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(m.get(0x05A0_0100) >> 16, 0xAAAA);
        assert_eq!(m.get(0x05A0_0104) >> 16, 0xBBBB);
        assert_eq!(d.wa0, 0x05A0_0108 >> 2);

        // reading the B-bus with add value 2 (ST-210 No.27) is contiguous
        m.put(0x05A0_0200, 1);
        m.put(0x05A0_0204, 2);
        let mut d = load(&[mvi(0x05A0_0200 >> 2, d::RA0), dma(2, false, false, false, 0, 2), END]);
        start(&mut d);
        d.run(100, &mut m);
        assert_eq!(d.data[0][..2], [1, 2]);
    }

    #[test]
    fn endi_raises_the_end_interrupt_once() {
        let (mut d, mut m, ended) = run(&[ENDI]);
        assert!(ended && d.end_flag && !d.running);
        // E still set: a second ENDI raises nothing (ST-210 No.26)
        d.write_ppaf(ppaf::LE | ppaf::EX);
        assert!(!d.run(10, &mut m));
        // reading PPAF clears E; then it fires again
        let r = d.read_ppaf();
        assert_ne!(r & ppaf::E, 0);
        assert_eq!(r & ppaf::EX, 0);
        assert_eq!(r & 0xFF, 1, "PC after the ENDI");
        assert_eq!(d.read_ppaf() & ppaf::E, 0);
        d.write_ppaf(ppaf::LE | ppaf::EX);
        assert!(d.run(10, &mut m));
        // END raises nothing
        let (d, _, ended) = run(&[END]);
        assert!(!ended && !d.end_flag);
    }

    #[test]
    fn ppaf_step_load_and_pause() {
        let mut d = load(&[mov_simm(1, d::RX), mov_simm(2, d::RX), mov_simm(3, d::RX), END]);
        let mut m = Mem::new();
        // LE loads the PC while stopped; ES runs one instruction
        d.write_ppaf(ppaf::LE | 1);
        assert_eq!(d.read_ppaf() & 0xFF, 1);
        d.write_ppaf(ppaf::ES);
        assert!(d.active());
        d.run(100, &mut m);
        assert_eq!(d.rx, 2);
        assert_eq!(d.pc, 2);
        assert!(!d.running);
        // EP pauses a running program; PR resumes it; LE is ignored while running
        d.write_ppaf(ppaf::EX);
        d.write_ppaf(ppaf::EX | ppaf::EP | ppaf::LE);
        assert!(!d.active());
        d.run(100, &mut m);
        assert_eq!((d.rx, d.pc), (2, 2));
        d.write_ppaf(ppaf::EX | ppaf::PR);
        d.run(100, &mut m);
        assert_eq!(d.rx, 3);
        assert!(!d.running);
        // EX = 0 stops a running program
        let mut d = load(&[jmp(0), 0]);
        start(&mut d);
        d.run(5, &mut m);
        assert!(d.running);
        d.write_ppaf(0);
        assert!(!d.running && !d.active());
    }

    #[test]
    fn data_and_program_ports_count_up() {
        let mut d = Dsp::default();
        d.write_ppaf(ppaf::LE | 0xFE);
        d.write_ppd(0x1111);
        d.write_ppd(0x2222);
        d.write_ppd(0x3333);
        assert_eq!((d.prog[0xFE], d.prog[0xFF], d.prog[0]), (0x1111, 0x2222, 0x3333));
        assert_eq!(d.pc, 1);
        // RAM2, address 62: wraps within the page
        d.write_pda(2 << 6 | 62);
        d.write_pdd(0xA);
        d.write_pdd(0xB);
        d.write_pdd(0xC);
        assert_eq!((d.data[2][62], d.data[2][63], d.data[2][0]), (0xA, 0xB, 0xC));
        d.write_pda(2 << 6 | 62);
        assert_eq!([d.read_pdd(), d.read_pdd(), d.read_pdd()], [0xA, 0xB, 0xC]);
        // prohibited while running: ignored
        d.write_ppaf(ppaf::EX);
        d.write_pdd(0xFF);
        d.write_ppd(0xFF);
        assert_eq!(d.read_pdd(), 0);
        assert_eq!(d.prog[1], 0);
    }

    #[test]
    fn unassigned_codes_do_nothing() {
        let (d, _, _) = run(&[0x4000_0000, op(7) | op(0), op(12), mov_simm(1, d::RX), END]);
        assert_eq!(d.rx, 1);
        assert!(!d.z && !d.s && !d.c);
    }

    #[test]
    fn ct_counts_once_when_two_buses_use_one_ram() {
        let mut d = load(&[mov_x(4) | mov_a(4), END]);
        d.data[0][0] = 9;
        start(&mut d);
        d.run(10, &mut Mem::new());
        assert_eq!((d.rx, d.a, d.ct[0]), (9, 9, 1));
    }

    #[test]
    fn mc_destinations_and_ct_registers() {
        let (d, _, _) =
            run(&[mov_simm(63, d::CT0), mov_simm(5, d::MC0), mov_simm(1, d::CT1), mov_simm(2, d::CT3), mov_simm(4, d::MC1), END]);
        assert_eq!(d.data[0][63], 5);
        assert_eq!(d.ct[0], 0, "CT wraps at 64");
        assert_eq!(d.data[1][1], 4);
        assert_eq!(d.ct, [0, 2, 0, 2]);
        // the remaining D1 codes: MC2 and CT2 exercised for completeness
        let (d, _, _) = run(&[mov_simm(10, d::CT2), mov_simm(-1, d::MC2), END]);
        assert_eq!((d.data[2][10], d.ct[2]), (0xFFFF_FFFF, 11));
    }
}
