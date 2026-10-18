/* sndtest's 68000 program: checks the SCSP's DMA, timer A and interrupts, then plays nine
   sections for the listening pass (docs/SCSP.md "sndtest"), each announced to the SH-2 with the
   main CPU interrupt (MCIPD bit 5). Registers from ST-077 Figs 4.2, 4.3. MIT. */
#include "../snd.h"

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
#define LOOP_REVERSE (2 << 5)
#define LOOP_ALT (3 << 5)
#define PCM8 0x10

/* a tick is timer A at 64 samples a count, 69 counts: 4416 samples, 0.1 s */
#define TIMA_RELOAD (0x0600 | (256 - 69))

static volatile u16 ticks, dma_done;

void __attribute__((interrupt_handler)) level5(void)
{
    SCSP(0x422) = 0x40; /* SCIRE timer A */
    SCSP(0x418) = TIMA_RELOAD;
    ticks++;
    MBOX(MBOX_TICKS) = ticks;
}

void __attribute__((interrupt_handler)) level3(void)
{
    SCSP(0x422) = 0x10; /* SCIRE DMA end */
    dma_done++;
}

void __attribute__((interrupt_handler)) level1(void) {}
void __attribute__((interrupt_handler)) level2(void) {}
void __attribute__((interrupt_handler)) level4(void) {}
void __attribute__((interrupt_handler)) level6(void) {}
void __attribute__((interrupt_handler)) level7(void) {}

static void fail(u16 bit)
{
    MBOX(MBOX_FAIL) |= bit;
}

static void wait_ticks(u16 n)
{
    u16 end = ticks + n;
    u32 spin = 0;
    while ((short)(ticks - end) < 0)
        if (++spin == 2000000) { /* no timer: give up on this section */
            fail(2);
            return;
        }
}

static void section(u16 n)
{
    MBOX(MBOX_SECTION) = n;
    SCSP(0x42C) = 0x20; /* MCIPD bit 5: the SH-2's sound request */
}

/* one slot's twelve words */
struct voice {
    u16 w[12];
};

static void set(int s, const struct voice *v)
{
    int i;
    for (i = 11; i >= 0; i--)
        SLOT(s, 2 * i) = v->w[i];
}

/* KYONEX through slot 0, keeping its other bits */
static void key_execute(void)
{
    SLOT(0, 0) = SLOT(0, 0) | KX;
}

static void key(int s, int on)
{
    u16 w = SLOT(s, 0);
    SLOT(s, 0) = on ? (w | KB) : (w & ~KB);
    key_execute();
}

/* the sine at 440 Hz: 1024-sample cycle, OCT 3 and FNS 284 (step 10.22) */
#define SINE_440 ((3 << 11) | 284)
#define SINE(oct_fns, eg, eg2, tl, mix) \
    { { LOOP_NORMAL | (SINE_ADDR >> 16), SINE_ADDR & 0xFFFF, 0, 1024, (eg), (eg2), (tl), 0, (oct_fns), 0, 0, (mix) } }
/* EG: AR 31, no decay; KRS off, RR 14h */
#define EG_FLAT 0x001F
#define EG_REL (0x3C00 | 0x14)
#define DIRECT(pan) (0xE000 | (pan) << 8)

/* gcc may call these for structure copies (no libgcc, no libc) */
void *memcpy(void *d, const void *s, unsigned long n)
{
    u8 *p = d;
    const u8 *q = s;
    while (n--)
        *p++ = *q++;
    return d;
}

void *memset(void *d, int c, unsigned long n)
{
    u8 *p = d;
    while (n--)
        *p++ = c;
    return d;
}

static void checks(void)
{
    int i;
    u16 k;
    /* DMA: 4 words to the DSP's MADRS words (plain storage; the sound stack would be rewritten by
       the slots every sample) and back (pp.101-102); no 32-bit multiplies on the
       68000 without libgcc, so the pattern is summed */
    for (i = 0, k = 0x1111; i < 4; i++, k += 0x1111)
        RAM16(0x7E000 + 2 * i) = k;
    SCSP(0x412) = 0xE000;
    SCSP(0x414) = 0x0007 << 12 | 0x780;
    SCSP(0x416) = 0x1000 | 8; /* DEXE, to the registers, 4 words */
    while (SCSP(0x416) & 0x1000)
        ;
    for (i = 0, k = 0x1111; i < 4; i++, k += 0x1111)
        if (SCSP(0x780 + 2 * i) != k)
            fail(1);
    SCSP(0x412) = 0xE100;
    SCSP(0x416) = 0x3000 | 8; /* to memory */
    for (i = 0, k = 0x1111; i < 4; i++, k += 0x1111)
        if (RAM16(0x7E100 + 2 * i) != k)
            fail(1);
    if (dma_done != 2)
        fail(8);
    /* the per-sample interrupt is pending whatever the enables (p.96) */
    if (!(SCSP(0x420) & 0x400))
        fail(4);
}

