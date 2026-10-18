/* scutest's interrupt entry points: one stub per SCU vector (40h-4Dh) that saves the registers
   C may clobber, calls irq_c(n) with n = vector - 40h, and returns with RTE. MIT. */

    .text
    .align  2

.macro STUB n
    .global _irq_\n
_irq_\n:
    mov.l   r0, @-r15
    mov     #\n, r0
    bra     common
    nop
.endm

    STUB 0
    STUB 1
    STUB 2
    STUB 3
    STUB 4
    STUB 5
    STUB 6
    STUB 7
    STUB 8
    STUB 9
    STUB 10
    STUB 11
    STUB 12
    STUB 13

common:
    mov.l   r1, @-r15
    mov.l   r2, @-r15
    mov.l   r3, @-r15
    mov.l   r4, @-r15
    mov.l   r5, @-r15
    mov.l   r6, @-r15
    mov.l   r7, @-r15
    sts.l   pr, @-r15
    sts.l   mach, @-r15
    sts.l   macl, @-r15
    mov     r0, r4
    mov.l   irq_c_p, r1
    jsr     @r1
    nop
    lds.l   @r15+, macl
    lds.l   @r15+, mach
    lds.l   @r15+, pr
    mov.l   @r15+, r7
    mov.l   @r15+, r6
    mov.l   @r15+, r5
    mov.l   @r15+, r4
    mov.l   @r15+, r3
    mov.l   @r15+, r2
    mov.l   @r15+, r1
    mov.l   @r15+, r0
    rte
    nop

    .align  2
irq_c_p:
    .long   _irq_c

    .global _get_sr, _set_sr, _get_vbr
_get_sr:
    rts
    stc     sr, r0
_set_sr:
    rts
    ldc     r4, sr
_get_vbr:
    rts
    stc     vbr, r0
