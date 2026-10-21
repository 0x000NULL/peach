//! Executing one SH-2 instruction: the 142 forms of the SH-1/SH-2 Programming Manual §6 (notes
//! `sh2-isa.md` §2, with its page citations), decoded by the opcode map of Table A.51 (p.289).
//! `addr` is the instruction's own address; `self.pc` already points past it (or at the branch
//! target, inside a delay slot). Extra execution states beyond the one `step` counts are added
//! here from the manual's state counts (no contention modelled yet).

use super::{M, Q, S, SR_MASK, Sh2, Sh2Bus, T, vector};

#[inline]
fn n(op: u16) -> usize {
    (op >> 8 & 15) as usize
}
#[inline]
fn m(op: u16) -> usize {
    (op >> 4 & 15) as usize
}
#[inline]
fn d4(op: u16) -> u32 {
    (op & 15) as u32
}
#[inline]
fn d8(op: u16) -> u32 {
    (op & 0xFF) as u32
}
#[inline]
fn s8(op: u16) -> u32 {
    op as u8 as i8 as i32 as u32
}
#[inline]
fn s12(op: u16) -> u32 {
    (((op & 0xFFF) << 4) as i16 >> 4) as i32 as u32
}

/// Instructions that rewrite the PC, illegal in a delay slot (p.50, p.52, SH7604 §4.5).
pub fn changes_pc(op: u16) -> bool {
    match op >> 12 {
        0x0 => matches!(op & 0xFF, 0x03 | 0x23) || matches!(op, 0x000B | 0x002B),
        0x4 => matches!(op & 0xFF, 0x0B | 0x2B),
        0x8 => matches!(op >> 8 & 15, 0x9 | 0xB | 0xD | 0xF),
        0xA | 0xB => true,
        0xC => op >> 8 & 15 == 0x3,
        _ => false,
    }
}

/// Delayed branches: their slot runs in the same step (p.50).
pub fn is_delayed(op: u16) -> bool {
    match op >> 12 {
        0x0 => matches!(op & 0xFF, 0x03 | 0x23) || matches!(op, 0x000B | 0x002B),
        0x4 => matches!(op & 0xFF, 0x0B | 0x2B),
        0x8 => matches!(op >> 8 & 15, 0xD | 0xF),
        0xA | 0xB => true,
        _ => false,
    }
}

/// Addresses the other CPU can change or see, so a CPU ahead of it must not touch them before
/// it catches up (docs/M1-SYNC.md): the cache-through area (A31-A29 = 001), where the CPUs
/// share memory and reach MINIT/SINIT, the SMPC and the SCU; the same devices reached through
/// the cached area (everything there but the BIOS ROM and both work RAMs); and the FRT's
/// registers, whose capture flag and ICR the other CPU sets.
#[inline]
pub fn shared(a: u32) -> bool {
    match a >> 29 {
        1 => true,
        0 => !matches!((a & 0x07FF_FFFF) >> 16, 0x000..=0x00F | 0x020..=0x02F | 0x600..=0x7FF),
        7 => a & 0xFFFF_FFF0 == 0xFFFF_FE10,
        _ => false,
    }
}

/// Unassigned codes (Table A.51; blank cells are general illegal instructions, p.52).
pub fn is_illegal(op: u16) -> bool {
    match op >> 12 {
        0x0 => match op & 15 {
            0x2 => op >> 4 & 15 > 2,
            0x3 => !matches!(op >> 4 & 15, 0 | 2),
            0x4..=0x7 | 0xC..=0xF => false,
            0x8 => !matches!(op, 0x0008 | 0x0018 | 0x0028),
            0x9 => !(matches!(op, 0x0009 | 0x0019) || op & 0xF0FF == 0x0029),
            0xA => op >> 4 & 15 > 2,
            0xB => !matches!(op, 0x000B | 0x001B | 0x002B),
            _ => true,
        },
        0x2 => op & 15 == 3,
        0x3 => matches!(op & 15, 1 | 9),
        0x4 => match op & 15 {
            0xC | 0xD => true,
            0xF => false,
            0x4 => !matches!(op >> 4 & 15, 0 | 2),
            0x0 | 0x1 | 0x2 | 0x3 | 0x5 | 0x6 | 0x7 | 0x8 | 0x9 | 0xA | 0xB | 0xE => op >> 4 & 15 > 2,
            _ => true,
        },
        0x8 => matches!(op >> 8 & 15, 2 | 3 | 6 | 7 | 0xA | 0xC | 0xE),
        0xF => true,
        _ => false,
    }
}

/// The addresses the yield judge looks at, by addressing mode (`access`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    /// @(R0,Rn)
    RnR0,
    /// @(R0,Rm)
    RmR0,
    /// MAC: @Rn+ and @Rm+
    RnRm,
    /// @(disp,Rn), longword
    RnDisp4,
    /// @Rn or @-Rn (group 2's stores: both are looked at)
    RnOrPreDec,
    /// @-Rn
    PreDec,
    /// @Rn+, @Rn
    Rn,
    /// TAS.B: always cache-through (p237)
    Always,
    /// @(disp,Rm), longword
    RmDisp4,
    /// @Rm, @Rm+
    Rm,
    /// @(disp,Rm), byte or word
    RmDisp2,
    /// @(disp,PC)
    Pc,
    /// @(disp,GBR)
    Gbr,
    /// @(R0,GBR)
    GbrR0,
}

/// The yield judge's addressing mode of `op`, from the opcode alone (no register is read): None
/// when it has no memory access to judge (M6). `Sh2::op_touches_shared` decodes through it, so
/// an opcode it rules out is judged false whatever the registers.
pub fn access(op: u16) -> Option<Access> {
    use Access::*;
    Some(match op >> 12 {
        0x0 => match op & 15 {
            0x4..=0x6 => RnR0,
            0xC..=0xE => RmR0,
            0xF => RnRm,
            _ => return None,
        },
        0x1 => RnDisp4,
        0x2 if matches!(op & 15, 0x0..=0x2 | 0x4..=0x6) => RnOrPreDec,
        0x4 => match op & 15 {
            0x2 | 0x3 => PreDec,
            0x6 | 0x7 => Rn,
            0xB if op >> 4 & 15 == 1 => Always,
            0xF => RnRm,
            _ => return None,
        },
        0x5 => RmDisp4,
        0x6 if matches!(op & 15, 0x0..=0x2 | 0x4..=0x6) => Rm,
        0x8 if matches!(op >> 8 & 15, 0x0 | 0x1 | 0x4 | 0x5) => RmDisp2,
        0x9 | 0xD => Pc,
        0xC => match op >> 8 & 15 {
            0x0..=0x2 | 0x4..=0x6 => Gbr,
            0xC..=0xF => GbrR0,
            _ => return None,
        },
        _ => return None,
    })
}

/// Whether `op` has a memory access for the yield judge (`access`).
pub fn op_accesses_memory(op: u16) -> bool {
    access(op).is_some()
}

/// Whether the yield judge (`Sh2::touches_shared`) has anything to judge for `op` (M6): a memory
/// access (`op_accesses_memory`), or a delayed branch (judged by its slot). Built once from those
/// two, a bit per opcode.
pub fn may_touch_shared(op: u16) -> bool {
    static TABLE: std::sync::OnceLock<Box<[u64; 1024]>> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = Box::new([0u64; 1024]);
        for op in 0..=u16::MAX {
            if is_delayed(op) || op_accesses_memory(op) {
                t[op as usize >> 6] |= 1 << (op & 63);
            }
        }
        t
    });
    t[op as usize >> 6] & 1 << (op & 63) != 0
}

