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

/// An instruction form: what `decode` makes of an opcode (M6). Operands (registers, displacements,
/// immediates) stay in the opcode; the form says only which of the 142 (and which control or
/// system register) it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Form {
    Illegal,
    // group 0
    StcSr,
    StcGbr,
    StcVbr,
    Bsrf,
    Braf,
    MovBStoreR0,
    MovWStoreR0,
    MovLStoreR0,
    MulL,
    Clrt,
    Sett,
    Clrmac,
    Nop,
    Div0u,
    Movt,
    StsMach,
    StsMacl,
    StsPr,
    Rts,
    Sleep,
    Rte,
    MovBLoadR0,
    MovWLoadR0,
    MovLLoadR0,
    MacL,
    // groups 1 and 5
    MovLStoreDisp,
    MovLLoadDisp,
    // group 2
    MovBStore,
    MovWStore,
    MovLStore,
    MovBStoreDec,
    MovWStoreDec,
    MovLStoreDec,
    Div0s,
    Tst,
    And,
    Xor,
    Or,
    CmpStr,
    Xtrct,
    MuluW,
    MulsW,
    // group 3
    CmpEq,
    CmpHs,
    CmpGe,
    Div1,
    DmuluL,
    CmpHi,
    CmpGt,
    Sub,
    Subc,
    Subv,
    Add,
    DmulsL,
    Addc,
    Addv,
    // group 4
    Shll,
    Dt,
    Shlr,
    CmpPz,
    Shar,
    StsLMach,
    StsLMacl,
    StsLPr,
    StcLSr,
    StcLGbr,
    StcLVbr,
    Rotl,
    Rotcl,
    Rotr,
    CmpPl,
    Rotcr,
    LdsLMach,
    LdsLMacl,
    LdsLPr,
    LdcLSr,
    LdcLGbr,
    LdcLVbr,
    Shll2,
    Shll8,
    Shll16,
    Shlr2,
    Shlr8,
    Shlr16,
    LdsMach,
    LdsMacl,
    LdsPr,
    Jsr,
    TasB,
    Jmp,
    LdcSr,
    LdcGbr,
    LdcVbr,
    MacW,
    // group 6
    MovBLoad,
    MovWLoad,
    MovLLoad,
    Mov,
    MovBLoadInc,
    MovWLoadInc,
    MovLLoadInc,
    Not,
    SwapB,
    SwapW,
    Negc,
    Neg,
    ExtuB,
    ExtuW,
    ExtsB,
    ExtsW,
    // group 7
    AddImm,
    // group 8
    MovBStoreDispR0,
    MovWStoreDispR0,
    MovBLoadDispR0,
    MovWLoadDispR0,
    CmpEqImm,
    Bt,
    Bf,
    BtS,
    BfS,
    // groups 9, A, B
    MovWPc,
    Bra,
    Bsr,
    // group C
    MovBStoreGbr,
    MovWStoreGbr,
    MovLStoreGbr,
    Trapa,
    MovBLoadGbr,
    MovWLoadGbr,
    MovLLoadGbr,
    Mova,
    TstImm,
    AndImm,
    XorImm,
    OrImm,
    TstB,
    AndB,
    XorB,
    OrB,
    // groups D, E
    MovLPc,
    MovImm,
}

