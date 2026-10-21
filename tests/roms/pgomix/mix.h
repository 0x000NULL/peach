/* pgomix: what the SH-2s and the 68000 share. MIT. */
#ifndef PGOMIX_MIX_H
#define PGOMIX_MIX_H

/* sound RAM offsets: the waves the SH-2 writes (sndtest's layout) */
#define SINE_ADDR 0x40000 /* 1024 16-bit samples, one cycle */
#define TRI8_ADDR 0x42000 /* 256 8-bit samples, one triangle cycle */
#define SAW_ADDR 0x43000  /* 64 16-bit samples, one rising ramp */
#define DMA_ADDR 0x44000  /* the 68000's DMA block */

/* the sound mailbox (16-bit words) */
#define MBOX_ADDR 0x7F000
#define MBOX_MAGIC 0 /* 4D58h "MX" once the 68000 runs */
#define MBOX_TICKS 1 /* timer A interrupts taken */
#define MBOX_DMAS 2  /* SCSP DMA transfers finished */

#define VOICES 12

#endif
