//! The SH-2 against the Programming Manual's own worked examples (page numbers from the notes)
//! and the exception rules of the SH7604 manual. A flat 64 KB RAM at address 0 is the bus.

use super::*;

struct Ram(Vec<u8>);

impl Sh2Bus for Ram {
    fn read8(&mut self, _: usize, a: u32, _: u64) -> u8 {
        self.0[a as usize & 0xFFFF]
    }
    fn read16(&mut self, _: usize, a: u32, _: u64) -> u16 {
        let i = a as usize & 0xFFFF;
        u16::from_be_bytes([self.0[i], self.0[i + 1]])
    }
    fn read32(&mut self, _: usize, a: u32, _: u64) -> u32 {
        let i = a as usize & 0xFFFF;
        u32::from_be_bytes(self.0[i..i + 4].try_into().unwrap())
    }
    fn write8(&mut self, _: usize, a: u32, v: u8, _: u64) {
        self.0[a as usize & 0xFFFF] = v;
    }
    fn write16(&mut self, _: usize, a: u32, v: u16, _: u64) {
        let i = a as usize & 0xFFFF;
        self.0[i..i + 2].copy_from_slice(&v.to_be_bytes());
    }
    fn write32(&mut self, _: usize, a: u32, v: u32, _: u64) {
        let i = a as usize & 0xFFFF;
        self.0[i..i + 4].copy_from_slice(&v.to_be_bytes());
    }
    fn wait(&self, _: u32) -> u32 {
        0
    }
    fn peek16(&mut self, a: u32) -> u16 {
        self.read16(0, a, 0)
    }
}

/// A CPU and RAM with `code` at 1000h, VBR 0, SP F000h, exception vectors pointing at 8000h+4n.
fn machine(code: &[u16]) -> (Sh2, Ram) {
    let mut ram = Ram(vec![0; 0x10000]);
    for v in 0..128u32 {
        ram.write32(0, v * 4, 0x8000 + v * 4, 0);
    }
    for (i, w) in code.iter().enumerate() {
        ram.write16(0, 0x1000 + 2 * i as u32, *w, 0);
    }
    let mut cpu = Sh2::new(0);
    cpu.pc = 0x1000;
    cpu.r[15] = 0xF000;
    cpu.sr = 0;
    (cpu, ram)
}

fn run(cpu: &mut Sh2, ram: &mut Ram, steps: usize) {
    for _ in 0..steps {
        cpu.step(ram);
    }
}

#[test]
fn addc_addv_subc_subv_negc_manual_examples() {
    // ADDC R3,R1 (0011 0001 0011 1110); p.54
    let (mut c, mut r) = machine(&[0x313E, 0x302E]);
    c.r[1] = 1;
    c.r[3] = 0xFFFF_FFFF;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0, true));
    c.r[0] = 0;
    c.r[2] = 0;
    run(&mut c, &mut r, 1); // ADDC R2,R0 with T=1
    assert_eq!((c.r[0], c.t()), (1, false));

    // ADDV R0,R1: 7FFFFFFE+1, then +2 (p.55)
    let (mut c, mut r) = machine(&[0x310F]);
    c.r[0] = 1;
    c.r[1] = 0x7FFF_FFFE;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0x7FFF_FFFF, false));
    let (mut c, mut r) = machine(&[0x310F]);
    c.r[0] = 2;
    c.r[1] = 0x7FFF_FFFE;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0x8000_0000, true));

    // SUBC R3,R1: 0-1 with T=0 (p.150)
    let (mut c, mut r) = machine(&[0x313A]);
    c.r[3] = 1;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0xFFFF_FFFF, true));

    // SUBV R0,R1: 80000001-2 and 7FFFFFFE-FFFFFFFE (p.151)
    let (mut c, mut r) = machine(&[0x310B]);
    c.r[0] = 2;
    c.r[1] = 0x8000_0001;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0x7FFF_FFFF, true));
    let (mut c, mut r) = machine(&[0x310B]);
    c.r[0] = 0xFFFF_FFFE;
    c.r[1] = 0x7FFF_FFFE;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0x8000_0000, true));

    // NEGC R1,R1: Rm=1, T=0 -> FFFFFFFF, T=1 (p.124)
    let (mut c, mut r) = machine(&[0x611A]);
    c.r[1] = 1;
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.t()), (0xFFFF_FFFF, true));
}

