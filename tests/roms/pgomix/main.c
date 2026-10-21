/* pgomix (M6): a steady workload for the PGO profile (scripts/pgo-build.sh), so the profile is
   trained on what a game's frame keeps every unit doing, from our own program alone. Built from
   the hardware manuals in CLEAN-ROOM and our other programs, never from a title. Every frame:

   - the master and the slave each move half of 60 objects (a sine table, MUL/MAC arithmetic,
     the on-chip divider for a perspective scale) and write their VDP1 commands into one list
     in work RAM through the cache-through area; the master starts the slave through MINIT and
     waits on its SINIT (the FRT input capture, as dualcpu); each also runs a cached loop over a
     private table;
   - SCU DMA level 0 copies the list into VDP1 VRAM, level 1 one row of NBG1's map into VDP2
     VRAM, each waited on through its end interrupt (vectors 4Bh, 4Ah), and V-blank-in (40h)
     paces the frame;
   - VDP1 draws the list at each frame change (polygons, Gouraud polygons, normal, scaled and
     distorted RGB sprites), shown by VDP2 as sprites over vdp2test's four scroll screens, which
     scroll every frame, with one color RAM entry cycling;
   - the 68000 keeps twelve SCSP slots playing and re-keys one every 0.1 s (snd/).

   The CD block is not driven: no own program uses the CD block's observed wire format
   (CLEAN-ROOM), so its coverage is the boot's first read. After 300 frames the program checks
   its counters and reports PASS or FAILED, and keeps running the workload. MIT. */
#include "../vdp1test/vdp1.h"
#include "../vdp2test/vdp2.h"
#include "mix.h"

void irq_0(void), irq_1(void), irq_2(void), irq_3(void), irq_4(void), irq_5(void), irq_6(void);
void irq_7(void), irq_8(void), irq_9(void), irq_10(void), irq_11(void), irq_12(void), irq_13(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);

extern const u8 snd_image[], snd_image_end[];

#define SPCTL V2REG(0xE0)
#define PRISA V2REG(0xF0)
#define SCXIN1 V2REG(0x80)
#define SCYIN1 V2REG(0x84)
#define SCXN2 V2REG(0x90)
#define SCYN2 V2REG(0x92)

#define SOUND_RAM 0x25A00000u
#define MBOX(i) REG16(SOUND_RAM + MBOX_ADDR + 2 * (i))

#define PHYS(p) ((u32)(p) & 0x07FFFFFFu)
#define OBJECTS 60
#define CMDS (OBJECTS + 3)
#define TEX 0x8000u     /* VDP1 VRAM: a 16 x 16 RGB texture */
#define GOURAUD 0x9000u /* VDP1 VRAM: four Gouraud tables */
#define CHECK_FRAME 300

/* the list both CPUs fill, 20h a command; the SCU reads it, so it is written cache-through */
static u16 list[CMDS][16] __attribute__((aligned(16)));
#define LIST(n) ((volatile u16 *)THROUGH(list[n]))
/* one row of NBG1's map (2-word names, 64 cells) */
static u32 row[64] __attribute__((aligned(16)));

static s32 sine[256];
static u32 table[2][512]; /* each CPU's private, cached work */

/* the master and slave's handshake, cache-through */
#define SHARED ((volatile u32 *)THROUGH(0x060A0000))
/* SHARED[0] frame for the slave, [1] slave rounds, [2] slave checksum */

volatile u32 vbl, dma0, dma1;

void irq_c(u32 n)
{
    if (n == 0)
        vbl++;
    else if (n == 11)
        dma0++;
    else if (n == 10)
        dma1++;
}

/* x >> k, arithmetic, for constant k: the SH-2 has no multi-bit arithmetic shift and gcc would
   call libgcc */
static inline s32 asr(s32 x, int k)
{
    u32 u = (u32)x >> k;
    return (s32)(x < 0 ? u | ~(0xFFFFFFFFu >> k) : u);
}

/* the on-chip divider (SH7604 §9): 32 by 32 bits, the quotient read back */
static inline u32 divu(u32 n, u32 d)
{
    DVSR = d;
    DVDNT = n;
    return DVDNT;
}

static void sine_table(void)
{
    /* sndtest's "magic circle", 256 steps: k = 2 sin(pi/256) in 1/65536 */
    s32 c = 0x4000 << 8, s = 0, i;
    for (i = 0; i < 256; i++) {
        sine[i] = asr(s, 8);
        c -= asr(asr(s, 8) * 1608, 8);
        s += asr(asr(c, 8) * 1608, 8);
    }
}

