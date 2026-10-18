/* cputest: self-checking SH-2 tests (M1). Each check prints a FAIL line with what it got and
   what it wanted; the program ends PASS when every check held. Expected values are the worked
   examples of Hitachi's SH-1/SH-2 Programming Manual (page numbers below) and the rules of the
   SH7604 Hardware Manual (cache, DIVU, FRT, exceptions). MIT. */
#include "saturn.h"

void t_addc(u32, u32, u32, u32 *);
void t_subc(u32, u32, u32, u32 *);
void t_addv(u32, u32, u32, u32 *);
void t_subv(u32, u32, u32, u32 *);
void t_negc(u32, u32, u32, u32 *);
void t_rotcl(u32, u32, u32, u32 *);
void t_rotcr(u32, u32, u32, u32 *);
void t_shar(u32, u32, u32, u32 *);
u32 t_cmpstr(u32, u32);
s32 t_divs(s32, s32);
void t_dmuls(u32, u32, u32 *);
void t_dmulu(u32, u32, u32 *);
u32 t_mull(u32, u32);
u32 t_mulsw(u32, u32);
u32 t_muluw(u32, u32);
void t_macw(void *, void *, u32, u32 *);
void t_macl(void *, void *, u32, u32 *);
u32 t_tas(volatile u8 *);
u32 t_xtrct(u32, u32);
u32 t_swapb(u32);
u32 t_swapw(u32);
u32 t_slot_pcrel(void);
void t_trapa(void);
void t_trapa_next(void);
void t_illegal(void);
void t_illegal_at(void);
u32 t_load_long(u32);
void t_load_long_next(void);
void h_trapa(void);
void h_illegal(void);
void h_addrerr(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);
void set_vbr(u32);

volatile u32 exc_vec, exc_pc;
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

static void flagop(const char *what, void (*f)(u32, u32, u32, u32 *), u32 a, u32 b, u32 t, u32 want, u32 want_t)
{
    u32 out[2];
    out[1] = t;
    f(a, b, t, out);
    check(what, out[0], want);
    check(what, out[1], want_t);
}

static void arithmetic(void)
{
    /* p.54, p.55, p.150, p.151, p.124 */
    flagop("addc", t_addc, 1, 0xFFFFFFFF, 0, 0, 1);
    flagop("addc t", t_addc, 0, 0, 1, 1, 0);
    flagop("addv", t_addv, 0x7FFFFFFE, 1, 0, 0x7FFFFFFF, 0);
    flagop("addv ovf", t_addv, 0x7FFFFFFE, 2, 0, 0x80000000, 1);
    flagop("subc", t_subc, 0, 1, 0, 0xFFFFFFFF, 1);
    flagop("subc t", t_subc, 0, 0, 1, 0xFFFFFFFF, 1);
    flagop("subv", t_subv, 0x80000001, 2, 0, 0x7FFFFFFF, 1);
    flagop("subv 2", t_subv, 0x7FFFFFFE, 0xFFFFFFFE, 0, 0x80000000, 1);
    flagop("negc", t_negc, 0, 1, 0, 0xFFFFFFFF, 1);
    flagop("negc t", t_negc, 0, 0, 1, 0xFFFFFFFF, 1);
    /* p.129, p.130, p.137 */
    flagop("rotcl", t_rotcl, 0x80000000, 0, 0, 0, 1);
    flagop("rotcr", t_rotcr, 1, 0, 1, 0x80000000, 1);
    flagop("shar", t_shar, 0x80000001, 0, 0, 0xC0000000, 1);
    /* p.76 */
    check("cmp/str", t_cmpstr(0x41424344, 0x58594359), 1);
    check("cmp/str no", t_cmpstr(0x41424344, 0x57585960), 0);
    check("xtrct", t_xtrct(0x01234567, 0x89ABCDEF), 0xCDEF0123);
    check("swap.b", t_swapb(0x12345678), 0x12347856);
    check("swap.w", t_swapw(0x12345678), 0x56781234);
}

static void division(void)
{
    /* p.83 Example 4 against the obvious results */
    static const s32 cases[][2] = {{100, 7}, {-100, 7}, {100, -7}, {-100, -7}, {0x7FFFFFFF, 3}, {-5, 10}};
    unsigned i;
    for (i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        s32 n = cases[i][0], d = cases[i][1];
        s32 q = t_divs(n, d);
        /* check q*d + r == n with |r| < |d| and r taking n's sign, without a divide */
        s32 r = n - q * d;
        s32 ad = d < 0 ? -d : d;
        s32 ar = r < 0 ? -r : r;
        check("div1 remainder range", ar < ad, 1);
        check("div1 remainder sign", r == 0 || (r < 0) == (n < 0), 1);
    }
}

static void multiply(void)
{
    u32 out[2];
    /* p.85, p.87, p.120-122 */
    t_dmuls(0xFFFFFFFE, 0x00005555, out);
    check("dmuls mach", out[0], 0xFFFFFFFF);
    check("dmuls macl", out[1], 0xFFFF5556);
    t_dmulu(0xFFFFFFFE, 0x00005555, out);
    check("dmulu mach", out[0], 0x00005554);
    check("dmulu macl", out[1], 0xFFFF5556);
    check("mul.l", t_mull(0xFFFFFFFE, 0x00005555), 0xFFFF5556);
    check("muls.w", t_mulsw(0xFFFFFFFE, 0x00005555), 0xFFFF5556);
    check("mulu.w", t_muluw(2, 0xFFFFAAAA), 0x00015554);
}

