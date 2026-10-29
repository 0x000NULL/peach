/* vcrtest's interrupt entries: the FRT output compare A (counts, clears OCFA) and the WDT
   interval timer (counts, clears OVF), each returning with RTE; and the SR/VBR accessors. MIT. */

    .text
    .align  2

    .global _oci_entry
_oci_entry:
    mov.l   r0, @-r15
    mov.l   r1, @-r15
    mov.l   oci_count, r1
    mov.l   @r1, r0
    add     #1, r0
    mov.l   r0, @r1
    /* OCFA: read as 1, then write 0 (SH7604 §11, FTCSR); CCLRA and the rest kept */
    mov.l   ftcsr, r1
    mov.b   @r1, r0
    and     #0xF7, r0
    mov.b   r0, @r1
    mov.l   @r15+, r1
    mov.l   @r15+, r0
    rte
    nop

    .global _wdt_entry
_wdt_entry:
    mov.l   r0, @-r15
    mov.l   r1, @-r15
    mov.l   r2, @-r15
    mov.l   wdt_count, r1
    mov.l   @r1, r0
    add     #1, r0
    mov.l   r0, @r1
    /* OVF: read as 1, then a word write A5xxh with it 0 (SH7604 §12, the WTCSR write) */
    mov.l   wtcsr, r1
    mov.b   @r1, r0
    and     #0x7F, r0
    extu.b  r0, r0
    mov.w   a500, r2
    or      r2, r0
    mov.w   r0, @r1
    mov.l   @r15+, r2
    mov.l   @r15+, r1
    mov.l   @r15+, r0
    rte
    nop

    .align  2
oci_count:  .long   _oci_count
wdt_count:  .long   _wdt_count
ftcsr:      .long   0xFFFFFE11
wtcsr:      .long   0xFFFFFE80
a500:       .word   0xA500

    .align  2
    .global _get_sr
_get_sr:
    rts
    stc     sr, r0

    .global _set_sr
_set_sr:
    rts
    ldc     r4, sr

    .global _get_vbr
_get_vbr:
    rts
    stc     vbr, r0
