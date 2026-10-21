/* sndtest2: what the SH-2 and the 68000 share, as sound RAM offsets. MIT. */
#ifndef SNDTEST2_SND_H
#define SNDTEST2_SND_H

/* the waves the SH-2 writes */
#define SINE_ADDR 0x40000   /* 1024 16-bit samples, one cycle */
#define FLAT_ADDR 0x44000   /* 2048 16-bit samples of 1234h (SBCTL/SSCTL, MIXS, the latch) */
#define LONG_ADDR 0x50000   /* the CA slot plays from here: 65535 samples of anything */

/* the mailbox (16-bit words) */
#define MBOX_ADDR 0x7F000
#define MBOX_MAGIC 0        /* 534Eh "SN" once the 68000 runs */
#define MBOX_SECTION 1      /* the section playing, 1..SECTIONS */
#define MBOX_DONE 2         /* 1 when the last section is over */
#define MBOX_FAIL 3         /* a bit per failed check (FAIL_*) */
#define MBOX_TICKS 4        /* timer A interrupts taken */
#define MBOX_TIMB 5         /* timer B interrupts in ten ticks */
#define MBOX_TIMC 6         /* timer C interrupts in ten ticks */
#define MBOX_CA 7           /* CA after four ticks */
#define MBOX_MIXS 8         /* MIXS 5, bits 19-4 */

#define FAIL_LATCH 0x0001   /* KYONEX: a second ON restarted an ended one-shot, or OFF/ON didn't */
#define FAIL_TIMB 0x0002
#define FAIL_TIMC 0x0004
#define FAIL_LEVEL 0x0008   /* an interrupt came in at a level nothing was given */
#define FAIL_CA 0x0010
#define FAIL_MIXS 0x0020
#define FAIL_STWINH 0x0040  /* the CPU's SOUS words were overwritten under STWINH */
#define FAIL_WO 0x0080      /* a write-only register read back nonzero */
#define FAIL_MIDI 0x0100    /* MOBUF raised no MIDI-out interrupt */
#define FAIL_DGATE 0x0200
#define FAIL_SBCTL1 0x0400
#define FAIL_SBCTL2 0x0800
#define FAIL_SSCTL2 0x1000
#define FAIL_TIMA 0x2000    /* timer A stopped */

#define SECTIONS 5

#endif