#[test]
fn compares_and_cmp_str() {
    // R0=7FFFFFFF, R1=80000000: CMP/GE R0,R1 -> T=0; CMP/HS R0,R1 -> T=1 (p.76)
    let (mut c, mut r) = machine(&[0x3103, 0x3102]);
    c.r[0] = 0x7FFF_FFFF;
    c.r[1] = 0x8000_0000;
    run(&mut c, &mut r, 1);
    assert!(!c.t());
    run(&mut c, &mut r, 1);
    assert!(c.t());
    // CMP/STR "ABCD" vs "XYCZ" -> T=1
    let (mut c, mut r) = machine(&[0x210C, 0x210C]);
    c.r[0] = u32::from_be_bytes(*b"ABCD");
    c.r[1] = u32::from_be_bytes(*b"XYCZ");
    run(&mut c, &mut r, 1);
    assert!(c.t());
    c.r[1] = u32::from_be_bytes(*b"WXYZ");
    run(&mut c, &mut r, 1);
    assert!(!c.t());
}

#[test]
fn multiplies_manual_examples() {
    // R0=FFFFFFFE, R1=00005555 (p.85, p.87, p.120, p.121); DMULS.L R0,R1; DMULU.L; MUL.L; MULS.W
    for (op, mach, macl) in [
        (0x310D, Some(0xFFFF_FFFF), 0xFFFF_5556),
        (0x3105, Some(0x0000_5554), 0xFFFF_5556),
        (0x0107, None, 0xFFFF_5556),
        (0x210F, None, 0xFFFF_5556),
    ] {
        let (mut c, mut r) = machine(&[op]);
        c.r[0] = 0xFFFF_FFFE;
        c.r[1] = 0x0000_5555;
        c.mach = 0x1234;
        run(&mut c, &mut r, 1);
        assert_eq!(c.macl, macl, "{op:04X}");
        assert_eq!(c.mach, mach.unwrap_or(0x1234), "{op:04X}");
    }
    // MULU.W R0=2, R1=FFFFAAAA -> 00015554 (p.122)
    let (mut c, mut r) = machine(&[0x210E]);
    c.r[0] = 2;
    c.r[1] = 0xFFFF_AAAA;
    run(&mut c, &mut r, 1);
    assert_eq!(c.macl, 0x0001_5554);
}

#[test]
fn division_sequence_example_2() {
    // p.82 Ex.2: R1:R2 (64 bits) / R0 (32) -> R2, unsigned. DIV0U; 32 x {ROTCL R2; DIV1 R0,R1}; ROTCL R2
    let mut code = vec![0x0019];
    for _ in 0..32 {
        code.extend([0x4224, 0x3104]);
    }
    code.push(0x4224);
    for (hi, lo, d) in [(0u32, 1_000_000u32, 7u32), (5, 0x1234_5678, 0x7000_0001), (0, 0xFFFF_FFFF, 1), (0x1234, 0, 0xFFFF_FFFF)] {
        let (mut c, mut r) = machine(&code);
        c.r[0] = d;
        c.r[1] = hi;
        c.r[2] = lo;
        run(&mut c, &mut r, code.len());
        let want = ((hi as u64) << 32 | lo as u64) / d as u64;
        assert_eq!(c.r[2], want as u32, "{hi:X}:{lo:X} / {d:X}");
    }
}

#[test]
fn division_sequence_example_4_signed() {
    // p.83 Ex.4: R2 (32) / R0 (32) -> R2, signed:
    // MOV R2,R3; ROTCL R3; SUBC R1,R1; XOR R3,R3; SUBC R3,R2; DIV0S R0,R1;
    // 32 x {ROTCL R2; DIV1 R0,R1}; ROTCL R2; ADDC R3,R2
    let mut code = vec![0x6323, 0x4324, 0x311A, 0x233A, 0x323A, 0x2107];
    for _ in 0..32 {
        code.extend([0x4224, 0x3104]);
    }
    code.extend([0x4224, 0x323E]);
    for (n, d) in [(100i32, 7i32), (-100, 7), (100, -7), (-100, -7), (i32::MAX, 3), (-5, 10), (12345678, -1)] {
        let (mut c, mut r) = machine(&code);
        c.r[0] = d as u32;
        c.r[2] = n as u32;
        run(&mut c, &mut r, code.len());
        assert_eq!(c.r[2] as i32, n / d, "{n} / {d}");
    }
}