int main(void)
{
    static const struct voice tone = SINE(SINE_440, EG_FLAT, EG_REL, 0, DIRECT(0));
    struct voice v;
    int i;

    MBOX(MBOX_MAGIC) = 0x534E;
    SCSP(0x400) = 0x0200 | 15; /* MEM4MB, MVOL 15 */
    /* timer A level 5 (101b), DMA end level 3 (011b): SCILV0-2 by source bit (Fig 4.65) */
    SCSP(0x424) = 0x50;
    SCSP(0x426) = 0x10;
    SCSP(0x428) = 0x40;
    SCSP(0x422) = 0x7FF;
    SCSP(0x41E) = 0x50;
    __asm__ volatile("move.w #0x2000, %%sr" ::: "memory");
    checks();
    SCSP(0x418) = TIMA_RELOAD;
    wait_ticks(1);

    /* 1: a 440 Hz sine, centre, then released */
    section(1);
    set(0, &tone);
    key(0, 1);
    wait_ticks(8);
    key(0, 0);
    wait_ticks(2);

    /* 2: the same tone left only, then right only (DIPAN 1Fh, 0Fh) */
    section(2);
    v = tone;
    v.w[11] = DIRECT(0x1F);
    set(0, &v);
    key(0, 1);
    wait_ticks(5);
    SLOT(0, 0x16) = DIRECT(0x0F);
    wait_ticks(5);
    key(0, 0);
    wait_ticks(2);

    /* 3: 8-bit PCM, a 256-sample triangle at 220 Hz (step 1.277: OCT 0, FNS 284) */
    section(3);
    v = tone;
    v.w[0] = LOOP_NORMAL | PCM8 | (TRI8_ADDR >> 16);
    v.w[1] = TRI8_ADDR & 0xFFFF;
    v.w[3] = 256;
    v.w[8] = 284;
    set(1, &v);
    key(1, 1);
    wait_ticks(6);
    key(1, 0);
    wait_ticks(2);

    /* 4: a 64-sample ramp (689 Hz) in the normal, reverse and alternative loops */
    section(4);
    for (i = 0; i < 3; i++) {
        static const u16 modes[3] = {LOOP_NORMAL, LOOP_REVERSE, LOOP_ALT};
        v = tone;
        v.w[0] = modes[i] | (SAW_ADDR >> 16);
        v.w[1] = SAW_ADDR & 0xFFFF;
        v.w[3] = 64;
        v.w[6] = 0x10; /* TL -6 dB: the ramp is loud */
        v.w[8] = 0;
        set(2, &v);
        key(2, 1);
        wait_ticks(4);
        key(2, 0);
        wait_ticks(1);
    }

    /* 5: the EG: a slow attack (AR 0Ch), decay 1 (D1R 0Ah) to DL 08h, decay 2 (D2R 04h), then
       the release (RR 08h) */
    section(5);
    v = tone;
    v.w[4] = 4 << 11 | 0x0A << 6 | 0x0C;
    v.w[5] = 0x3C00 | 8 << 5 | 8;
    set(0, &v);
    key(0, 1);
    wait_ticks(10);
    key(0, 0);
    wait_ticks(8);

    /* 6: FM: slot 2 (silent) modulates slot 3 at MDL 9, then A, B; MDXSL = MDYSL = 1Fh, slot 2's
       latest output for slot 3 (Table 4.16) */
    section(6);
    v = tone;
    v.w[11] = 0; /* the modulator is not heard */
    set(2, &v);
    v = tone;
    v.w[7] = 9 << 12 | 0x1F << 6 | 0x1F;
    set(3, &v);
    SLOT(2, 0) = SLOT(2, 0) | KB;
    SLOT(3, 0) = SLOT(3, 0) | KB;
    key_execute();
    wait_ticks(6);
    SLOT(3, 0x0E) = 0xA << 12 | 0x1F << 6 | 0x1F;
    wait_ticks(3);
    SLOT(3, 0x0E) = 0xB << 12 | 0x1F << 6 | 0x1F;
    wait_ticks(3);
    SLOT(2, 0) = SLOT(2, 0) & ~KB;
    key(3, 0);
    wait_ticks(2);

    /* 7: the LFO at 6.15 Hz (LFOF 14h), triangle: vibrato (PLFOS 5, 112 cents), then tremolo
       (ALFOS 6, 12 dB) */
    section(7);
    v = tone;
    v.w[9] = 0x14 << 10 | 2 << 8 | 5 << 5;
    set(0, &v);
    key(0, 1);
    wait_ticks(8);
    SLOT(0, 0x12) = 0x14 << 10 | 2 << 3 | 6;
    wait_ticks(8);
    key(0, 0);
    wait_ticks(2);

    /* 8: noise (SSCTL 1), decaying (D1R 0Eh to silence) */
    section(8);
    v = tone;
    v.w[0] = 1 << 7 | LOOP_NORMAL; /* the address pointer still runs: loop it */
    v.w[4] = 0x0E << 6 | 0x1F;
    v.w[5] = 0x3C00 | 0x1F << 5 | 0x14;
    v.w[6] = 0x20; /* TL -12 dB */
    set(0, &v);
    key(0, 1);
    wait_ticks(6);
    key(0, 0);
    wait_ticks(2);

    section(9);
    MBOX(MBOX_DONE) = 1;
    for (;;)
        ;
    return 0;
}
