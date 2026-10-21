| pgomix's 68000 start (sndtest's): the vector table at sound RAM 0 (SSP, PC, then the exception vectors,
| the SCSP's interrupts arriving as auto-vectors 25-31), and the jump to main. MIT.

    .section .vectors,"ax"
    .long   0x0007F000          | SSP: below the mailbox at 7F000h
    .long   _start
    .rept   22                  | 2-23: bus/address error, illegal, ... reserved
    .long   halt
    .endr
    .long   halt                | 24: spurious
    .long   level1, level2, level3, level4, level5, level6, level7
    .rept   224
    .long   halt
    .endr

    .text
    .globl  _start
_start:
    move.w  #0x2700, %sr
    jsr     main
halt:
    bra.s   halt
