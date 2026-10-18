/* sndtest: what the SH-2 and the 68000 share, as sound RAM offsets. MIT. */
#ifndef SNDTEST_SND_H
#define SNDTEST_SND_H

/* the waves the SH-2 writes */
#define SINE_ADDR 0x40000   /* 1024 16-bit samples, one cycle */
#define TRI8_ADDR 0x42000   /* 256 8-bit samples, one triangle cycle */
#define SAW_ADDR 0x43000    /* 64 16-bit samples, one rising ramp */

/* the mailbox (16-bit words) */
#define MBOX_ADDR 0x7F000
#define MBOX_MAGIC 0        /* 534Eh "SN" once the 68000 runs */
#define MBOX_SECTION 1      /* the section playing, 1..9 */
#define MBOX_DONE 2         /* 1 when the last section is over */
#define MBOX_FAIL 3         /* bit 0 DMA, 1 timer A, 2 the 1Fs interrupt, 3 DMA interrupt */
#define MBOX_TICKS 4        /* timer A interrupts taken */

#define SECTIONS 9

#endif