/// The form of `op` by the opcode map of Table A.51 (p.289), the reference engine's decoder: the
/// nested match the interpreter has always dispatched by. `DECODE` is this function over every
/// opcode.
pub const fn decode(op: u16) -> Form {
    use Form::*;
    let sub = op >> 4 & 15;
    match op >> 12 {
        0x0 => match op & 15 {
            0x2 => match sub {
                0 => StcSr,
                1 => StcGbr,
                2 => StcVbr,
                _ => Illegal,
            },
            0x3 => match sub {
                0 => Bsrf,
                2 => Braf,
                _ => Illegal,
            },
            0x4 => MovBStoreR0,
            0x5 => MovWStoreR0,
            0x6 => MovLStoreR0,
            0x7 => MulL,
            0x8 => match op {
                0x0008 => Clrt,
                0x0018 => Sett,
                0x0028 => Clrmac,
                _ => Illegal,
            },
            0x9 => match op {
                0x0009 => Nop,
                0x0019 => Div0u,
                _ if op & 0xF0FF == 0x0029 => Movt,
                _ => Illegal,
            },
            0xA => match sub {
                0 => StsMach,
                1 => StsMacl,
                2 => StsPr,
                _ => Illegal,
            },
            0xB => match op {
                0x000B => Rts,
                0x001B => Sleep,
                0x002B => Rte,
                _ => Illegal,
            },
            0xC => MovBLoadR0,
            0xD => MovWLoadR0,
            0xE => MovLLoadR0,
            0xF => MacL,
            _ => Illegal,
        },
        0x1 => MovLStoreDisp,
        0x2 => match op & 15 {
            0x0 => MovBStore,
            0x1 => MovWStore,
            0x2 => MovLStore,
            0x4 => MovBStoreDec,
            0x5 => MovWStoreDec,
            0x6 => MovLStoreDec,
            0x7 => Div0s,
            0x8 => Tst,
            0x9 => And,
            0xA => Xor,
            0xB => Or,
            0xC => CmpStr,
            0xD => Xtrct,
            0xE => MuluW,
            0xF => MulsW,
            _ => Illegal,
        },
        0x3 => match op & 15 {
            0x0 => CmpEq,
            0x2 => CmpHs,
            0x3 => CmpGe,
            0x4 => Div1,
            0x5 => DmuluL,
            0x6 => CmpHi,
            0x7 => CmpGt,
            0x8 => Sub,
            0xA => Subc,
            0xB => Subv,
            0xC => Add,
            0xD => DmulsL,
            0xE => Addc,
            0xF => Addv,
            _ => Illegal,
        },
        0x4 => match (op & 15, sub) {
            (0x0, 0 | 2) => Shll,
            (0x0, 1) => Dt,
            (0x1, 0) => Shlr,
            (0x1, 1) => CmpPz,
            (0x1, 2) => Shar,
            (0x2, 0) => StsLMach,
            (0x2, 1) => StsLMacl,
            (0x2, 2) => StsLPr,
            (0x3, 0) => StcLSr,
            (0x3, 1) => StcLGbr,
            (0x3, 2) => StcLVbr,
            (0x4, 0) => Rotl,
            (0x4, 2) => Rotcl,
            (0x5, 0) => Rotr,
            (0x5, 1) => CmpPl,
            (0x5, 2) => Rotcr,
            (0x6, 0) => LdsLMach,
            (0x6, 1) => LdsLMacl,
            (0x6, 2) => LdsLPr,
            (0x7, 0) => LdcLSr,
            (0x7, 1) => LdcLGbr,
            (0x7, 2) => LdcLVbr,
            (0x8, 0) => Shll2,
            (0x8, 1) => Shll8,
            (0x8, 2) => Shll16,
            (0x9, 0) => Shlr2,
            (0x9, 1) => Shlr8,
            (0x9, 2) => Shlr16,
            (0xA, 0) => LdsMach,
            (0xA, 1) => LdsMacl,
            (0xA, 2) => LdsPr,
            (0xB, 0) => Jsr,
            (0xB, 1) => TasB,
            (0xB, 2) => Jmp,
            (0xE, 0) => LdcSr,
            (0xE, 1) => LdcGbr,
            (0xE, 2) => LdcVbr,
            (0xF, _) => MacW,
            _ => Illegal,
        },
        0x5 => MovLLoadDisp,
        0x6 => match op & 15 {
            0x0 => MovBLoad,
            0x1 => MovWLoad,
            0x2 => MovLLoad,
            0x3 => Mov,
            0x4 => MovBLoadInc,
            0x5 => MovWLoadInc,
            0x6 => MovLLoadInc,
            0x7 => Not,
            0x8 => SwapB,
            0x9 => SwapW,
            0xA => Negc,
            0xB => Neg,
            0xC => ExtuB,
            0xD => ExtuW,
            0xE => ExtsB,
            _ => ExtsW,
        },
        0x7 => AddImm,
        0x8 => match op >> 8 & 15 {
            0x0 => MovBStoreDispR0,
            0x1 => MovWStoreDispR0,
            0x4 => MovBLoadDispR0,
            0x5 => MovWLoadDispR0,
            0x8 => CmpEqImm,
            0x9 => Bt,
            0xB => Bf,
            0xD => BtS,
            0xF => BfS,
            _ => Illegal,
        },
        0x9 => MovWPc,
        0xA => Bra,
        0xB => Bsr,
        0xC => match op >> 8 & 15 {
            0x0 => MovBStoreGbr,
            0x1 => MovWStoreGbr,
            0x2 => MovLStoreGbr,
            0x3 => Trapa,
            0x4 => MovBLoadGbr,
            0x5 => MovWLoadGbr,
            0x6 => MovLLoadGbr,
            0x7 => Mova,
            0x8 => TstImm,
            0x9 => AndImm,
            0xA => XorImm,
            0xB => OrImm,
            0xC => TstB,
            0xD => AndB,
            0xE => XorB,
            _ => OrB,
        },
        0xD => MovLPc,
        0xE => MovImm,
        _ => Illegal,
    }
}

