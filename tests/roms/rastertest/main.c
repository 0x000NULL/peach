/* rastertest: a mid-field register change shows from the next line on, because VDP2 draws each
   line when the beam reaches it. The back screen (ST-058 §7.2) is blue from V-blank-out; the
   Timer 0 interrupt (T0C = 100: the H-blank-in ending line 98, ST-210 No.30) turns it orange.
   peach-test/tests/vdp2.rs checks lines 0, 98 and 99. MIT. */
#include "../vdp2test/vdp2.h"

void irq_0(void), irq_1(void), irq_2(void), irq_3(void), irq_4(void), irq_5(void), irq_6(void);
void irq_7(void), irq_8(void), irq_9(void), irq_10(void), irq_11(void), irq_12(void), irq_13(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);

#define BLUE RGB(0, 0, 24)
#define ORANGE RGB(31, 16, 0)

volatile u32 fields;

void irq_c(u32 n)
{
    if (n == 1) { /* V-blank-out */
        VRAM16(0x7FFFE) = BLUE;
        fields++;
    }
    if (n == 3) /* Timer 0 */
        VRAM16(0x7FFFE) = ORANGE;
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr(), spin = 0;
    tty_init();
    tty_print("rastertest\n");
    vbr[0x41] = (u32)irq_1;
    vbr[0x43] = (u32)irq_3;
    VRAM16(0x7FFFE) = BLUE;
    BKTAU = 0x0003;
    BKTAL = 0xFFFF;
    BGON = 0;
    TVMD = 0x8000;
    SCU_T0C = 100;
    SCU_T1MD = 1; /* timers on */
    SCU_IMS = 0xBFFF & ~(1u << 1 | 1u << 3);
    set_sr(get_sr() & ~0xF0u);
    while (fields < 3 && ++spin < 20000000)
        ;
    tty_print(fields >= 3 ? "PASS\n" : "FAILED\n");
    tty_done(fields >= 3);
    for (;;)
        tty_beat();
    return 0;
}