impl Sh2 {
    /// True when `op` (at `addr`) reads or writes something the other CPU can change or see
    /// (`shared`). TAS.B always reads cache-through (p237). A delayed branch is judged with its
    /// slot (`slot`, the instruction at `addr + 2`), since both run in one step.
    pub(super) fn touches_shared(&self, op: u16, addr: u32, slot: impl FnOnce() -> u16) -> bool {
        if is_delayed(op) {
            // RTE's slot runs after R15 is popped; a stack in shared memory is not modelled
            return self.op_touches_shared(slot(), addr.wrapping_add(2));
        }
        self.op_touches_shared(op, addr)
    }

    pub(super) fn op_touches_shared(&self, op: u16, addr: u32) -> bool {
        // the addressing mode first, from the opcode alone: no memory access, nothing to judge
        let Some(a) = access(op) else { return false };
        let r = &self.r;
        let (rn, rm) = (r[n(op)], r[m(op)]);
        let through = shared;
        match a {
            Access::RnR0 => through(rn.wrapping_add(r[0])),
            Access::RmR0 => through(rm.wrapping_add(r[0])),
            Access::RnRm => through(rn) || through(rm),
            Access::RnDisp4 => through(rn.wrapping_add(d4(op) * 4)),
            Access::RnOrPreDec => through(rn.wrapping_sub(4)) | through(rn),
            Access::PreDec => through(rn.wrapping_sub(4)),
            Access::Rn => through(rn),
            Access::Always => true,
            Access::RmDisp4 => through(rm.wrapping_add(d4(op) * 4)),
            Access::Rm => through(rm),
            Access::RmDisp2 => through(rm.wrapping_add(d4(op) * 2)),
            Access::Pc => through(addr.wrapping_add(4).wrapping_add(d8(op) * 4)),
            Access::Gbr => through(self.gbr.wrapping_add(d8(op) * 4)),
            Access::GbrR0 => through(self.gbr.wrapping_add(r[0])),
        }
    }

