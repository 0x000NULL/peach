/* smpctest: INTBACK as the SMPC User's Manual describes it (ST-169 pp.47-53, 59-62, 72-76, 92):
   status then peripherals, each block announced by the SMPC interrupt status (SCU IST bit 7,
   polled with the interrupt masked); continue by toggling IREG0's CONT bit, break with BR.
   The pad block is printed for peach-test/tests/smpc.rs, which holds buttons on port 1. MIT. */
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

#define IST_SMPC (1u << 7)

static int wait_smpc_irq(u32 limit)
{
    u32 spin = 0;
    while (!(SCU_IST & IST_SMPC) && ++spin < limit)
        ;
    if (!(SCU_IST & IST_SMPC))
        return 0;
    SCU_IST = ~IST_SMPC;
    return 1;
}

static void intback_status_and_pads(void)
{
    while (SMPC_SF & 1)
        ;
    SMPC_SF = 1;
    SMPC_IREG(0) = 0x01; /* status, CONT = 0 */
    SMPC_IREG(1) = 0x08; /* PEN, both ports 15-byte mode */
    SMPC_IREG(2) = 0xF0;
    SMPC_COMREG = SMPC_INTBACK;
}

int main(void)
{
    u32 i;
    tty_init();
    tty_print("smpctest\n");
    SCU_IMS = 0xBFFF;
    SCU_IST = ~IST_SMPC;

    /* status, then the pad block on continue */
    intback_status_and_pads();
    check("status interrupt", wait_smpc_irq(2000000), 1);
    check("status sr", SMPC_SR & 0xE0, 0x60); /* 0 1 PDE: data follows */
    check("busy", SMPC_SF & 1, 1);
    check("area", SMPC_OREG(9), 4);
    SMPC_IREG(0) = 0x81; /* CONT toggled */
    check("pad interrupt", wait_smpc_irq(2000000), 1);
    check("done", SMPC_SF & 1, 0);
    tty_print("pad");
    /* enough for an analog device on port 1 (Table 3.11: 7 bytes) and port 2's status */
    for (i = 0; i < 8; i++) {
        tty_print(" ");
        tty_hex(SMPC_OREG(i));
    }
    tty_print(" sr ");
    tty_hex(SMPC_SR);
    tty_print("\n");

    /* again, and break instead */
    intback_status_and_pads();
    check("second status interrupt", wait_smpc_irq(2000000), 1);
    SMPC_IREG(0) = 0x40; /* BR */
    check("break ends it", SMPC_SF & 1, 0);
    /* a block would come 300 us (about 8000 clocks) after a continue: wait well past that */
    check("no pad block after break", wait_smpc_irq(20000), 0);

    tty_print(failures ? "FAILED\n" : "PASS\n");
    tty_done(failures == 0);
    for (;;)
        tty_beat();
    return 0;
}