#[test]
fn shifts_manual_examples() {
    // ROTCL 80000000,T=0 -> 0,T=1; ROTCR 1,T=1 -> 80000000,T=1; SHAR 80000001 -> C0000000,T=1;
    // SHLL2 12345678 -> 48D159E0; SHLR2 -> 048D159E
    let cases: [(u16, u32, bool, u32, Option<bool>); 5] = [
        (0x4124, 0x8000_0000, false, 0, Some(true)),
        (0x4125, 1, true, 0x8000_0000, Some(true)),
        (0x4121, 0x8000_0001, false, 0xC000_0000, Some(true)),
        (0x4108, 0x1234_5678, false, 0x48D1_59E0, None),
        (0x4109, 0x1234_5678, false, 0x048D_159E, None),
    ];
    for (op, v, t, want, want_t) in cases {
        let (mut c, mut r) = machine(&[op]);
        c.r[1] = v;
        c.set_t(t);
        run(&mut c, &mut r, 1);
        assert_eq!(c.r[1], want, "{op:04X}");
        if let Some(wt) = want_t {
            assert_eq!(c.t(), wt, "{op:04X} T");
        }
    }
}

#[test]
fn pc_relative_loads_and_the_delay_slot_rule() {
    // p.111: MOV.W IMM,R2 at 1002h reads the word at 100Eh (PC = 1006h + 8): R2 = FFFF9ABC.
    // BRA NEXT at 100Ah with MOV.L @(4,PC),R3 in its slot reads 1018h (NEXT 1012h + 2, masked,
    // + 4): R3 = 12345678.
    let mut code = vec![0x0009u16; 0x20];
    code[1] = 0x9204; // MOV.W @(4*2,PC),R2 at 1002h
    code[5] = 0xA002; // BRA to 100Ah + 4 + 2*2 = 1012h
    code[6] = 0xD301; // MOV.L @(1*4,PC),R3 in the slot
    code[7] = 0x9ABC; // 100Eh
    code[0xC] = 0x1234; // 1018h
    code[0xD] = 0x5678;
    let (mut c, mut r) = machine(&code);
    run(&mut c, &mut r, 3);
    assert_eq!(c.r[2], 0xFFFF_9ABC);
    run(&mut c, &mut r, 3); // NOPs at 1006h, 1008h, then BRA + slot
    assert_eq!(c.r[3], 0x1234_5678);
    assert_eq!(c.pc, 0x1012);
}

#[test]
fn branches_link_and_delay_slots_use_old_registers() {
    // JSR @R0 (400B) with MOV #5,R0 in the slot: jumps to the old R0, PR = after the slot
    let (mut c, mut r) = machine(&[0x400B, 0xE005]);
    c.r[0] = 0x2000;
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, c.pr, c.r[0]), (0x2000, 0x1004, 5));
    // BT not taken, BF taken (not delayed), BT/S taken runs its slot
    let (mut c, mut r) = machine(&[0x8901, 0x8B01, 0x0009, 0x0009, 0x8D01, 0xE107, 0x0009, 0xE208]);
    c.set_t(false);
    run(&mut c, &mut r, 2);
    assert_eq!(c.pc, 0x1008, "BF jumped over one NOP");
    c.set_t(true);
    run(&mut c, &mut r, 1);
    assert_eq!((c.r[1], c.pc), (7, 0x100E), "BT/S ran MOV #7,R1 in its slot and branched");
}

#[test]
fn trapa_and_rte_round_trip() {
    // TRAPA #33 pushes SR and the next PC, jumps through VBR + 33*4; RTE pops them
    let (mut c, mut r) = machine(&[0xC321, 0xE163]);
    r.write32(0, 33 * 4, 0x3000, 0);
    r.write16(0, 0x3000, 0x002B, 0); // RTE
    r.write16(0, 0x3002, 0xE242, 0); // MOV #42h,R2 in its slot
    c.sr = 0x0F1;
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, c.r[15]), (0x3000, 0xEFF8));
    assert_eq!((r.read32(0, 0xEFF8, 0), r.read32(0, 0xEFFC, 0)), (0x1002, 0x0F1));
    c.sr = 0;
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, c.sr, c.r[2], c.r[15]), (0x1002, 0x0F1, 0x42, 0xF000));
}

#[test]
fn illegal_slot_illegal_and_address_errors() {
    // FFFF: general illegal, saved PC = itself
    let (mut c, mut r) = machine(&[0xFFFF]);
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, r.read32(0, c.r[15], 0)), (0x8000 + 4 * 4, 0x1000));
    // BRA with a BRA in its slot: slot illegal, saved PC = the branch target
    let (mut c, mut r) = machine(&[0xA010, 0xA000]);
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, r.read32(0, c.r[15], 0)), (0x8000 + 6 * 4, 0x1024));
    // MOV.L @R1,R0 at an odd address: CPU address error
    let (mut c, mut r) = machine(&[0x6012, 0x0009]);
    c.r[1] = 0x2001;
    run(&mut c, &mut r, 1);
    assert_eq!((c.pc, r.read32(0, c.r[15], 0)), (0x8000 + 9 * 4, 0x1002));
}