static void mac(void)
{
    static s16 a[2] = {0x7FFF, 0x7FFF}, b[2] = {0x7FFF, 0x7FFF};
    static s32 la[1] = {(s32)0xFFFFFFFE}, lb[1] = {0x5555};
    u32 m[2];
    /* MAC.W with S=1 saturates MACL at 7FFFFFFF (p.102) */
    m[0] = 0;
    m[1] = 0x7FFF0000;
    t_macw(a, b, 1, m);
    check("mac.w sat", m[1], 0x7FFFFFFF);
    /* MAC.W with S=0 accumulates 64 bits */
    m[0] = 0;
    m[1] = 0xFFFFFFFF;
    t_macw(a, b, 0, m);
    check("mac.w 64 hi", m[0], 1);
    check("mac.w 64 lo", m[1], 0x3FFF0000);
    /* MAC.L S=0: FFFFFFFE * 5555 + 1 */
    m[0] = 0;
    m[1] = 1;
    t_macl(la, lb, 0, m);
    check("mac.l hi", m[0], 0xFFFFFFFF);
    check("mac.l lo", m[1], 0xFFFF5557);
}

static void memory_ops(void)
{
    static volatile u8 cell;
    cell = 0;
    check("tas zero", t_tas(&cell), 1);
    check("tas set", cell, 0x80);
    check("tas nonzero", t_tas(&cell), 0);
    /* p.111: the delay-slot PC-relative rule */
    check("slot pc-relative", t_slot_pcrel(), 0x600DF00D);
}

static void divu(void)
{
    DVCR = 0;
    DVSR = 7;
    DVDNT = 100;
    check("divu q", DVDNTL, 14);
    check("divu r", DVDNTH, 2);
    DVSR = (u32)-7;
    DVDNT = 100;
    check("divu neg q", DVDNTL, (u32)-14);
    DVSR = 3;
    DVDNTH = 1;
    DVDNTL = 0;
    check("divu64 q", DVDNTL, 0x55555555);
    check("divu64 r", DVDNTH, 1);
    DVSR = 0;
    DVDNT = 5;
    check("divu ovf", DVDNTL, 0x7FFFFFFF);
    check("divu ovf flag", DVCR & 1, 1);
    DVCR = 0;
}

static void frt(void)
{
    u32 a, b, i;
    FRT_TCR = 0; /* phi/8 */
    FRT_FRCH = 0;
    FRT_FRCL = 0;
    a = FRT_FRCH << 8;
    a |= FRT_FRCL;
    for (i = 0; i < 200; i++)
        __asm__ volatile("nop");
    b = FRT_FRCH << 8;
    b |= FRT_FRCL;
    check("frt counts", b > a, 1);
}

static void cache(void)
{
    volatile u32 *c = (volatile u32 *)0x06080000;
    volatile u32 *t = (volatile u32 *)THROUGH(0x06080000);
    CCR = 0x10; /* purge */
    CCR = 0x01; /* enable */
    *t = 1;
    check("cache fill", *c, 1);
    *t = 2; /* a cache-through write leaves the cached copy stale */
    check("cache stale", *c, 1);
    REG32(PURGE(0x06080000)) = 0;
    check("cache purged", *c, 2);
    *c = 3; /* write-through */
    check("write-through", *t, 3);
    /* two-way mode: ways 0 and 1 are 2 KB of RAM at C0000000h */
    CCR = 0;
    CCR = 0x10 | 0x08 | 0x01;
    REG32(0xC0000000u) = 0x12345678;
    REG32(0xC00007FCu) = 0x9ABCDEF0;
    check("cache ram", REG32(0xC0000000u), 0x12345678);
    check("cache ram end", REG32(0xC00007FCu), 0x9ABCDEF0);
    CCR = 0;
    CCR = 0x10;
}

static void exceptions(void)
{
    static u32 table[128] __attribute__((aligned(4)));
    u32 old = get_vbr(), i;
    for (i = 0; i < 128; i++)
        table[i] = (u32)h_illegal;
    table[4] = (u32)h_illegal;
    table[9] = (u32)h_addrerr;
    table[33] = (u32)h_trapa;
    set_vbr((u32)table);
    exc_vec = 0;
    t_trapa();
    check("trapa vector", exc_vec, 33);
    check("trapa pc", exc_pc, (u32)t_trapa_next);
    exc_vec = 0;
    t_illegal();
    check("illegal vector", exc_vec, 4);
    check("illegal pc", exc_pc, (u32)t_illegal_at + 2);
    exc_vec = 0;
    t_load_long(0x06080001);
    check("address error vector", exc_vec, 9);
    check("address error pc", exc_pc, (u32)t_load_long_next);
    set_vbr(old);
}

int main(void)
{
    tty_init();
    tty_print("cputest\n");
    arithmetic();
    division();
    multiply();
    mac();
    memory_ops();
    divu();
    frt();
    cache();
    exceptions();
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