    pub(super) fn execute<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32) {
        let (rn, rm) = (n(op), m(op));
        match op >> 12 {
            0x0 => self.group0(bus, op, addr, rn, rm),
            0x1 => {
                // MOV.L Rm,@(disp,Rn)
                let a = self.r[rn].wrapping_add(d4(op) * 4);
                self.write32(bus, a, self.r[rm]);
            }
            0x2 => self.group2(bus, op, addr, rn, rm),
            0x3 => self.group3(bus, op, addr, rn, rm),
            0x4 => self.group4(bus, op, addr, rn, rm),
            0x5 => {
                // MOV.L @(disp,Rm),Rn
                let a = self.r[rm].wrapping_add(d4(op) * 4);
                self.r[rn] = self.read32(bus, a);
            }
            0x6 => self.group6(bus, op, rn, rm),
            0x7 => self.r[rn] = self.r[rn].wrapping_add(s8(op)),
            0x8 => self.group8(bus, op, addr),
            0x9 => {
                // MOV.W @(disp,PC),Rn: no longword masking (p.111)
                let a = self.pc_of(addr).wrapping_add(d8(op) * 2);
                self.r[rn] = self.read16(bus, a) as i16 as i32 as u32;
            }
            0xA => {
                // BRA
                let target = addr.wrapping_add(4).wrapping_add(s12(op).wrapping_mul(2));
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            0xB => {
                // BSR: PR = address after the slot (p.65)
                let target = addr.wrapping_add(4).wrapping_add(s12(op).wrapping_mul(2));
                self.pr = addr.wrapping_add(4);
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            0xC => self.group_c(bus, op, addr),
            0xD => {
                // MOV.L @(disp,PC),Rn
                let a = (self.pc_of(addr) & !3).wrapping_add(d8(op) * 4);
                self.r[rn] = self.read32(bus, a);
            }
            0xE => self.r[rn] = s8(op),
            _ => self.illegal(bus, addr),
        }
    }

    fn illegal<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) {
        // the saved PC is the undefined instruction itself (Table 4.11)
        self.exception(bus, vector::GENERAL_ILLEGAL, addr);
    }

    fn group0<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32, rn: usize, rm: usize) {
        match op & 15 {
            0x2 => match op >> 4 & 15 {
                0 => self.r[rn] = self.sr,
                1 => self.r[rn] = self.gbr,
                2 => self.r[rn] = self.vbr,
                _ => return self.illegal(bus, addr),
            },
            0x3 => {
                let target = addr.wrapping_add(4).wrapping_add(self.r[rn]);
                match op >> 4 & 15 {
                    0 => self.pr = addr.wrapping_add(4), // BSRF
                    2 => {}                              // BRAF
                    _ => return self.illegal(bus, addr),
                }
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
                return;
            }
            0x4 => self.write8(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm] as u8),
            0x5 => self.write16(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm] as u16),
            0x6 => self.write32(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm]),
            0x7 => {
                self.macl = self.r[rn].wrapping_mul(self.r[rm]);
                self.cycles += 1;
            }
            0x8 => match op {
                0x0008 => self.sr &= !T,
                0x0018 => self.sr |= T,
                0x0028 => {
                    self.mach = 0;
                    self.macl = 0;
                }
                _ => return self.illegal(bus, addr),
            },
            0x9 => match op {
                0x0009 => {}
                0x0019 => self.sr &= !(M | Q | T),
                _ if op & 0xF0FF == 0x0029 => self.r[rn] = self.sr & T,
                _ => return self.illegal(bus, addr),
            },
            0xA => match op >> 4 & 15 {
                0 => self.r[rn] = self.mach,
                1 => self.r[rn] = self.macl,
                2 => self.r[rn] = self.pr,
                _ => return self.illegal(bus, addr),
            },
            0xB => match op {
                0x000B => {
                    // RTS
                    let target = self.pr;
                    self.cycles += 1;
                    self.delay_slot(bus, addr.wrapping_add(2), target);
                    return;
                }
                0x001B => {
                    // SLEEP: wakes through exception processing; the saved PC is the next
                    // instruction (CLEAN-ROOM "Choices on ambiguities")
                    self.sleeping = true;
                    self.cycles += 2;
                }
                0x002B => {
                    // RTE: PC from @R15, SR from @R15+4, then the slot (p.133)
                    let sp = self.r[15];
                    let target = self.read32(bus, sp);
                    let sr = self.read32(bus, sp.wrapping_add(4));
                    self.r[15] = sp.wrapping_add(8);
                    self.sr = sr & SR_MASK;
                    self.cycles += 3;
                    self.delay_slot(bus, addr.wrapping_add(2), target);
                    return;
                }
                _ => return self.illegal(bus, addr),
            },
            0xC => {
                let v = self.read8(bus, self.r[rm].wrapping_add(self.r[0]));
                self.r[rn] = v as i8 as i32 as u32;
            }
            0xD => {
                let v = self.read16(bus, self.r[rm].wrapping_add(self.r[0]));
                self.r[rn] = v as i16 as i32 as u32;
            }
            0xE => self.r[rn] = self.read32(bus, self.r[rm].wrapping_add(self.r[0])),
            0xF => self.mac_l(bus, rn, rm),
            _ => return self.illegal(bus, addr),
        }
        // STC / STS: no interrupt before the next instruction (Table 4.10)
        if matches!(op & 15, 0x2 | 0xA) {
            self.int_block = true;
        }
    }

    fn group2<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32, rn: usize, rm: usize) {
        let (vn, vm) = (self.r[rn], self.r[rm]);
        match op & 15 {
            0x0 => self.write8(bus, vn, vm as u8),
            0x1 => self.write16(bus, vn, vm as u16),
            0x2 => self.write32(bus, vn, vm),
            0x4 => {
                // the original Rm is stored even when m == n (p.107)
                self.write8(bus, vn.wrapping_sub(1), vm as u8);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(1);
                }
            }
            0x5 => {
                self.write16(bus, vn.wrapping_sub(2), vm as u16);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(2);
                }
            }
            0x6 => {
                self.write32(bus, vn.wrapping_sub(4), vm);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(4);
                }
            }
            0x7 => {
                // DIV0S
                let q = vn >> 31;
                let mm = vm >> 31;
                self.sr = (self.sr & !(Q | M | T)) | q << 8 | mm << 9 | (q ^ mm);
            }
            0x8 => self.set_t(vn & vm == 0),
            0x9 => self.r[rn] = vn & vm,
            0xA => self.r[rn] = vn ^ vm,
            0xB => self.r[rn] = vn | vm,
            0xC => {
                // CMP/STR: any byte equal (from the description and example, p.76)
                let t = vn ^ vm;
                let any = t & 0xFF00_0000 == 0 || t & 0x00FF_0000 == 0 || t & 0x0000_FF00 == 0 || t & 0xFF == 0;
                self.set_t(any);
            }
            0xD => self.r[rn] = vm << 16 | vn >> 16,
            0xE => self.macl = (vn as u16 as u32).wrapping_mul(vm as u16 as u32),
            0xF => self.macl = (vn as i16 as i32).wrapping_mul(vm as i16 as i32) as u32,
            _ => self.illegal(bus, addr),
        }
    }

    fn group3<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32, rn: usize, rm: usize) {
        let (vn, vm) = (self.r[rn], self.r[rm]);
        match op & 15 {
            0x0 => self.set_t(vn == vm),
            0x2 => self.set_t(vn >= vm),
            0x3 => self.set_t(vn as i32 >= vm as i32),
            0x4 => self.div1(rn, vm),
            0x5 => {
                let p = vn as u64 * vm as u64;
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
                self.cycles += 1;
            }
            0x6 => self.set_t(vn > vm),
            0x7 => self.set_t(vn as i32 > vm as i32),
            0x8 => self.r[rn] = vn.wrapping_sub(vm),
            0xA => {
                // SUBC
                let t = self.sr & T;
                let tmp1 = vn.wrapping_sub(vm);
                let r = tmp1.wrapping_sub(t);
                self.r[rn] = r;
                self.set_t(vn < tmp1 || tmp1 < r);
            }
            0xB => {
                // SUBV
                let (r, o) = (vn as i32).overflowing_sub(vm as i32);
                self.r[rn] = r as u32;
                self.set_t(o);
            }
            0xC => self.r[rn] = vn.wrapping_add(vm),
            0xD => {
                let p = (vn as i32 as i64) * (vm as i32 as i64);
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
                self.cycles += 1;
            }
            0xE => {
                // ADDC
                let t = self.sr & T;
                let tmp1 = vn.wrapping_add(vm);
                let r = tmp1.wrapping_add(t);
                self.r[rn] = r;
                self.set_t(vn > tmp1 || tmp1 > r);
            }
            0xF => {
                // ADDV
                let (r, o) = (vn as i32).overflowing_add(vm as i32);
                self.r[rn] = r as u32;
                self.set_t(o);
            }
            _ => self.illegal(bus, addr),
        }
    }

    /// DIV1 (p.80-81).
    fn div1(&mut self, rn: usize, vm: u32) {
        let old_q = self.sr & Q != 0;
        let mm = self.sr & M != 0;
        let mut q = self.r[rn] & 0x8000_0000 != 0;
        let mut v = self.r[rn] << 1 | (self.sr & T);
        let tmp0 = v;
        if old_q == mm {
            v = v.wrapping_sub(vm);
            let tmp1 = v > tmp0;
            q = if !mm { q != tmp1 } else { q == tmp1 };
        } else {
            v = v.wrapping_add(vm);
            let tmp1 = v < tmp0;
            q = if !mm { q != tmp1 } else { q == tmp1 };
        }
        self.r[rn] = v;
        let t = q == mm;
        self.sr = (self.sr & !(Q | T)) | (q as u32) << 8 | t as u32;
    }

    fn group4<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32, rn: usize, rm: usize) {
        let v = self.r[rn];
        let sub = op >> 4 & 15;
        match op & 15 {
            0x0 => match sub {
                0 | 2 => {
                    // SHLL / SHAL
                    self.set_t(v >> 31 != 0);
                    self.r[rn] = v << 1;
                }
                1 => {
                    // DT
                    let r = v.wrapping_sub(1);
                    self.r[rn] = r;
                    self.set_t(r == 0);
                }
                _ => self.illegal(bus, addr),
            },
            0x1 => match sub {
                0 => {
                    self.set_t(v & 1 != 0);
                    self.r[rn] = v >> 1;
                }
                1 => self.set_t(v as i32 >= 0),
                2 => {
                    self.set_t(v & 1 != 0);
                    self.r[rn] = (v as i32 >> 1) as u32;
                }
                _ => self.illegal(bus, addr),
            },
            0x2 | 0x3 => {
                // STS.L / STC.L: decrement, then write (p.146, p.148)
                let val = match (op & 15, sub) {
                    (2, 0) => self.mach,
                    (2, 1) => self.macl,
                    (2, 2) => self.pr,
                    (3, 0) => self.sr,
                    (3, 1) => self.gbr,
                    (3, 2) => self.vbr,
                    _ => return self.illegal(bus, addr),
                };
                let a = v.wrapping_sub(4);
                self.write32(bus, a, val);
                if !self.address_error {
                    self.r[rn] = a;
                }
                if op & 15 == 3 {
                    self.cycles += 1;
                }
                self.int_block = true;
            }
            0x4 => match sub {
                0 => {
                    self.set_t(v >> 31 != 0);
                    self.r[rn] = v.rotate_left(1);
                }
                2 => {
                    let t = self.sr & T;
                    self.set_t(v >> 31 != 0);
                    self.r[rn] = v << 1 | t;
                }
                _ => self.illegal(bus, addr),
            },
            0x5 => match sub {
                0 => {
                    self.set_t(v & 1 != 0);
                    self.r[rn] = v.rotate_right(1);
                }
                1 => self.set_t(v as i32 > 0),
                2 => {
                    let t = self.sr & T;
                    self.set_t(v & 1 != 0);
                    self.r[rn] = v >> 1 | t << 31;
                }
                _ => self.illegal(bus, addr),
            },
            0x6 | 0x7 => {
                // LDS.L / LDC.L @Rm+
                if sub > 2 {
                    return self.illegal(bus, addr);
                }
                let val = self.read32(bus, v);
                if self.address_error {
                    return;
                }
                self.r[rn] = v.wrapping_add(4);
                match (op & 15, sub) {
                    (6, 0) => self.mach = val,
                    (6, 1) => self.macl = val,
                    (6, _) => self.pr = val,
                    (_, 0) => self.sr = val & SR_MASK,
                    (_, 1) => self.gbr = val,
                    _ => self.vbr = val,
                }
                if op & 15 == 7 {
                    self.cycles += 2;
                }
                self.int_block = true;
            }
            0x8 | 0x9 => {
                let sh = match sub {
                    0 => 2,
                    1 => 8,
                    2 => 16,
                    _ => return self.illegal(bus, addr),
                };
                self.r[rn] = if op & 15 == 8 { v << sh } else { v >> sh };
            }
            0xA => {
                match sub {
                    0 => self.mach = v,
                    1 => self.macl = v,
                    2 => self.pr = v,
                    _ => return self.illegal(bus, addr),
                }
                self.int_block = true;
            }
            0xB => match sub {
                0 => {
                    // JSR
                    self.pr = addr.wrapping_add(4);
                    self.cycles += 1;
                    self.delay_slot(bus, addr.wrapping_add(2), v);
                }
                1 => {
                    // TAS.B: the read is always cache-through (p237); the write goes the normal way
                    let b = self.read8(bus, v | 0x2000_0000);
                    self.set_t(b == 0);
                    self.write8(bus, v, b | 0x80);
                    self.cycles += 3;
                }
                2 => {
                    // JMP
                    self.cycles += 1;
                    self.delay_slot(bus, addr.wrapping_add(2), v);
                }
                _ => self.illegal(bus, addr),
            },
            0xE => {
                match sub {
                    0 => self.sr = v & SR_MASK,
                    1 => self.gbr = v,
                    2 => self.vbr = v,
                    _ => return self.illegal(bus, addr),
                }
                self.int_block = true;
            }
            0xF => self.mac_w(bus, rn, rm),
            _ => self.illegal(bus, addr),
        }
    }

    /// MAC.W @Rm+,@Rn+ (p.102-103). With S=1: a saturating 32-bit accumulate in MACL (MACH is
    /// left alone; the manual's "MACH LSB set on overflow" is marked SH-1 in its pseudocode,
    /// CLEAN-ROOM "Choices on ambiguities"). With S=0: a 64-bit accumulate.
    fn mac_w<B: Sh2Bus>(&mut self, bus: &mut B, rn: usize, rm: usize) {
        let a = self.read16(bus, self.r[rn]) as i16 as i64;
        self.r[rn] = self.r[rn].wrapping_add(2);
        let b = self.read16(bus, self.r[rm]) as i16 as i64;
        self.r[rm] = self.r[rm].wrapping_add(2);
        let prod = a * b;
        if self.sr & S != 0 {
            let sum = self.macl as i32 as i64 + prod;
            self.macl = sum.clamp(i32::MIN as i64, i32::MAX as i64) as i32 as u32;
        } else {
            let acc = ((self.mach as u64) << 32 | self.macl as u64) as i64;
            let r = acc.wrapping_add(prod) as u64;
            self.mach = (r >> 32) as u32;
            self.macl = r as u32;
        }
        self.cycles += 2;
    }

    /// MAC.L @Rm+,@Rn+ (p.98-100). S=1 saturates the 64-bit sum to 48 bits, H'FFFF800000000000 to
    /// H'00007FFFFFFFFFFF, as the text states (the pseudocode's negative clamp value is taken as a
    /// misprint; CLEAN-ROOM "Choices on ambiguities").
    fn mac_l<B: Sh2Bus>(&mut self, bus: &mut B, rn: usize, rm: usize) {
        let a = self.read32(bus, self.r[rn]) as i32 as i64;
        self.r[rn] = self.r[rn].wrapping_add(4);
        let b = self.read32(bus, self.r[rm]) as i32 as i64;
        self.r[rm] = self.r[rm].wrapping_add(4);
        let prod = a * b;
        let acc = ((self.mach as u64) << 32 | self.macl as u64) as i64;
        let r = if self.sr & S != 0 {
            let acc48 = acc << 16 >> 16;
            (acc48 as i128 + prod as i128).clamp(-(1i128 << 47), (1i128 << 47) - 1) as i64
        } else {
            acc.wrapping_add(prod)
        } as u64;
        self.mach = (r >> 32) as u32;
        self.macl = r as u32;
        self.cycles += 2;
    }

    fn group6<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, rn: usize, rm: usize) {
        let vm = self.r[rm];
        match op & 15 {
            0x0 => self.r[rn] = self.read8(bus, vm) as i8 as i32 as u32,
            0x1 => self.r[rn] = self.read16(bus, vm) as i16 as i32 as u32,
            0x2 => self.r[rn] = self.read32(bus, vm),
            0x3 => self.r[rn] = vm,
            0x4..=0x6 => {
                let v = match op & 15 {
                    4 => self.read8(bus, vm) as i8 as i32 as u32,
                    5 => self.read16(bus, vm) as i16 as i32 as u32,
                    _ => self.read32(bus, vm),
                };
                if self.address_error {
                    return;
                }
                // with m == n the post-increment is suppressed (p.107-108)
                if rn != rm {
                    self.r[rm] = vm.wrapping_add(1 << ((op & 15) - 4));
                }
                self.r[rn] = v;
            }
            0x7 => self.r[rn] = !vm,
            0x8 => self.r[rn] = (vm & 0xFFFF_0000) | (vm & 0xFF) << 8 | (vm >> 8 & 0xFF),
            0x9 => self.r[rn] = vm.rotate_left(16),
            0xA => {
                // NEGC
                let t = self.sr & T;
                let temp = 0u32.wrapping_sub(vm);
                let r = temp.wrapping_sub(t);
                self.r[rn] = r;
                self.set_t(0 < temp || temp < r);
            }
            0xB => self.r[rn] = 0u32.wrapping_sub(vm),
            0xC => self.r[rn] = vm & 0xFF,
            0xD => self.r[rn] = vm & 0xFFFF,
            0xE => self.r[rn] = vm as i8 as i32 as u32,
            _ => self.r[rn] = vm as i16 as i32 as u32,
        }
    }

    fn group8<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32) {
        let rx = m(op);
        match op >> 8 & 15 {
            0x0 => self.write8(bus, self.r[rx].wrapping_add(d4(op)), self.r[0] as u8),
            0x1 => self.write16(bus, self.r[rx].wrapping_add(d4(op) * 2), self.r[0] as u16),
            0x4 => self.r[0] = self.read8(bus, self.r[rx].wrapping_add(d4(op))) as i8 as i32 as u32,
            0x5 => self.r[0] = self.read16(bus, self.r[rx].wrapping_add(d4(op) * 2)) as i16 as i32 as u32,
            0x8 => self.set_t(self.r[0] == s8(op)),
            0x9 | 0xB => {
                // BT / BF: not delayed; taken = 3 states (p.58, p.68)
                let want = op >> 8 & 15 == 0x9;
                if self.t() == want {
                    self.pc = addr.wrapping_add(4).wrapping_add(s8(op).wrapping_mul(2));
                    self.cycles += 2;
                }
            }
            0xD | 0xF => {
                // BT/S / BF/S: delayed when taken (2 states), 1 state otherwise
                let want = op >> 8 & 15 == 0xD;
                if self.t() == want {
                    let target = addr.wrapping_add(4).wrapping_add(s8(op).wrapping_mul(2));
                    self.cycles += 1;
                    self.delay_slot(bus, addr.wrapping_add(2), target);
                }
            }
            _ => self.illegal(bus, addr),
        }
    }

    fn group_c<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32) {
        let gbr = self.gbr;
        match op >> 8 & 15 {
            0x0 => self.write8(bus, gbr.wrapping_add(d8(op)), self.r[0] as u8),
            0x1 => self.write16(bus, gbr.wrapping_add(d8(op) * 2), self.r[0] as u16),
            0x2 => self.write32(bus, gbr.wrapping_add(d8(op) * 4), self.r[0]),
            0x3 => {
                // TRAPA: push SR and the next instruction's address (p.154)
                // `exception` adds 8 states: with step's 1, TRAPA's total is 8 (p.154) plus one
                self.exception(bus, d8(op), addr.wrapping_add(2));
            }
            0x4 => self.r[0] = self.read8(bus, gbr.wrapping_add(d8(op))) as i8 as i32 as u32,
            0x5 => self.r[0] = self.read16(bus, gbr.wrapping_add(d8(op) * 2)) as i16 as i32 as u32,
            0x6 => self.r[0] = self.read32(bus, gbr.wrapping_add(d8(op) * 4)),
            0x7 => self.r[0] = (self.pc_of(addr) & !3).wrapping_add(d8(op) * 4),
            0x8 => self.set_t(self.r[0] & d8(op) == 0),
            0x9 => self.r[0] &= d8(op),
            0xA => self.r[0] ^= d8(op),
            0xB => self.r[0] |= d8(op),
            0xC..=0xF => {
                let a = gbr.wrapping_add(self.r[0]);
                let b = self.read8(bus, a) as u32;
                let imm = d8(op);
                match op >> 8 & 15 {
                    0xC => self.set_t(b & imm == 0),
                    0xD => self.write8(bus, a, (b & imm) as u8),
                    0xE => self.write8(bus, a, (b ^ imm) as u8),
                    _ => self.write8(bus, a, (b | imm) as u8),
                }
                self.cycles += 2;
            }
            _ => unreachable!(),
        }
    }
}
