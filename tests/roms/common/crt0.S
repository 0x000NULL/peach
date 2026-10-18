/* Peach's test programs: the entry. Sets the stack, clears .bss, calls main, then parks.
   MIT. */
    .section .text.start, "ax"
    .global _start
_start:
    mov.l   stack_top, r15
    mov.l   bss_start, r0
    mov.l   bss_end, r1
    mov     #0, r2
1:
    cmp/hs  r1, r0
    bt      2f
    mov.l   r2, @r0
    bra     1b
    add     #4, r0              /* delay slot */
2:
    mov.l   main_addr, r0
    jsr     @r0
    nop
3:
    bra     3b
    nop

    .align  2
stack_top:  .long   0x060FE000
bss_start:  .long   __bss_start
bss_end:    .long   __bss_end
main_addr:  .long   _main
