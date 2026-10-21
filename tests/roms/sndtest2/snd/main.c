/* sndtest2's 68000 program: the register-level checks sndtest leaves out (docs/SCSP.md "The
   ST-077 audit"), each a bit in the mailbox's fail word, then five sections for the listening
   pass, each announced to the SH-2 with the main CPU interrupt (MCIPD bit 5). Registers from
   ST-077 Figs 4.2, 4.3. MIT. */
#include "../snd.h"

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;

#define SCSP(o) (*(volatile u16 *)(0x100000 + (o)))
#define SLOT(s, w) SCSP((s) * 0x20 + (w))
#define SOUS(i) SCSP(0x600 + 2 * (i))
#define MBOX(i) (*(volatile u16 *)(MBOX_ADDR + 2 * (i)))
#define RAM16(a) (*(volatile u16 *)(a))

/* slot words (Fig 4.2) */
#define KX 0x1000
#define KB 0x0800
#define LOOP_NORMAL (1 << 5)
#define SDIR 0x0100
#define STWINH 0x0200

/* a tick is timer A at 64 samples a count, 69 counts: 4416 samples, 0.1 s */
#define TIMA_RELOAD (0x0600 | (256 - 69))
/* timers B and C both every 1024 samples: 64 counts of 16 samples, 32 counts of 32 */
#define TIMB_RELOAD (0x0400 | (255 - 64))
#define TIMC_RELOAD (0x0500 | (255 - 32))

static volatile u16 ticks, dma_done, timb, timc;

static void fail(u16 bit)
{
    MBOX(MBOX_FAIL) |= bit;
}

void __attribute__((interrupt_handler)) level5(void)
{
    SCSP(0x422) = 0x40; /* SCIRE timer A */
    SCSP(0x418) = TIMA_RELOAD;
    ticks++;
    MBOX(MBOX_TICKS) = ticks;
}

/* timers B and C share SCILV's column 7 (Fig 4.65): one level, the pending bits tell them apart */
void __attribute__((interrupt_handler)) level4(void)
{
    u16 p = SCSP(0x420);
    if (p & 0x80) {
        SCSP(0x422) = 0x80;
        SCSP(0x41A) = TIMB_RELOAD;
        timb++;
    }
    if (p & 0x100) {
        SCSP(0x422) = 0x100;
        SCSP(0x41C) = TIMC_RELOAD;
        timc++;
    }
}

void __attribute__((interrupt_handler)) level3(void)
{
    SCSP(0x422) = 0x10; /* SCIRE DMA end */
    dma_done++;
}

void __attribute__((interrupt_handler)) level1(void) { fail(FAIL_LEVEL); }
void __attribute__((interrupt_handler)) level2(void) { fail(FAIL_LEVEL); }
void __attribute__((interrupt_handler)) level6(void) { fail(FAIL_LEVEL); }
void __attribute__((interrupt_handler)) level7(void) { fail(FAIL_LEVEL); }

static void wait_ticks(u16 n)
{
    u16 end = ticks + n;
    u32 spin = 0;
    while ((short)(ticks - end) < 0)
        if (++spin == 2000000) { /* no timer: give up on this wait */
            fail(FAIL_TIMA);
            return;
        }
}

