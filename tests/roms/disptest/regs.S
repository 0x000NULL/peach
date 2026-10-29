/* disptest's register check: spins with R0-R7, MACH and MACL holding known values while the
   BIOS dispatcher calls a SYS_SETSINT function, then answers whether each still holds its value
   (and whether PR still returns here). MIT. */

    .text
    .align  2

/* u32 regs_survive(volatile u32 *count, u32 target): 1 if every register survived until
   *count reached target, 0 otherwise. */
    .global _regs_survive
_regs_survive:
    mov.l   r8, @-r15
    mov.l   r9, @-r15
    mov.l   r10, @-r15
    mov     r4, r8
    mov     r5, r9
    mov     #0x18, r0
    lds     r0, mach
    mov     #0x19, r0
    lds     r0, macl
    mov     #0x10, r0
    mov     #0x11, r1
    mov     #0x12, r2
    mov     #0x13, r3
    mov     #0x14, r4
    mov     #0x15, r5
    mov     #0x16, r6
    mov     #0x17, r7
1:  mov.l   @r8, r10
    cmp/hs  r9, r10
    bf      1b
    cmp/eq  #0x10, r0
    bf      2f
    mov     #0x11, r10
    cmp/eq  r10, r1
    bf      2f
    mov     #0x12, r10
    cmp/eq  r10, r2
    bf      2f
    mov     #0x13, r10
    cmp/eq  r10, r3
    bf      2f
    mov     #0x14, r10
    cmp/eq  r10, r4
    bf      2f
    mov     #0x15, r10
    cmp/eq  r10, r5
    bf      2f
    mov     #0x16, r10
    cmp/eq  r10, r6
    bf      2f
    mov     #0x17, r10
    cmp/eq  r10, r7
    bf      2f
    sts     mach, r10
    mov     #0x18, r0
    cmp/eq  r0, r10
    bf      2f
    sts     macl, r10
    mov     #0x19, r0
    cmp/eq  r0, r10
    bf      2f
    bra     3f
    mov     #1, r0
2:  mov     #0, r0
3:  mov.l   @r15+, r10
    mov.l   @r15+, r9
    rts
    mov.l   @r15+, r8

/* The status register, to open interrupts. */
    .global _get_sr
_get_sr:
    rts
    stc     sr, r0

    .global _set_sr
_set_sr:
    rts
    ldc     r4, sr