/// `decode` over every opcode, built at compile time (M6): the fast engine's dispatch, one load
/// instead of the nested match. 64 KB.
pub static DECODE: [Form; 0x10000] = {
    let mut t = [Form::Illegal; 0x10000];
    let mut i = 0;
    while i < 0x10000 {
        t[i] = decode(i as u16);
        i += 1;
    }
    t
};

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

    /// Runs `op` (at `addr`): its form from `DECODE`, or from `decode` itself in the reference
    /// engine, so the engine check compares the two.
    pub(super) fn execute<B: Sh2Bus>(&mut self, bus: &mut B, op: u16, addr: u32) {
        let f = if self.reference { decode(op) } else { DECODE[op as usize] };
        self.execute_form(bus, f, op, addr);
    }

    fn execute_form<B: Sh2Bus>(&mut self, bus: &mut B, f: Form, op: u16, addr: u32) {
        use Form::*;
        let (rn, rm) = (n(op), m(op));
        match f {
            Illegal => self.illegal(bus, addr),
            // group 0
            StcSr | StcGbr | StcVbr => {
                self.r[rn] = match f {
                    StcSr => self.sr,
                    StcGbr => self.gbr,
                    _ => self.vbr,
                };
                // STC / STS: no interrupt before the next instruction (Table 4.10)
                self.int_block = true;
            }
            Bsrf | Braf => {
                let target = addr.wrapping_add(4).wrapping_add(self.r[rn]);
                if f == Bsrf {
                    self.pr = addr.wrapping_add(4);
                }
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            MovBStoreR0 => self.write8(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm] as u8),
            MovWStoreR0 => self.write16(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm] as u16),
            MovLStoreR0 => self.write32(bus, self.r[rn].wrapping_add(self.r[0]), self.r[rm]),
            MulL => {
                self.macl = self.r[rn].wrapping_mul(self.r[rm]);
                self.cycles += 1;
            }
            Clrt => self.sr &= !T,
            Sett => self.sr |= T,
            Clrmac => {
                self.mach = 0;
                self.macl = 0;
            }
            Nop => {}
            Div0u => self.sr &= !(M | Q | T),
            Movt => self.r[rn] = self.sr & T,
            StsMach | StsMacl | StsPr => {
                self.r[rn] = match f {
                    StsMach => self.mach,
                    StsMacl => self.macl,
                    _ => self.pr,
                };
                self.int_block = true;
            }
            Rts => {
                let target = self.pr;
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            Sleep => {
                // wakes through exception processing; the saved PC is the next instruction
                // (CLEAN-ROOM "Choices on ambiguities")
                self.sleeping = true;
                self.cycles += 2;
            }
            Rte => {
                // PC from @R15, SR from @R15+4, then the slot (p.133)
                let sp = self.r[15];
                let target = self.read32(bus, sp);
                let sr = self.read32(bus, sp.wrapping_add(4));
                self.r[15] = sp.wrapping_add(8);
                self.sr = sr & SR_MASK;
                self.cycles += 3;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            MovBLoadR0 => {
                let v = self.read8(bus, self.r[rm].wrapping_add(self.r[0]));
                self.r[rn] = v as i8 as i32 as u32;
            }
            MovWLoadR0 => {
                let v = self.read16(bus, self.r[rm].wrapping_add(self.r[0]));
                self.r[rn] = v as i16 as i32 as u32;
            }
            MovLLoadR0 => self.r[rn] = self.read32(bus, self.r[rm].wrapping_add(self.r[0])),
            MacL => self.mac_l(bus, rn, rm),
            // groups 1 and 5
            MovLStoreDisp => {
                let a = self.r[rn].wrapping_add(d4(op) * 4);
                self.write32(bus, a, self.r[rm]);
            }
            MovLLoadDisp => {
                let a = self.r[rm].wrapping_add(d4(op) * 4);
                self.r[rn] = self.read32(bus, a);
            }
            // group 2
            MovBStore => self.write8(bus, self.r[rn], self.r[rm] as u8),
            MovWStore => self.write16(bus, self.r[rn], self.r[rm] as u16),
            MovLStore => self.write32(bus, self.r[rn], self.r[rm]),
            MovBStoreDec => {
                // the original Rm is stored even when m == n (p.107)
                let (vn, vm) = (self.r[rn], self.r[rm]);
                self.write8(bus, vn.wrapping_sub(1), vm as u8);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(1);
                }
            }
            MovWStoreDec => {
                let (vn, vm) = (self.r[rn], self.r[rm]);
                self.write16(bus, vn.wrapping_sub(2), vm as u16);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(2);
                }
            }
            MovLStoreDec => {
                let (vn, vm) = (self.r[rn], self.r[rm]);
                self.write32(bus, vn.wrapping_sub(4), vm);
                if !self.address_error {
                    self.r[rn] = vn.wrapping_sub(4);
                }
            }
            Div0s => {
                let q = self.r[rn] >> 31;
                let mm = self.r[rm] >> 31;
                self.sr = (self.sr & !(Q | M | T)) | q << 8 | mm << 9 | (q ^ mm);
            }
            Tst => self.set_t(self.r[rn] & self.r[rm] == 0),
            And => self.r[rn] &= self.r[rm],
            Xor => self.r[rn] ^= self.r[rm],
            Or => self.r[rn] |= self.r[rm],
            CmpStr => {
                // any byte equal (from the description and example, p.76)
                let t = self.r[rn] ^ self.r[rm];
                let any = t & 0xFF00_0000 == 0 || t & 0x00FF_0000 == 0 || t & 0x0000_FF00 == 0 || t & 0xFF == 0;
                self.set_t(any);
            }
            Xtrct => self.r[rn] = self.r[rm] << 16 | self.r[rn] >> 16,
            MuluW => self.macl = (self.r[rn] as u16 as u32).wrapping_mul(self.r[rm] as u16 as u32),
            MulsW => self.macl = (self.r[rn] as i16 as i32).wrapping_mul(self.r[rm] as i16 as i32) as u32,
            // group 3
            CmpEq => self.set_t(self.r[rn] == self.r[rm]),
            CmpHs => self.set_t(self.r[rn] >= self.r[rm]),
            CmpGe => self.set_t(self.r[rn] as i32 >= self.r[rm] as i32),
            Div1 => self.div1(rn, self.r[rm]),
            DmuluL => {
                let p = self.r[rn] as u64 * self.r[rm] as u64;
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
                self.cycles += 1;
            }
            CmpHi => self.set_t(self.r[rn] > self.r[rm]),
            CmpGt => self.set_t(self.r[rn] as i32 > self.r[rm] as i32),
            Sub => self.r[rn] = self.r[rn].wrapping_sub(self.r[rm]),
            Subc => {
                let (vn, vm) = (self.r[rn], self.r[rm]);
                let t = self.sr & T;
                let tmp1 = vn.wrapping_sub(vm);
                let r = tmp1.wrapping_sub(t);
                self.r[rn] = r;
                self.set_t(vn < tmp1 || tmp1 < r);
            }
            Subv => {
                let (r, o) = (self.r[rn] as i32).overflowing_sub(self.r[rm] as i32);
                self.r[rn] = r as u32;
                self.set_t(o);
            }
            Add => self.r[rn] = self.r[rn].wrapping_add(self.r[rm]),
            DmulsL => {
                let p = (self.r[rn] as i32 as i64) * (self.r[rm] as i32 as i64);
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
                self.cycles += 1;
            }
            Addc => {
                let (vn, vm) = (self.r[rn], self.r[rm]);
                let t = self.sr & T;
                let tmp1 = vn.wrapping_add(vm);
                let r = tmp1.wrapping_add(t);
                self.r[rn] = r;
                self.set_t(vn > tmp1 || tmp1 > r);
            }
            Addv => {
                let (r, o) = (self.r[rn] as i32).overflowing_add(self.r[rm] as i32);
                self.r[rn] = r as u32;
                self.set_t(o);
            }
            // group 4
            Shll => {
                // SHLL / SHAL
                let v = self.r[rn];
                self.set_t(v >> 31 != 0);
                self.r[rn] = v << 1;
            }
            Dt => {
                let r = self.r[rn].wrapping_sub(1);
                self.r[rn] = r;
                self.set_t(r == 0);
            }
            Shlr => {
                let v = self.r[rn];
                self.set_t(v & 1 != 0);
                self.r[rn] = v >> 1;
            }
            CmpPz => self.set_t(self.r[rn] as i32 >= 0),
            Shar => {
                let v = self.r[rn];
                self.set_t(v & 1 != 0);
                self.r[rn] = (v as i32 >> 1) as u32;
            }
            StsLMach | StsLMacl | StsLPr | StcLSr | StcLGbr | StcLVbr => {
                // STS.L / STC.L: decrement, then write (p.146, p.148)
                let val = match f {
                    StsLMach => self.mach,
                    StsLMacl => self.macl,
                    StsLPr => self.pr,
                    StcLSr => self.sr,
                    StcLGbr => self.gbr,
                    _ => self.vbr,
                };
                let a = self.r[rn].wrapping_sub(4);
                self.write32(bus, a, val);
                if !self.address_error {
                    self.r[rn] = a;
                }
                if matches!(f, StcLSr | StcLGbr | StcLVbr) {
                    self.cycles += 1;
                }
                self.int_block = true;
            }
            Rotl => {
                let v = self.r[rn];
                self.set_t(v >> 31 != 0);
                self.r[rn] = v.rotate_left(1);
            }
            Rotcl => {
                let v = self.r[rn];
                let t = self.sr & T;
                self.set_t(v >> 31 != 0);
                self.r[rn] = v << 1 | t;
            }
            Rotr => {
                let v = self.r[rn];
                self.set_t(v & 1 != 0);
                self.r[rn] = v.rotate_right(1);
            }
            CmpPl => self.set_t(self.r[rn] as i32 > 0),
            Rotcr => {
                let v = self.r[rn];
                let t = self.sr & T;
                self.set_t(v & 1 != 0);
                self.r[rn] = v >> 1 | t << 31;
            }
            LdsLMach | LdsLMacl | LdsLPr | LdcLSr | LdcLGbr | LdcLVbr => {
                // LDS.L / LDC.L @Rm+
                let v = self.r[rn];
                let val = self.read32(bus, v);
                if self.address_error {
                    return;
                }
                self.r[rn] = v.wrapping_add(4);
                match f {
                    LdsLMach => self.mach = val,
                    LdsLMacl => self.macl = val,
                    LdsLPr => self.pr = val,
                    LdcLSr => self.sr = val & SR_MASK,
                    LdcLGbr => self.gbr = val,
                    _ => self.vbr = val,
                }
                if matches!(f, LdcLSr | LdcLGbr | LdcLVbr) {
                    self.cycles += 2;
                }
                self.int_block = true;
            }
            Shll2 => self.r[rn] <<= 2,
            Shll8 => self.r[rn] <<= 8,
            Shll16 => self.r[rn] <<= 16,
            Shlr2 => self.r[rn] >>= 2,
            Shlr8 => self.r[rn] >>= 8,
            Shlr16 => self.r[rn] >>= 16,
            LdsMach | LdsMacl | LdsPr | LdcSr | LdcGbr | LdcVbr => {
                let v = self.r[rn];
                match f {
                    LdsMach => self.mach = v,
                    LdsMacl => self.macl = v,
                    LdsPr => self.pr = v,
                    LdcSr => self.sr = v & SR_MASK,
                    LdcGbr => self.gbr = v,
                    _ => self.vbr = v,
                }
                self.int_block = true;
            }
            Jsr => {
                self.pr = addr.wrapping_add(4);
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), self.r[rn]);
            }
            TasB => {
                // the read is always cache-through (p237); the write goes the normal way
                let v = self.r[rn];
                let b = self.read8(bus, v | 0x2000_0000);
                self.set_t(b == 0);
                self.write8(bus, v, b | 0x80);
                self.cycles += 3;
            }
            Jmp => {
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), self.r[rn]);
            }
            MacW => self.mac_w(bus, rn, rm),
            // group 6
            MovBLoad => self.r[rn] = self.read8(bus, self.r[rm]) as i8 as i32 as u32,
            MovWLoad => self.r[rn] = self.read16(bus, self.r[rm]) as i16 as i32 as u32,
            MovLLoad => self.r[rn] = self.read32(bus, self.r[rm]),
            Mov => self.r[rn] = self.r[rm],
            MovBLoadInc | MovWLoadInc | MovLLoadInc => {
                let vm = self.r[rm];
                let (v, size) = match f {
                    MovBLoadInc => (self.read8(bus, vm) as i8 as i32 as u32, 1),
                    MovWLoadInc => (self.read16(bus, vm) as i16 as i32 as u32, 2),
                    _ => (self.read32(bus, vm), 4),
                };
                if self.address_error {
                    return;
                }
                // with m == n the post-increment is suppressed (p.107-108)
                if rn != rm {
                    self.r[rm] = vm.wrapping_add(size);
                }
                self.r[rn] = v;
            }
            Not => self.r[rn] = !self.r[rm],
            SwapB => {
                let vm = self.r[rm];
                self.r[rn] = (vm & 0xFFFF_0000) | (vm & 0xFF) << 8 | (vm >> 8 & 0xFF);
            }
            SwapW => self.r[rn] = self.r[rm].rotate_left(16),
            Negc => {
                let t = self.sr & T;
                let temp = 0u32.wrapping_sub(self.r[rm]);
                let r = temp.wrapping_sub(t);
                self.r[rn] = r;
                self.set_t(0 < temp || temp < r);
            }
            Neg => self.r[rn] = 0u32.wrapping_sub(self.r[rm]),
            ExtuB => self.r[rn] = self.r[rm] & 0xFF,
            ExtuW => self.r[rn] = self.r[rm] & 0xFFFF,
            ExtsB => self.r[rn] = self.r[rm] as i8 as i32 as u32,
            ExtsW => self.r[rn] = self.r[rm] as i16 as i32 as u32,
            // group 7
            AddImm => self.r[rn] = self.r[rn].wrapping_add(s8(op)),
            // group 8
            MovBStoreDispR0 => self.write8(bus, self.r[rm].wrapping_add(d4(op)), self.r[0] as u8),
            MovWStoreDispR0 => self.write16(bus, self.r[rm].wrapping_add(d4(op) * 2), self.r[0] as u16),
            MovBLoadDispR0 => self.r[0] = self.read8(bus, self.r[rm].wrapping_add(d4(op))) as i8 as i32 as u32,
            MovWLoadDispR0 => {
                self.r[0] = self.read16(bus, self.r[rm].wrapping_add(d4(op) * 2)) as i16 as i32 as u32
            }
            CmpEqImm => self.set_t(self.r[0] == s8(op)),
            Bt | Bf => {
                // not delayed; taken = 3 states (p.58, p.68)
                if self.t() == (f == Bt) {
                    self.pc = addr.wrapping_add(4).wrapping_add(s8(op).wrapping_mul(2));
                    self.cycles += 2;
                }
            }
            BtS | BfS => {
                // delayed when taken (2 states), 1 state otherwise
                if self.t() == (f == BtS) {
                    let target = addr.wrapping_add(4).wrapping_add(s8(op).wrapping_mul(2));
                    self.cycles += 1;
                    self.delay_slot(bus, addr.wrapping_add(2), target);
                }
            }
            // groups 9, A, B
            MovWPc => {
                // no longword masking (p.111)
                let a = self.pc_of(addr).wrapping_add(d8(op) * 2);
                self.r[rn] = self.read16(bus, a) as i16 as i32 as u32;
            }
            Bra => {
                let target = addr.wrapping_add(4).wrapping_add(s12(op).wrapping_mul(2));
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            Bsr => {
                // PR = address after the slot (p.65)
                let target = addr.wrapping_add(4).wrapping_add(s12(op).wrapping_mul(2));
                self.pr = addr.wrapping_add(4);
                self.cycles += 1;
                self.delay_slot(bus, addr.wrapping_add(2), target);
            }
            // group C
            MovBStoreGbr => self.write8(bus, self.gbr.wrapping_add(d8(op)), self.r[0] as u8),
            MovWStoreGbr => self.write16(bus, self.gbr.wrapping_add(d8(op) * 2), self.r[0] as u16),
            MovLStoreGbr => self.write32(bus, self.gbr.wrapping_add(d8(op) * 4), self.r[0]),
            Trapa => {
                // push SR and the next instruction's address (p.154); `exception` adds 8 states:
                // with step's 1, TRAPA's total is 8 (p.154) plus one
                self.exception(bus, d8(op), addr.wrapping_add(2));
            }
            MovBLoadGbr => self.r[0] = self.read8(bus, self.gbr.wrapping_add(d8(op))) as i8 as i32 as u32,
            MovWLoadGbr => self.r[0] = self.read16(bus, self.gbr.wrapping_add(d8(op) * 2)) as i16 as i32 as u32,
            MovLLoadGbr => self.r[0] = self.read32(bus, self.gbr.wrapping_add(d8(op) * 4)),
            Mova => self.r[0] = (self.pc_of(addr) & !3).wrapping_add(d8(op) * 4),
            TstImm => self.set_t(self.r[0] & d8(op) == 0),
            AndImm => self.r[0] &= d8(op),
            XorImm => self.r[0] ^= d8(op),
            OrImm => self.r[0] |= d8(op),
            TstB | AndB | XorB | OrB => {
                let a = self.gbr.wrapping_add(self.r[0]);
                let b = self.read8(bus, a) as u32;
                let imm = d8(op);
                match f {
                    TstB => self.set_t(b & imm == 0),
                    AndB => self.write8(bus, a, (b & imm) as u8),
                    XorB => self.write8(bus, a, (b ^ imm) as u8),
                    _ => self.write8(bus, a, (b | imm) as u8),
                }
                self.cycles += 2;
            }
            // groups D, E
            MovLPc => {
                let a = (self.pc_of(addr) & !3).wrapping_add(d8(op) * 4);
                self.r[rn] = self.read32(bus, a);
            }
            MovImm => self.r[rn] = s8(op),
        }
    }

    fn illegal<B: Sh2Bus>(&mut self, bus: &mut B, addr: u32) {
        // the saved PC is the undefined instruction itself (Table 4.11)
        self.exception(bus, vector::GENERAL_ILLEGAL, addr);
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

}
