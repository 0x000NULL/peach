/* pgomix's 68000 program (sndtest's layout): one flat image at sound RAM 0, vectors first. MIT. */
OUTPUT_FORMAT("elf32-m68k")
OUTPUT_ARCH(m68k)
ENTRY(_start)

SECTIONS
{
    . = 0;
    .vectors : { KEEP(*(.vectors)) }
    .text : { *(.text .text.*) }
    .rodata : ALIGN(2) { *(.rodata .rodata.*) }
    .data : ALIGN(2) { *(.data .data.*) }
    /* zeroed: the SH-2 clears sound RAM before it copies the image */
    .bss (NOLOAD) : ALIGN(2) { *(.bss .bss.* COMMON) }
    /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