/* about n samples: a dbra loop of 26 clocks a turn, 256 clocks a sample */
static void spin(u16 n)
{
    u32 k = (u32)n * 10;
    while (k--)
        __asm__ volatile("" ::: "memory");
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

/* FLAT, 2048 samples of 1234h, played as the data itself (SDIR) and not heard (DISDL 0) */
#define FLAT(loop, lea) \
    { { (loop) | (FLAT_ADDR >> 16), FLAT_ADDR & 0xFFFF, 0, (lea), 0x001F, 0x0000, SDIR, 0, 0, 0, 0, 0 } }

/* KYONEX's latch (Fig 4.8): a loop-off one-shot that ended stays off at another voice's KEY_ON;
   after an OFF it keys on again */
static void check_latch(void)
{
    static const struct voice once = FLAT(0, 2048), held = FLAT(LOOP_NORMAL, 2048);
    set(4, &once);
    set(5, &held);
    key(4, 1);
    spin(8);
    if (SOUS(4) != 0x1234)
        fail(FAIL_LATCH);
    wait_ticks(1); /* 4416 samples: the 2048-sample one-shot is over */
    if (SOUS(4) != 0)
        fail(FAIL_LATCH);
    key(5, 1); /* executes for every slot: slot 4's trigger is still on */
    spin(8);
    if (SOUS(4) != 0 || SOUS(5) != 0x1234)
        fail(FAIL_LATCH);
    key(4, 0);
    key(4, 1);
    spin(8);
    if (SOUS(4) != 0x1234)
        fail(FAIL_LATCH);
    key(4, 0);
    key(5, 0);
}

/* SBCTL (Table 4.11) and SSCTL 2 (Table 4.12) on 1234h, seen in the sound stack (SDIR) */
static void check_sbctl(void)
{
    static const struct voice v = FLAT(LOOP_NORMAL, 16);
    set(11, &v);
    key(11, 1);
    spin(8);
    SLOT(11, 0) = SLOT(11, 0) | 1 << 9; /* SBCTL 1: the bits other than the sign inverted */
    spin(8);
    if (SOUS(11) != (0x1234 ^ 0x7FFF))
        fail(FAIL_SBCTL1);
    SLOT(11, 0) = (SLOT(11, 0) & ~(3 << 9)) | 2 << 9; /* SBCTL 2: the sign inverted */
    spin(8);
    if (SOUS(11) != (0x1234 ^ 0x8000))
        fail(FAIL_SBCTL2);
    SLOT(11, 0) = (SLOT(11, 0) & ~(3 << 9)) | 2 << 7; /* SSCTL 2: all zero */
    spin(8);
    if (SOUS(11) != 0)
        fail(FAIL_SSCTL2);
    key(11, 0);
}

static void checks(void)
{
    static const struct voice mix = { { LOOP_NORMAL | (FLAT_ADDR >> 16), FLAT_ADDR & 0xFFFF, 0, 16, 0x001F, 0, SDIR, 0, 0, 0,
                                        5 << 3 | 6, 0 } };
    static const struct voice ca = { { LOOP_NORMAL | (LONG_ADDR >> 16), LONG_ADDR & 0xFFFF, 0, 0xFFFF, 0x001F, 0, 0, 0, 0, 0,
                                       0, 0 } };
    int i;

    check_latch();
    check_sbctl();

    /* the input mixer: 1234h at IMXL 6 into MIXS 5, (1234h << 4) >> 1 = 091A0h, at 100E80h + 4n
       (Figure 4.7, Table 4.26) */
    set(7, &mix);
    key(7, 1);
    spin(8);
    MBOX(MBOX_MIXS) = SCSP(0xE96);
    if (SCSP(0xE96) != 0x091A || (SCSP(0xE94) & 15) != 0)
        fail(FAIL_MIXS);
    key(7, 0);
    SLOT(7, 0x14) = 0;

    /* STWINH (p.46): slot 9 writes nothing to the stack, so the CPU's words stay; slot 10, off
       and not inhibited, writes its 0 over them */
    SLOT(9, 0x0C) = STWINH;
    SOUS(9) = 0x5A5A;
    SOUS(41) = 0x5A5A;
    SOUS(10) = 0x5A5A;
    spin(8);
    if (SOUS(9) != 0x5A5A || SOUS(41) != 0x5A5A || SOUS(10) != 0)
        fail(FAIL_STWINH);

    /* write-only registers read 0 (p.35): RBL/RBP, DMEA, DRGA, the timers, SCILV */
    SCSP(0x402) = 0x0181;
    SCSP(0x412) = 0xE200;
    SCSP(0x414) = 0x0780;
    {
        static const u16 wo[] = {0x402, 0x412, 0x414, 0x418, 0x41A, 0x41C, 0x424, 0x426, 0x428};
        for (i = 0; i < (int)(sizeof wo / sizeof wo[0]); i++)
            if (SCSP(wo[i]) != 0)
                fail(FAIL_WO);
    }
    SCSP(0x402) = 0;

    /* MOBUF: the byte "sent", the MIDI-out interrupt pending (bit 9, pp.92, 98) */
    SCSP(0x422) = 0x200;
    SCSP(0x406) = 0x0090;
    spin(8);
    if (!(SCSP(0x420) & 0x200))
        fail(FAIL_MIDI);
    SCSP(0x422) = 0x200;

    /* DGATE (p.101): registers to memory with the gate writes zeros */
    for (i = 0; i < 4; i++)
        RAM16(0x7E200 + 2 * i) = 0xFFFF;
    SCSP(0x412) = 0xE200;
    SCSP(0x414) = 0x0007 << 12 | 0x780;
    SCSP(0x416) = 0x7000 | 8; /* DGATE, DDIR to memory, DEXE, 4 words */
    while (SCSP(0x416) & 0x1000)
        ;
    for (i = 0; i < 4; i++)
        if (RAM16(0x7E200 + 2 * i) != 0)
            fail(FAIL_DGATE);

    /* CA (p.89): a slot at one sample a sample counts 4096 samples a step; four ticks are 17664
       samples, CA 4. MSLC picks the slot */
    wait_ticks(1);
    set(6, &ca);
    key(6, 1);
    wait_ticks(4);
    SCSP(0x408) = 6 << 11;
    MBOX(MBOX_CA) = SCSP(0x408) >> 7 & 15;
    if (MBOX(MBOX_CA) != 4)
        fail(FAIL_CA);
    key(6, 0);

    /* timers B and C, each every 1024 samples, on level 4 through SCILV's shared column 7, for
       ten ticks (44160 samples: 43 each) */
    timb = timc = 0;
    SCSP(0x422) = 0x180;
    SCSP(0x41A) = TIMB_RELOAD;
    SCSP(0x41C) = TIMC_RELOAD;
    SCSP(0x41E) = 0x50 | 0x180;
    wait_ticks(10);
    SCSP(0x41E) = 0x50;
    MBOX(MBOX_TIMB) = timb;
    MBOX(MBOX_TIMC) = timc;
    if (timb < 42 || timb > 44)
        fail(FAIL_TIMB);
    if (timc < 42 || timc > 44)
        fail(FAIL_TIMC);
}

/* the sine at 440 Hz: 1024-sample cycle, OCT 3 and FNS 284 (step 10.22), as sndtest's */
#define SINE_440 ((3 << 11) | 284)
#define SINE(eg, eg2, lfo) \
    { { LOOP_NORMAL | (SINE_ADDR >> 16), SINE_ADDR & 0xFFFF, 0, 1024, (eg), (eg2), 0, 0, SINE_440, (lfo), 0, 0xE000 } }
/* EG: AR 31, no decay; KRS off, RR 14h */
#define EG_FLAT 0x001F
#define EG_REL (0x3C00 | 0x14)

int main(void)
{
    static const struct voice tone = SINE(EG_FLAT, EG_REL, 0);
    struct voice v;
    int i;

    MBOX(MBOX_MAGIC) = 0x534E;
    SCSP(0x400) = 0x0200 | 15; /* MEM4MB, MVOL 15 */
    /* timer A level 5 (101b), timers B and C level 4 (100b, column 7), DMA end level 3 (011b):
       SCILV0-2 by source bit (Fig 4.65) */
    SCSP(0x424) = 0x50;
    SCSP(0x426) = 0x10;
    SCSP(0x428) = 0xC0;
    SCSP(0x422) = 0x7FF;
    SCSP(0x41E) = 0x50;
    __asm__ volatile("move.w #0x2000, %%sr" ::: "memory");
    SCSP(0x418) = TIMA_RELOAD;
    wait_ticks(1);
    checks();
    wait_ticks(1);

    /* 1: MVOL from 15 down in steps of 3 (12, 9, 6, 3): a 440 Hz sine, 0.3 s a step */
    section(1);
    set(0, &tone);
    key(0, 1);
    for (i = 15; i >= 3; i -= 3) {
        SCSP(0x400) = 0x0200 | i;
        wait_ticks(3);
    }
    key(0, 0);
    wait_ticks(2);
    SCSP(0x400) = 0x0200 | 15;

    /* 2: a slow attack (AR 0Ch) without EGHOLD, then with it: the second note is at full level
       for as long as the first one's attack takes (p.41) */
    section(2);
    v = tone;
    v.w[4] = 0x0C;
    set(0, &v);
    key(0, 1);
    wait_ticks(6);
    key(0, 0);
    wait_ticks(3);
    v.w[4] = 0x20 | 0x0C;
    set(0, &v);
    key(0, 1);
    wait_ticks(6);
    key(0, 0);
    wait_ticks(3);

    /* 3: tremolo, square (ALFOWS 1), 24 dB (ALFOS 7), at 1.39 Hz (LFOF 0Ch): loud and quiet in
       turns */
    section(3);
    set(0, &(struct voice)SINE(EG_FLAT, EG_REL, 0x0C << 10 | 1 << 3 | 7));
    key(0, 1);
    wait_ticks(15);
    key(0, 0);
    wait_ticks(2);

    /* 4: vibrato, square (PLFOWS 1), 494 cents (PLFOS 7), at 1.39 Hz: two pitches in turns */
    section(4);
    set(0, &(struct voice)SINE(EG_FLAT, EG_REL, 0x0C << 10 | 1 << 8 | 7 << 5));
    key(0, 1);
    wait_ticks(15);
    key(0, 0);
    wait_ticks(2);

    /* 5: silence */
    section(5);
    wait_ticks(5);
    MBOX(MBOX_DONE) = 1;
    for (;;)
        ;
    return 0;
}