#[test]
fn interrupts_respect_the_mask_and_ldc_blocking() {
    let (mut c, mut r) = machine(&[0x0009, 0x4E0E, 0x0009, 0x0009]); // NOP; LDC R14,SR; NOP; NOP
    c.sr = 0x0F0; // mask 15
    c.irl = (8, 0x40);
    r.write32(0, 0x40 * 4, 0x5000, 0);
    run(&mut c, &mut r, 1);
    assert_eq!(c.pc, 0x1002, "masked");
    c.r[14] = 0x070; // mask 7
    run(&mut c, &mut r, 1);
    assert_eq!(c.pc, 0x1004, "LDC ran");
    run(&mut c, &mut r, 1);
    assert_eq!(c.pc, 0x1006, "no interrupt right after LDC");
    run(&mut c, &mut r, 1);
    assert_eq!(c.pc, 0x5000, "taken now");
    assert_eq!(c.imask(), 8, "the mask is raised to the accepted level");
    assert_eq!(r.read32(0, c.r[15], 0), 0x1006);
}

#[test]
fn mac_w_and_mac_l_accumulate_and_saturate() {
    // MAC.W @R1+,@R2+ (412F) with S=0: 64-bit; with S=1: 32-bit saturating
    let (mut c, mut r) = machine(&[0x412F, 0x412F]);
    r.write16(0, 0x2000, 0x7FFF, 0);
    r.write16(0, 0x2002, 0x7FFF, 0);
    r.write16(0, 0x3000, 0x7FFF, 0);
    r.write16(0, 0x3002, 0x7FFF, 0);
    c.r[1] = 0x2000;
    c.r[2] = 0x3000;
    c.sr = S;
    c.macl = 0x7FFF_0000;
    run(&mut c, &mut r, 1);
    assert_eq!((c.macl, c.r[1], c.r[2]), (0x7FFF_FFFF, 0x2002, 0x3002), "saturated");
    // MAC.L @R1+,@R2+ (021F), S=0
    let (mut c, mut r) = machine(&[0x021F]);
    r.write32(0, 0x2000, 0xFFFF_FFFE, 0);
    r.write32(0, 0x3000, 0x0000_5555, 0);
    c.r[1] = 0x2000;
    c.r[2] = 0x3000;
    c.mach = 0;
    c.macl = 1;
    run(&mut c, &mut r, 1);
    assert_eq!((c.mach, c.macl), (0xFFFF_FFFF, 0xFFFF_5557));
}

#[test]
fn every_opcode_runs_without_panicking() {
    for op in 0..=0xFFFFu16 {
        let (mut c, mut r) = machine(&[op, 0x0009, 0x0009]);
        c.r = [0x2000; 16];
        run(&mut c, &mut r, 2);
    }
}

#[test]
fn the_illegal_table_matches_the_decoder() {
    // every code the table calls illegal raises vector 4, and no other code does (TRAPA #4 aside,
    // which jumps through the same vector; F0nn is the HLE trap in the BIOS window, where this
    // test's code sits)
    for op in 0..=0xFFFFu16 {
        if op & 0xFF00 == HLE_TRAP || op == 0xC304 {
            continue;
        }
        let (mut c, mut r) = machine(&[op, 0x0009]);
        c.r = [0x2000; 16];
        c.r[15] = 0xF000;
        c.sr = 0x0F0;
        r.write32(0, 0x2000, 0x2000, 0);
        c.step(&mut r);
        assert_eq!(c.pc == 0x8000 + 4 * 4, exec::is_illegal(op), "{op:04X}");
    }
}

