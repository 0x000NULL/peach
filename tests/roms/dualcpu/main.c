/* dualcpu (M1): the master starts the slave through the SMPC (Dual CPU Guide p8: the slave's
   entry at its vector 64h, then SSHON), the CPUs signal each other through SINIT/MINIT (the FRT
   input capture, polled with the interrupt off, p9-10) and share data cache-through (p10).
   Then the spin test (docs/M1-SYNC.md): the master spins on a cache-through word the slave sets
   after a delay; both CPUs record how many iterations they ran, and the Rust side checks the
   numbers are the same under both schedules. MIT. */
#include "saturn.h"

#define SHARED ((volatile u32 *)THROUGH(0x06090000))
/* SHARED[0] slave alive, [1] slave's sum, [2] go, [3] flag, [4] slave delay count,
   [5] master spin count, [6] slave done */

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

static void wait_capture(void)
{
    u32 n = 0;
    while (!(FRT_FTCSR & 0x80) && ++n < 2000000)
        ;
    FRT_FTCSR = 0; /* clear ICF (read 1, write 0) */
}

void slave_main(void)
{
    u32 i, sum = 0;
    FRT_TIER = 0x01; /* poll the capture flag, no interrupt (p9) */
    SHARED[0] = 0x51A7E;
    for (i = 1; i <= 100; i++)
        sum += i;
    SHARED[1] = sum;
    SINIT = 0; /* signal the master */
    /* the spin test: wait for go, delay, set the flag */
    while (SHARED[2] == 0)
        ;
    for (i = 0; i < 300; i++)
        __asm__ volatile("nop");
    SHARED[4] = i;
    SHARED[3] = 1;
    SHARED[6] = 1;
    for (;;)
        __asm__ volatile("sleep");
}

int main(void)
{
    u32 spins = 0, i;
    tty_init();
    tty_print("dualcpu\n");
    for (i = 0; i < 7; i++)
        SHARED[i] = 0;
    FRT_TIER = 0x01;
    FRT_FTCSR = 0;
    SLAVE_ENTRY = (u32)slave_main;
    smpc_command(SMPC_SSHON);
    wait_capture();
    check("slave alive", SHARED[0], 0x51A7E);
    check("slave sum", SHARED[1], 5050);
    /* the spin */
    SHARED[2] = 1;
    while (SHARED[3] == 0)
        spins++;
    SHARED[5] = spins;
    while (SHARED[6] == 0)
        ;
    check("slave delay", SHARED[4], 300);
    check("spun", spins > 0, 1);
    tty_print("spins ");
    tty_hex(spins);
    tty_print("\n");
    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
