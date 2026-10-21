/* The SCU interrupt stubs, shared with scutest (they call irq_c(n), n = vector - 40h), and the
   68000 program's image, built first by rom-compile.sh. MIT. */
#include "../scutest/irq.S"

    .section .rodata
    .align  2
    .global _snd_image
    .global _snd_image_end
_snd_image:
    .incbin "sndtest2-snd.bin"
_snd_image_end:
