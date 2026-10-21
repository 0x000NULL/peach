/* pgomix's 68000 program: keeps twelve slots playing looped waves (the sine, the 8-bit triangle
   and the saw the SH-2 wrote), and on every timer A interrupt moves one slot's pitch and pan and
   re-keys it; every 16 ticks it runs an SCSP DMA (to the DSP's MADRS words and back). It never
   stops. Registers from ST-077 Figs 4.2, 4.3 (sndtest's use of them). MIT. */
#include "../mix.h"

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;

#define SCSP(o) (*(volatile u16 *)(0x100000 + (o)))
#define SLOT(s, w) SCSP((s) * 0x20 + (w))
#define MBOX(i) (*(volatile u16 *)(MBOX_ADDR + 2 * (i)))
#define RAM16(a) (*(volatile u16 *)(a))

/* slot words (Fig 4.2) */
#define KX 0x1000
#define KB 0x0800
#define LOOP_NORMAL (1 << 5)
#define LOOP_ALT (3 << 5)
#define PCM8 0x10
#define EG_FLAT 0x001F         /* AR 31, no decay */
#define EG_REL (0x3C00 | 0x14) /* RR 14h */
#define DIRECT(pan) (0xE000 | (pan) << 8)

/* timer A at 64 samples a count, 69 counts: 4416 samples, 0.1 s */
#define TIMA_RELOAD (0x0600 | (256 - 69))

static volatile u16 ticks, dmas;

void __attribute__((interrupt_handler)) level5(void)
{
    SCSP(0x422) = 0x40; /* SCIRE timer A */
    SCSP(0x418) = TIMA_RELOAD;
    ticks++;
}

void __attribute__((interrupt_handler)) level3(void)
{
    SCSP(0x422) = 0x10; /* SCIRE DMA end */
    dmas++;
    MBOX(MBOX_DMAS) = dmas;
}

void __attribute__((interrupt_handler)) level1(void) {}
void __attribute__((interrupt_handler)) level2(void) {}
void __attribute__((interrupt_handler)) level4(void) {}
void __attribute__((interrupt_handler)) level6(void) {}
void __attribute__((interrupt_handler)) level7(void) {}

static void key_execute(void)
{
    SLOT(0, 0) = SLOT(0, 0) | KX;
}

/* voice s: wave `kind` (0 sine, 1 triangle, 2 saw), at a pitch and pan from s */
static void voice(int s, int kind)
{
    u16 w0, sa, lea, fns, oct;
    switch (kind) {
    case 0:
        w0 = LOOP_NORMAL | (SINE_ADDR >> 16);
        sa = SINE_ADDR & 0xFFFF;
        lea = 1024;
        break;
    case 1:
        w0 = LOOP_NORMAL | PCM8 | (TRI8_ADDR >> 16);
        sa = TRI8_ADDR & 0xFFFF;
        lea = 256;
        break;
    default:
        w0 = LOOP_ALT | (SAW_ADDR >> 16);
        sa = SAW_ADDR & 0xFFFF;
        lea = 64;
        break;
    }
    oct = (u16)(s & 3);
    fns = (u16)(200 + (s << 6) - (s << 1) - s); /* 200 + 61 s, no 32-bit multiply on the 68000 */
    SLOT(s, 0x16) = DIRECT(((s << 2) + s) & 0x1F);
    SLOT(s, 0x14) = 0;
    SLOT(s, 0x12) = 0;
    SLOT(s, 0x10) = (u16)(oct << 11 | fns);
    SLOT(s, 0x0E) = 0;
    SLOT(s, 0x0C) = 0x0030; /* TL: twelve voices at once */
    SLOT(s, 0x0A) = EG_REL;
    SLOT(s, 0x08) = EG_FLAT;
    SLOT(s, 0x06) = lea;
    SLOT(s, 0x04) = 0;
    SLOT(s, 0x02) = sa;
    SLOT(s, 0x00) = w0 | KB;
}

static void dma(u16 tick)
{
    int i;
    for (i = 0; i < 8; i++)
        RAM16(DMA_ADDR + 2 * i) = (u16)(tick + i);
    SCSP(0x412) = DMA_ADDR & 0xFFFF;
    SCSP(0x414) = (DMA_ADDR >> 16) << 12 | 0x780;
    SCSP(0x416) = 0x1000 | 16; /* DEXE, to the registers, 8 words */
}

int main(void)
{
    u16 seen = 0, t;
    int s, k;
    SCSP(0x400) = 0x0200 | 12; /* MEM4MB, MVOL 12 */
    /* timer A level 5 (101b), DMA end level 3 (011b): SCILV0-2 by source bit (Fig 4.65) */
    SCSP(0x424) = 0x50;
    SCSP(0x426) = 0x10;
    SCSP(0x428) = 0x40;
    SCSP(0x422) = 0x7FF;
    SCSP(0x41E) = 0x50;
    for (s = 0, k = 0; s < VOICES; s++, k = k == 2 ? 0 : k + 1)
        voice(s, k);
    key_execute();
    MBOX(MBOX_MAGIC) = 0x4D58;
    SCSP(0x418) = TIMA_RELOAD;
    __asm__ volatile("move.w #0x2000, %%sr" ::: "memory");
    for (;;) {
        t = ticks;
        if (t == seen)
            continue;
        seen = t;
        MBOX(MBOX_TICKS) = t;
        s = s + 1 >= VOICES ? 0 : s + 1; /* the next slot, round robin (no libgcc division) */
        /* a new pitch and pan, key off then on */
        SLOT(s, 0x00) = SLOT(s, 0x00) & ~KB;
        key_execute();
        SLOT(s, 0x10) = (u16)((t & 3) << 11 | (200 + (((t << 5) + (t << 2) + t) & 0x1FF)));
        SLOT(s, 0x16) = DIRECT(((t << 3) - t) & 0x1F);
        SLOT(s, 0x00) = SLOT(s, 0x00) | KB;
        key_execute();
        if ((t & 15) == 0)
            dma(t);
    }
    return 0;
}