/// M6: the yield judge's per-opcode table (`exec::may_touch_shared`, built from the register-free
/// `exec::op_accesses_memory` that `op_touches_shared` decodes through) cross-checked against
/// `op_touches_shared` over all 65,536 opcodes: an opcode the table rules out is judged false for
/// every register file here (shared bases in the cache-through area, VDP2 through either area,
/// the FRT's registers and the cart area, each with R0 at 0 and at the base, and pseudo-random
/// files), and every memory opcode can be judged true (at the cart-area probe, where every address
/// such an instruction can form is shared).
#[test]
fn the_yield_judges_table_matches_the_function_over_every_opcode() {
    use super::exec::{is_delayed, may_touch_shared};
    let mut files: Vec<([u32; 16], u32, u32)> = Vec::new();
    for base in [0x2000_1000u32, 0x3FFF_F000, 0x25F8_0000, 0x05F8_0000, 0xFFFF_FE10, 0x0280_0000] {
        for r0 in [0, base] {
            let mut r = [base; 16];
            r[0] = r0;
            files.push((r, base, base));
        }
    }
    let mut x = 0x1234_5678u32;
    for _ in 0..64 {
        let mut r = [0u32; 16];
        for v in r.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *v = x;
        }
        files.push((r, x.rotate_left(7), x.rotate_left(19) & !1));
    }
    let mut probe = Sh2::new(0);
    let mut judged = 0;
    for op in 0..=u16::MAX {
        if may_touch_shared(op) {
            judged += 1;
            if !is_delayed(op) {
                probe.r = [0x0280_0000; 16];
                probe.gbr = 0x0280_0000;
                assert!(probe.op_touches_shared(op, 0x0280_0000), "{op:04X}: the table says yes, the probe no");
            }
            continue;
        }
        assert!(!is_delayed(op), "{op:04X}: a delayed branch must take the judge");
        for (r, gbr, addr) in &files {
            probe.r = *r;
            probe.gbr = *gbr;
            assert!(!probe.op_touches_shared(op, *addr), "{op:04X}: ruled out by the table, but it touches shared memory");
        }
    }
    // a sanity bound: the memory-accessing forms fill whole groups (1xxx, 5xxx, 9xxx, Dxxx and
    // most of 2xxx, 6xxx, Cxxx), about half the opcode space; the ALU, branch and system forms
    // are the rest
    assert!((24576..40960).contains(&judged), "{judged} opcodes take the judge");
}

#[test]
fn a_watch_records_the_dmacs_accesses_too() {
    // the DMAC's reads and writes in a watched range are logged, marked as DMA (a data port read
    // by the DMAC is not the CPU's own access, but a watch on it must still see it)
    let (mut c, mut r) = machine(&[0x0009]);
    for i in 0..4u32 {
        r.write32(0, 0x2000 + 4 * i, 0x1111_0000 + i, 0);
    }
    c.watch = Some((0x2000, 0x1000, Vec::new()));
    let ch = &mut c.onchip.dma[0];
    ch.sar = 0x2000;
    ch.dar = 0x2800;
    ch.tcr = 4;
    // longword units (TS 2), both addresses incrementing, auto-request, enabled
    ch.chcr = 1 << 14 | 1 << 12 | 2 << 10 | 0x201;
    c.onchip.dmaor = 1;
    c.run_dma(&mut r);
    let log = &c.watch.as_ref().unwrap().2;
    let reads: Vec<_> = log.iter().filter(|w| w.dma && !w.write).map(|w| (w.addr, w.value)).collect();
    let writes: Vec<_> = log.iter().filter(|w| w.dma && w.write).map(|w| (w.addr, w.value)).collect();
    assert_eq!(reads, (0..4).map(|i| (0x2000 + 4 * i, 0x1111_0000 + i)).collect::<Vec<_>>());
    assert_eq!(writes, (0..4).map(|i| (0x2800 + 4 * i, 0x1111_0000 + i)).collect::<Vec<_>>());
    assert!(log.iter().all(|w| w.dma), "no CPU access in this transfer");
    assert_eq!(r.read32(0, 0x280C, 0), 0x1111_0003);
}

#[test]
fn a_watch_marks_the_cpus_vector_fetch() {
    // an illegal instruction's exception fetches vector 4 (VBR + 10h): the watch records that
    // read as the CPU's vector fetch, not a data read by the program
    let (mut c, mut r) = machine(&[0xFFFF]);
    c.watch = Some((0, 0x100, Vec::new()));
    run(&mut c, &mut r, 1);
    let log = &c.watch.as_ref().unwrap().2;
    let fetch: Vec<_> = log.iter().filter(|w| w.vector).map(|w| (w.addr, w.value, w.write)).collect();
    assert_eq!(fetch, vec![(4 * 4, 0x8000 + 4 * 4, false)], "{:?}", log.iter().map(|w| (w.addr, w.vector)).collect::<Vec<_>>());
    assert!(log.iter().filter(|w| !w.vector).all(|w| w.write), "the stack pushes are writes, nothing else");
}