static void put(int n, u16 ctrl, u16 pmod, u16 colr, u16 srca, u16 size, s16 xa, s16 ya, s16 xb, s16 yb,
                s16 xc, s16 yc, s16 xd, s16 yd, u16 grda)
{
    volatile u16 *c = LIST(n);
    c[0] = ctrl;
    c[1] = 0;
    c[2] = pmod;
    c[3] = colr;
    c[4] = srca;
    c[5] = size;
    c[6] = (u16)xa;
    c[7] = (u16)ya;
    c[8] = (u16)xb;
    c[9] = (u16)yb;
    c[10] = (u16)xc;
    c[11] = (u16)yc;
    c[12] = (u16)xd;
    c[13] = (u16)yd;
    c[14] = grda;
    c[15] = 0;
}

/* object i at frame f: command 2 + i */
static void object(u32 i, u32 f)
{
    u32 a = (f * (1 + (i & 3)) + i * 11) & 255;
    s32 x = 160 + asr(sine[a] * (s32)(40 + 2 * i), 14);
    s32 y = 112 + asr(sine[(a + 64) & 255] * (s32)(30 + i), 14);
    u32 z = (u32)(384 + asr(sine[(a * 3) & 255], 6));
    s32 h = (s32)divu(6144, z);
    s32 cx = asr(sine[(a + 64) & 255] * h, 14), sx = asr(sine[a] * h, 14);
    u16 rgb = (u16)(0x8000 | ((i * 3) & 31) | ((f + i) & 31) << 5 | ((31 - i) & 31) << 10);
    const u16 nt = PMOD_NONTEXTURED;
    int n = 2 + (int)i;
    switch (i - 5 * divu(i, 5)) { /* i % 5 without libgcc */
    case 0:
        put(n, CMD_POLYGON, nt, rgb, 0, 0, x - h, y - h, x + h, y - h, x + h, y + h, x - h, y + h, 0);
        break;
    case 1:
        put(n, CMD_POLYGON, nt | 4, rgb, 0, 0, x - h, y - h, x + h, y - h, x + h, y + h, x - h, y + h,
            (u16)((GOURAUD + 8 * (i & 3)) / 8));
        break;
    case 2:
        put(n, CMD_NORMAL, PMOD_COLOR(5), 0, TEX / 8, 2 << 8 | 16, x - 8, y - 8, 0, 0, 0, 0, 0, 0, 0);
        break;
    case 3:
        put(n, CMD_SCALED, PMOD_COLOR(5), 0, TEX / 8, 2 << 8 | 16, x - h, y - h, 0, 0, x + h, y + h, 0, 0, 0);
        break;
    default:
        /* rotated by a: corners (+-h, +-h) turned */
        put(n, CMD_DISTORTED, PMOD_COLOR(5), 0, TEX / 8, 2 << 8 | 16, x - cx + sx, y - sx - cx, x + cx + sx,
            y + sx - cx, x + cx - sx, y + sx + cx, x - cx - sx, y - sx + cx, 0);
        break;
    }
}

/* a cached loop over a CPU's own table: multiply-accumulate and compare, the checksum returned */
static u32 private_work(u32 *t, u32 f)
{
    u32 i, sum = 0;
    for (i = 0; i < 512; i++) {
        t[i] = t[i] * 1103515245u + f + i;
        sum += t[i] >> 7;
        if ((t[i] & 0xFF) < 0x20)
            sum ^= i;
    }
    return sum;
}

static void wait_capture(void)
{
    u32 n = 0;
    while (!(FRT_FTCSR & 0x80) && ++n < 2000000)
        ;
    FRT_FTCSR = 0; /* clear ICF (read 1, write 0) */
}

void slave_main(void)
{
    u32 f, i;
    FRT_TIER = 0x01; /* poll the capture flag, no interrupt (dualcpu) */
    for (;;) {
        wait_capture();
        f = SHARED[0];
        for (i = OBJECTS / 2; i < OBJECTS; i++)
            object(i, f);
        SHARED[2] = private_work(table[1], f);
        SHARED[1] = SHARED[1] + 1;
        SINIT = 0; /* signal the master */
    }
}

static void textures(void)
{
    u32 x, y;
    volatile u16 *tex = (volatile u16 *)VDP1_VRAM_AT(TEX);
    volatile u16 *gour = (volatile u16 *)VDP1_VRAM_AT(GOURAUD);
    for (y = 0; y < 16; y++)
        for (x = 0; x < 16; x++)
            tex[16 * y + x] = (u16)(0x8000 | (2 * x) | (2 * y) << 5 | (x ^ y) << 10);
    for (x = 0; x < 16; x++)
        gour[x] = (u16)((0x10 + (x & 15)) << 10 | (0x1F - x) << 5 | (0x08 + x));
}

