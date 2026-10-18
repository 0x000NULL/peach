/* cputest: the instructions C cannot be trusted to emit, as callable functions (sh-elf ABI:
   arguments in r4-r7, result in r0). Expected values come from the SH-1/SH-2 Programming
   Manual's worked examples (cited in main.c). MIT. */
    .text

/* void t_flag(op, a, b, out[2]) family: T is loaded from out[1], the instruction runs on
   (r4 = a, r5 = b), out[0] = r4 after, out[1] = T after. */
    .macro FLAGOP name, insn
    .global _\name
    .align  2
_\name:
    mov.l   @(4,r7), r0
    cmp/eq  #1, r0
    \insn
    movt    r1
    mov.l   r4, @r7
    rts
    mov.l   r1, @(4,r7)
    .endm

    FLAGOP  t_addc, "addc r5,r4"
    FLAGOP  t_subc, "subc r5,r4"
    FLAGOP  t_addv, "addv r5,r4"
    FLAGOP  t_subv, "subv r5,r4"
    FLAGOP  t_negc, "negc r5,r4"
    FLAGOP  t_rotcl, "rotcl r4"
    FLAGOP  t_rotcr, "rotcr r4"
    FLAGOP  t_shar, "shar r4"

/* u32 t_cmpstr(a, b): T of CMP/STR b,a */
    .global _t_cmpstr
    .align  2
_t_cmpstr:
    cmp/str r5, r4
    rts
    movt    r0

/* s32 t_divs(n, d): the manual's Example 4 (p.83), 32/32 signed with DIV0S/DIV1 */
    .global _t_divs
    .align  2
_t_divs:
    mov     r5, r0
    mov     r4, r2
    mov     r2, r3
    rotcl   r3
    subc    r1, r1
    xor     r3, r3
    subc    r3, r2
    div0s   r0, r1
    .rept   32
    rotcl   r2
    div1    r0, r1
    .endr
    rotcl   r2
    addc    r3, r2
    rts
    mov     r2, r0

/* void t_dmuls(a, b, out[2]) / t_dmulu: out = MACH, MACL */
    .global _t_dmuls
    .align  2
_t_dmuls:
    dmuls.l r5, r4
    sts     mach, r0
    mov.l   r0, @r6
    sts     macl, r0
    rts
    mov.l   r0, @(4,r6)

    .global _t_dmulu
    .align  2
_t_dmulu:
    dmulu.l r5, r4
    sts     mach, r0
    mov.l   r0, @r6
    sts     macl, r0
    rts
    mov.l   r0, @(4,r6)

    .global _t_mull
    .align  2
_t_mull:
    mul.l   r5, r4
    rts
    sts     macl, r0

    .global _t_mulsw
    .align  2
_t_mulsw:
    muls.w  r5, r4
    rts
    sts     macl, r0

    .global _t_muluw
    .align  2
_t_muluw:
    mulu.w  r5, r4
    rts
    sts     macl, r0

/* void t_macw(pa, pb, s, mac[2]) / t_macl: MACH:MACL loaded from mac[], one MAC with SR.S = s,
   the result stored back. MAC @Rm+,@Rn+ with Rm = r5, Rn = r4. */
    .macro MACOP name, insn
    .global _\name
    .align  2
_\name:
    mov.l   @r7, r0
    lds     r0, mach
    mov.l   @(4,r7), r0
    lds     r0, macl
    tst     r6, r6
    bt      1f
    stc     sr, r0
    or      #2, r0
    ldc     r0, sr
1:
    \insn
    stc     sr, r0
    mov     #-3, r1
    and     r1, r0
    ldc     r0, sr
    sts     mach, r0
    mov.l   r0, @r7
    sts     macl, r0
    rts
    mov.l   r0, @(4,r7)
    .endm

    MACOP   t_macw, "mac.w @r5+,@r4+"
    MACOP   t_macl, "mac.l @r5+,@r4+"

/* u32 t_tas(addr): T of TAS.B @addr */
    .global _t_tas
    .align  2
_t_tas:
    tas.b   @r4
    rts
    movt    r0

/* u32 t_xtrct(a, b) = XTRCT b,a ; t_swapb / t_swapw */
    .global _t_xtrct
    .align  2
_t_xtrct:
    xtrct   r5, r4
    rts
    mov     r4, r0

    .global _t_swapb
    .align  2
_t_swapb:
    rts
    swap.b  r4, r0

    .global _t_swapw
    .align  2
_t_swapw:
    rts
    swap.w  r4, r0

/* u32 t_slot_pcrel(void): the manual's p.111 layout. BRA at +0Ah with MOV.L @(1*4,PC),R0 in its
   slot: the slot computes from the branch destination (+12h) + 2, so it reads +18h. */
    .global _t_slot_pcrel
    .align  2
_t_slot_pcrel:
    nop                 /* +00 */
    nop                 /* +02 */
    nop                 /* +04 */
    nop                 /* +06 */
    nop                 /* +08 */
    .word   0xA002      /* +0A BRA +12h */
    .word   0xD001      /* +0C MOV.L @(4,PC),R0 */
    nop                 /* +0E */
    nop                 /* +10 */
    rts                 /* +12 */
    nop                 /* +14 */
    nop                 /* +16 */
    .long   0x600DF00D  /* +18 */

/* Exceptions. The C side points VBR at a table of these handlers. Each records the stacked PC
   in exc_pc and the vector in exc_vec. */
    .global _h_trapa, _h_illegal, _h_addrerr
    .align  2
_h_trapa:
    mov     #33, r1
    bra     record
    nop
_h_addrerr:
    mov     #9, r1
    bra     record
    nop
_h_illegal:
    /* the saved PC is the illegal instruction: step over it */
    mov.l   @r15, r0
    add     #2, r0
    mov.l   r0, @r15
    mov     #4, r1
record:
    mov.l   exc_vec_p, r0
    mov.l   r1, @r0
    mov.l   @r15, r1
    mov.l   exc_pc_p, r0
    mov.l   r1, @r0
    rte
    nop
    .align  2
exc_vec_p:  .long   _exc_vec
exc_pc_p:   .long   _exc_pc

/* void t_trapa(void): TRAPA #33; returns the address after it via the handler */
    .global _t_trapa, _t_trapa_next
    .align  2
_t_trapa:
    trapa   #33
_t_trapa_next:
    rts
    nop

    .global _t_illegal, _t_illegal_at
    .align  2
_t_illegal:
_t_illegal_at:
    .word   0xFFFD
    rts
    nop

/* u32 t_load_long(addr): MOV.L @r4,r0 (an odd address raises the address error) */
    .global _t_load_long, _t_load_long_next
    .align  2
_t_load_long:
    mov.l   @r4, r0
_t_load_long_next:
    rts
    nop

    .global _get_sr, _set_sr, _get_vbr, _set_vbr
    .align  2
_get_sr:
    rts
    stc     sr, r0
_set_sr:
    rts
    ldc     r4, sr
_get_vbr:
    rts
    stc     vbr, r0
_set_vbr:
    rts
    ldc     r4, vbr
