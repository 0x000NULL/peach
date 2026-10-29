/* disptest (M8, exceptions group N): what a SYS_SETSINT function may assume, as Peach's HLE BIOS
   provides it (docs/HLE-BIOS.md, "the dispatcher's observed contract"; an observed contract from
   titles, not the BIOS's own layout, which no allowed document describes):
   1. a function set with SYS_SETSINT (06000300h) is a plain C function returning by RTS; R0-R7,
      PR, MACH and MACL of the interrupted code survive it;
   2. 06000304h's answer for an interrupt that has no function is itself callable as a function:
      setting it back with SYS_SETSINT (a save-and-restore of "the previous handler", observed at
      run time) leaves the machine running.
   The service slots are the ones bios.rs records as observed. MIT. */
#include "saturn.h"

u32 regs_survive(volatile u32 *count, u32 target);
u32 get_sr(void);
void set_sr(u32);

#define SYS_SETSINT 0x06000300u
#define SINT_REFERENCE 0x06000304u

volatile u32 vbi_in;
static int failures;

static u32 service(u32 slot, u32 a, u32 b)
{
    return ((u32(*)(u32, u32))REG32(slot))(a, b);
}

static void on_vbi_in(void)
{
    vbi_in++;
}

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

/* 1 once vbi_in has grown by `count`; 0 after a long time. */
static u32 wait_vbi(u32 count)
{
    u32 since = vbi_in, spin = 0;
    while (vbi_in - since < count && ++spin < 20000000)
        ;
    return vbi_in - since >= count;
}

int main(void)
{
    tty_init();
    tty_print("disptest\n");
    SCU_IMS = 0xBFFF;
    set_sr(get_sr() & ~0xF0u);

    service(SYS_SETSINT, 0x40, (u32)on_vbi_in);
    SCU_IMS = 0xBFFF & ~1u; /* V-blank-in */
    check("function runs", wait_vbi(3), 1);
    check("registers and PR kept", regs_survive(&vbi_in, vbi_in + 3), 1);

    /* V-blank-out (41h) has no function: set its reference back as one, then unmask it */
    service(SYS_SETSINT, 0x41, service(SINT_REFERENCE, 0x41, 0));
    SCU_IMS = 0xBFFF & ~3u;
    check("reference set back runs", wait_vbi(3), 1);
    check("registers kept beside it", regs_survive(&vbi_in, vbi_in + 3), 1);

    SCU_IMS = 0xBFFF;
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
