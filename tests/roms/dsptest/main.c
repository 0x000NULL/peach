/* dsptest: the SCU DSP driven from the master the way the SCU User's Manual describes (ST-097
   §2.3 pp.34-38, §3.3 pp.51-54, chapter 4): the program loaded through PPAF/PPD, started with
   EX, its end seen as the DSP-end status (IST bit 5) and the E flag; data read back through
   PDA/PDD and by the DSP's own DMA into work RAM. Instruction words follow chapter 4's
   encodings. MIT. */
#include "saturn.h"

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

/* chapter 4's fields */
#define OP(alu) ((u32)(alu) << 26)
#define ALU_ADD 4
#define MOV_P(s) (3u << 23 | (u32)(s) << 20) /* X bus: MOV [s],P */
#define CLR_A (1u << 17)                     /* Y bus */
#define MOV_ALU_A (2u << 17)                 /* Y bus */
#define MOV_SIMM(imm, d) (1u << 12 | (u32)(d) << 8 | ((u32)(imm) & 0xFF)) /* D1 bus */
#define MOV_SD(s, d) (3u << 12 | (u32)(d) << 8 | (u32)(s))                /* D1 bus */
#define MVI(imm, d) (0x80000000u | (u32)(d) << 26 | ((u32)(imm) & 0x1FFFFFF))
#define DMA_IN(ram, n) (0xC0000000u | 1u << 15 | (u32)(ram) << 8 | (u32)(n))
#define DMA_OUT(ram, n) (0xC0000000u | 1u << 15 | 1u << 12 | (u32)(ram) << 8 | (u32)(n))
#define LPS 0xE8000000u
#define ENDI 0xF8000000u
/* sources and destinations */
#define S_MC0 4 /* X/Y: MC0, counting CT0 */
#define D_MC1 1
#define D_RA0 6
#define D_WA0 7
#define D_LOP 10
#define D_CT0 12
#define D_CT1 13
#define S_ALL 9

#define PPAF_EX (1u << 16)
#define PPAF_LE (1u << 15)
#define PPAF_E (1u << 18)

static u32 src[8] __attribute__((aligned(16)));
static u32 dst[4] __attribute__((aligned(16)));

#define T32(p) ((volatile u32 *)THROUGH(p))
#define PHYS(p) ((u32)(p) & 0x07FFFFFFu)

int main(void)
{
    u32 i, prog[12], n, spin, ppaf;
    tty_init();
    tty_print("dsptest\n");
    for (i = 0; i < 8; i++)
        T32(&src[i])[0] = 0x01010101u * (i + 1);
    T32(&dst[0])[0] = 0;

    prog[0] = MVI(PHYS(src) >> 2, D_RA0);
    prog[1] = DMA_IN(0, 8);          /* src[0..8] into RAM0 */
    prog[2] = MOV_SIMM(0, D_CT0);    /* back to RAM0[0] */
    prog[3] = MOV_P(S_MC0) | CLR_A;  /* P = RAM0[0], A = 0 */
    prog[4] = MOV_SIMM(7, D_LOP);
    prog[5] = LPS;                   /* the next instruction 8 times */
    prog[6] = OP(ALU_ADD) | MOV_ALU_A | MOV_P(S_MC0); /* A += P; P = next */
    prog[7] = MOV_SD(S_ALL, D_MC1);  /* RAM1[0] = A low */
    prog[8] = MOV_SIMM(0, D_CT1);    /* MC1 counted CT1 up: back to RAM1[0] */
    prog[9] = MVI(PHYS(dst) >> 2, D_WA0);
    prog[10] = DMA_OUT(1, 1);        /* RAM1[0] to dst */
    prog[11] = ENDI;
    n = sizeof prog / sizeof prog[0];

    /* load (pp.34-35): stop, set the program RAM address, write the words */
    SCU_PPAF = 0;
    SCU_PPAF = PPAF_LE | 0;
    for (i = 0; i < n; i++)
        SCU_PPD = prog[i];
    SCU_IST = ~(1u << 5);
    SCU_PPAF = PPAF_LE | 0;
    SCU_PPAF = PPAF_EX;
    for (spin = 0; !(SCU_IST & 1u << 5) && spin < 1000000; spin++)
        ;
    check("dsp end status", (SCU_IST >> 5) & 1, 1);
    ppaf = SCU_PPAF;
    check("ppaf stopped", ppaf & PPAF_EX, 0);
    check("ppaf end flag", (ppaf & PPAF_E) != 0, 1);
    check("ppaf end flag clears on read", SCU_PPAF & PPAF_E, 0);
    check("sum by dma", T32(&dst[0])[0], 0x01010101u * 36);
    /* read RAM1[0] and RAM0[1] back through the data port (pp.36-37) */
    SCU_PDA = 0x40;
    check("ram1 through pdd", SCU_PDD, 0x01010101u * 36);
    SCU_PDA = 0x01;
    check("ram0 through pdd", SCU_PDD, 0x02020202u);
    check("pdd counts up", SCU_PDD, 0x03030303u);
    SCU_IST = ~(1u << 5);
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