/* vdp2test's four scroll screens (see its header), the sprites over them */
static void screens(void)
{
    u32 x, y, i;
    TVMD = 0x0000;
    RAMCTL = 0x1000;
    for (i = 0; i < 2048; i++)
        CRAM16(i) = 0;
    VRAM16(0x7FFFE) = RGB(0, 0, 8);
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;
    for (i = 0; i < 32; i++) {
        VRAM8(0x2000 + i) = 0x11;
        VRAM8(0x2020 + i) = 0x00;
        VRAM8(0x2040 + i) = 0x11;
    }
    for (y = 0; y < 8; y++)
        for (x = 0; x < 8; x++) {
            VRAM8(0x4000 + y * 8 + x) = (u8)(0x10 + x);
            VRAM8(0x4040 + y * 8 + x) = 0;
        }
    for (i = 0; i < 4; i++) {
        u32 c;
        for (c = 0; c < 32; c++) {
            VRAM8(0x6000 + i * 32 + c) = (u8)((2 + i) * 0x11);
            VRAM8(0x6080 + i * 32 + c) = 0;
        }
    }
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM16((y * 64 + x) * 2) = (x + y) & 1 ? 0x0101 : 0x0100;
    PNCN(0) = 0x8000;
    MPABN(0) = 0x0000;
    MPCDN(0) = 0x0000;
    CRAM16(0x01) = RGB(31, 0, 0);
    for (y = 0; y < 64; y++)
        for (x = 0; x < 64; x++)
            VRAM32(0x8000 + (y * 64 + x) * 4) = (y & 7) < 4 ? 0x00100200 : 0x00100202;
    PNCN(1) = 0x0000;
    MPABN(1) = 0x0202;
    MPCDN(1) = 0x0202;
    for (i = 0; i < 8; i++)
        CRAM16(0x110 + i) = RGB(0, (u16)(4 * i + 3), (u16)(31 - 4 * i));
    for (i = 0; i < 0x800; i += 2)
        VRAM16(0x10000 + i) = 0x20C1;
    for (y = 0; y < 32; y += 4)
        for (x = 0; x < 32; x += 5)
            VRAM16(0x10000 + (y * 32 + x) * 2) = 0x20C0;
    PNCN(2) = 0x8000;
    MPABN(2) = 0x2020;
    MPCDN(2) = 0x2020;
    CRAM16(0x22) = RGB(31, 31, 0);
    CRAM16(0x23) = RGB(0, 31, 31);
    CRAM16(0x24) = RGB(31, 0, 31);
    CRAM16(0x25) = RGB(31, 31, 31);
    for (i = 0; i < 0x2000; i += 2)
        VRAM16(0x18000 + i) = 0x0101;
    for (y = 20; y < 28; y++)
        for (x = 0; x < 64; x++)
            VRAM16(0x18000 + (y * 64 + x) * 2) = 0x3102;
    PNCN(3) = 0x8000;
    MPABN(3) = 0x0C0C;
    MPCDN(3) = 0x0C0C;
    CRAM16(0x31) = RGB(0, 31, 0);
    CHCTLA = 0x1000;
    CHCTLB = 0x0001;
    PLSZ = 0x0000;
    MPOFN = 0x0000;
    CRAOFA = 0x0000;
    ZMXIN0 = 1;
    ZMYIN0 = 1;
    ZMXIN1 = 1;
    ZMYIN1 = 1;
    PRINA = 0x0403;
    PRINB = 0x0205;
    SPCTL = 0x0020; /* type 0, SPCLMD = 1: RGB sprites */
    PRISA = 0x0606; /* sprites over every scroll screen */
    BGON = 0x000F;
}

static void sound(void)
{
    volatile u32 *ram = (volatile u32 *)SOUND_RAM;
    volatile s16 *sw = (volatile s16 *)(SOUND_RAM + SINE_ADDR);
    volatile signed char *tri = (volatile signed char *)(SOUND_RAM + TRI8_ADDR);
    volatile s16 *saw = (volatile s16 *)(SOUND_RAM + SAW_ADDR);
    const u8 *p;
    u32 i;
    for (i = 0; i < 0x80000 / 4; i++)
        ram[i] = 0;
    for (p = snd_image, i = 0; p < snd_image_end; p++, i++)
        REG8(SOUND_RAM + i) = *p;
    for (i = 0; i < 1024; i++)
        sw[i] = (s16)sine[(i >> 2) & 255];
    for (i = 0; i < 256; i++)
        tri[i] = (signed char)(i < 128 ? -128 + 2 * (s32)i : 127 - 2 * ((s32)i - 128));
    for (i = 0; i < 64; i++)
        saw[i] = (s16)(-0x4000 + (s32)i * 0x200);
    smpc_command(0x06); /* SNDON */
}

