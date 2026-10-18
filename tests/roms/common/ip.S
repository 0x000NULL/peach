/* Our discs' IP code, placed after the 256-byte system ID (so it runs at 06002100h, where the
   boot enters the IP). It is ours, not Sega's security or area code: it jumps to the first-read
   file at the address the header names (F0h). MIT. */
    .section .text
    .global _ip_start
_ip_start:
    mov.l   first_read_field, r1
    mov.l   @r1, r0
    jmp     @r0
    nop

    .align  2
first_read_field:   .long   0x060020F0
