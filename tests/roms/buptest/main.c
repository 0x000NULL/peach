/* buptest (the save-memory item): the backup library's interface as Peach answers it, as titles
   reach it (HLE-BIOS.md "Backup RAM"; method 2 only, no document gives it). The start call
   through the service slot 06000358h (R4, R5 two work areas, R6 a table of a 4-byte entry per
   device) leaves device 0's halfword at R6 + 0 non-zero: "device 0 present", the internal backup
   RAM (a CHOICE of 1, 2026-10-29; titles test it only against zero, observed
   at run time), and devices 1 and 2 zero (no cartridge
   or other device). Then the table at 06000354h: +0Ch for device 0 leaves the free bytes at
   R6 + 0Ch (7FF0h, an empty store) and a choice of
   free TB#9 blocks at R6 + 14h (1FFh), and the same at R6 + 10h (a CHOICE,
   2026-10-29: a title reads it and needs at least 2). MIT. */
#include "saturn.h"

typedef u32 (*bup_fn)(u32, u32, u32);

static int failures;
static u8 work_a[256] __attribute__((aligned(4)));
static u8 work_b[256] __attribute__((aligned(4)));
static u16 devices[6] __attribute__((aligned(4)));
static u32 record[8] __attribute__((aligned(4)));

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
    bup_fn start = *(bup_fn *)0x06000358u, space;
    u32 *table;
    tty_init();
    tty_print("buptest\n");

    start((u32)work_a, (u32)work_b, (u32)devices);
    check("device 0 present", devices[0], 1);
    check("device 1", devices[2], 0);
    check("device 2", devices[4], 0);

    table = *(u32 **)0x06000354u;
    space = (bup_fn)table[0x0C / 4];
    check("space result", space(0, 0x100, (u32)record), 0);
    check("free bytes", record[0x0C / 4], 0x7FF0);
    check("free blocks", record[0x14 / 4], 0x1FF);
    check("free blocks at +10h", record[0x10 / 4], 0x1FF);

    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