static void dma_go(u32 l, u32 r, u32 w, u32 c)
{
    SCU_DR(l) = r;
    SCU_DW(l) = w;
    SCU_DC(l) = c;
    SCU_DAD(l) = 0x101; /* read add 4, write add 2: to the B-bus */
    SCU_DMD(l) = 7;     /* started by DEN */
    SCU_DEN(l) = 0x101;
}

static void wait_count(volatile u32 *c, u32 want)
{
    u32 spin = 0;
    while (*c < want && ++spin < 4000000)
        ;
}

static int failures;

static void check(const char *what, u32 got, u32 want)
{
    if (got == want)
        return;
    failures++;
    tty_print("FAIL ");
    tty_print(what);
    tty_print(" got ");
    tty_hex(got);
    tty_print(" want ");
    tty_hex(want);
    tty_print("\n");
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr(), f = 0, seen, i, sum = 0, rounds = 0;
    void (*const stubs[14])(void) = { irq_0, irq_1, irq_2, irq_3, irq_4, irq_5, irq_6,
                                      irq_7, irq_8, irq_9, irq_10, irq_11, irq_12, irq_13 };
    tty_init();
    tty_print("pgomix\n");
    sine_table();
    for (i = 0; i < 512; i++) {
        table[0][i] = i;
        table[1][i] = 3 * i;
    }
    screens();
    textures();
    sound();

    /* the list's fixed part: system clip, local coordinates, the end */
    put(0, CMD_SYSTEM_CLIP, 0, 0, 0, 0, 0, 0, 0, 0, 319, 223, 0, 0, 0);
    put(1, CMD_LOCAL, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    LIST(CMDS - 1)[0] = CMD_END;
    VDP1_TVMR = 0;
    VDP1_FBCR = 0;
    VDP1_EWDR = 0;
    VDP1_EWLR = 0;
    VDP1_EWRR = (320 / 8) << 9 | 223;
    VDP1_PTMR = 2; /* draw at each frame change */
    TVMD = 0x8000;

    for (i = 0; i < 14; i++)
        vbr[0x40 + i] = (u32)stubs[i];
    SCU_IMS = 0xBFFF & ~(1u << 0 | 1u << 10 | 1u << 11);
    set_sr(get_sr() & ~0xF0u);

    for (i = 0; i < 3; i++)
        SHARED[i] = 0;
    FRT_TIER = 0x01;
    FRT_FTCSR = 0;
    SLAVE_ENTRY = (u32)slave_main;
    smpc_command(SMPC_SSHON);

    for (;;) {
        seen = vbl;
        wait_count(&vbl, seen + 1);
        f++;
        /* the scroll screens move, one color cycles */
        SCXIN0 = (u16)(f & 511);
        SCYIN0 = (u16)((f >> 1) & 511);
        SCXIN1 = (u16)((512 - f) & 511);
        SCYIN1 = (u16)((f * 3) & 511);
        SCXN2 = (u16)((f >> 2) & 511);
        SCYN2 = (u16)(f & 255);
        SCXN3 = (u16)((f * 2) & 511);
        CRAM16(0x01) = RGB((u16)(f & 31), 0, (u16)((f >> 5) & 31));

        /* the slave's half */
        SHARED[0] = f;
        MINIT = 0;
        for (i = 0; i < OBJECTS / 2; i++)
            object(i, f);
        sum += private_work(table[0], f);
        wait_capture();
        rounds = SHARED[1];

        /* NBG1's map row f % 64 and the list, by DMA */
        for (i = 0; i < 64; i++)
            ((volatile u32 *)THROUGH(row))[i] = ((i + f) & 7) < 4 ? 0x00100200 : 0x00100202;
        seen = dma1;
        dma_go(1, PHYS(row), PHYS(VDP2_VRAM) + 0x8000 + (f & 63) * 256, 256);
        wait_count(&dma1, seen + 1);
        seen = dma0;
        dma_go(0, PHYS(list), PHYS(VDP1_VRAM), CMDS * 32);
        wait_count(&dma0, seen + 1);

        if (f == CHECK_FRAME) {
            check("slave rounds", rounds, f);
            check("list copies", dma0, f);
            check("map copies", dma1, f);
            check("v-blanks", vbl >= f, 1);
            check("68000 runs", MBOX(MBOX_MAGIC), 0x4D58);
            check("timer A ticks", MBOX(MBOX_TICKS) > 20, 1);
            check("SCSP DMAs", MBOX(MBOX_DMAS) > 0, 1);
            check("slave sum", SHARED[2] != 0 && sum != 0, 1);
            tty_print(failures ? "FAILED\n" : "PASS\n");
            tty_done(failures == 0);
        }
        tty_beat();
    }
    return 0;
}
