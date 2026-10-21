/* sndtest: the SCSP and the 68000. The SH-2 clears sound RAM, copies in the 68000 program
   (snd/, built with the m68k cross compiler), writes the waves it plays, turns the sound CPU on
   with SMPC SNDON (ST-169 p.25) and counts the 68000's sound requests (SCU vector 46h, ST-097
   Table 2.1) while it plays nine sections. peach-test/tests/sound.rs checks the mailbox and the
   audio. MIT. */
#include "saturn.h"
#include "snd.h"

void irq_0(void), irq_1(void), irq_2(void), irq_3(void), irq_4(void), irq_5(void), irq_6(void);
void irq_7(void), irq_8(void), irq_9(void), irq_10(void), irq_11(void), irq_12(void), irq_13(void);
u32 get_sr(void);
void set_sr(u32);
u32 get_vbr(void);

extern const u8 snd_image[], snd_image_end[];

#define SOUND_RAM 0x25A00000u
#define SCSP_REG(o) REG16(0x25B00000u + (o))
#define MBOX(i) REG16(SOUND_RAM + MBOX_ADDR + 2 * (i))

volatile u32 requests, last_section, order_ok = 1;
static u32 ok = 1;

void irq_c(u32 n)
{
    if (n == 6) { /* sound request: the 68000 started a section */
        SCSP_REG(0x42E) = 0x20; /* MCIRE bit 5 */
        requests++;
        if (MBOX(MBOX_SECTION) != last_section + 1)
            order_ok = 0;
        last_section = MBOX(MBOX_SECTION);
    }
}

static void check(const char *what, u32 got, u32 want)
{
    tty_print(what);
    tty_print(got == want ? " ok\n" : " FAILED ");
    if (got != want) {
        tty_hex(got);
        tty_print("\n");
        ok = 0;
    }
}

/* x >> 8, arithmetic: the SH-2 has no multi-bit arithmetic shift and gcc would call libgcc */
static inline s32 asr8(s32 x)
{
    u32 u = (u32)x >> 8;
    return (s32)(x < 0 ? u | 0xFF000000u : u);
}

static s32 tri8(s32 i)
{
    return i < 128 ? -128 + 2 * i : 127 - 2 * (i - 128);
}

static void waves(void)
{
    volatile s16 *sine = (volatile s16 *)(SOUND_RAM + SINE_ADDR);
    volatile u16 *tri = (volatile u16 *)(SOUND_RAM + TRI8_ADDR);
    volatile s16 *saw = (volatile s16 *)(SOUND_RAM + SAW_ADDR);
    s32 c = 0x6000 << 8, s = 0, i;
    /* the "magic circle" rotation: k = 2 sin(pi/1024) in 1/65536 */
    for (i = 0; i < 1024; i++) {
        sine[i] = (s16)asr8(s);
        c -= asr8(asr8(s) * 402);
        s += asr8(asr8(c) * 402);
    }
    /* 8-bit samples two to a word, the even address the high byte: the main CPU writes sound
       memory in 16-bit units only (ST-077 p.19) */
    for (i = 0; i < 256; i += 2)
        tri[i / 2] = (u16)((u8)tri8(i) << 8 | (u8)tri8(i + 1));
    for (i = 0; i < 64; i++)
        saw[i] = (s16)(-0x4000 + i * 0x200);
}

int main(void)
{
    u32 *vbr = (u32 *)get_vbr(), i, spin = 0;
    const u8 *p;
    volatile u32 *ram = (volatile u32 *)SOUND_RAM;
    tty_init();
    tty_print("sndtest\n");
    /* MEM4MB before anything is downloaded, DAC18B 0 (ST-077 p.5) */
    SCSP_REG(0x400) = 0x0200;
    for (i = 0; i < 0x80000 / 4; i++)
        ram[i] = 0;
    /* the 68000 image in 16-bit units (p.19); a last odd byte goes in with a 0 after it */
    for (p = snd_image, i = 0; p < snd_image_end; p += 2, i += 2)
        REG16(SOUND_RAM + i) = (u16)(p[0] << 8 | (p + 1 < snd_image_end ? p[1] : 0));
    waves();

    vbr[0x46] = (u32)irq_6;
    SCSP_REG(0x42E) = 0x7FF; /* MCIRE */
    SCSP_REG(0x42A) = 0x20;  /* MCIEB: the CPU interrupt only */
    SCU_IMS = 0xBFFF & ~(1u << 6);
    set_sr(get_sr() & ~0xF0u);
    smpc_command(0x06); /* SNDON */

    while (MBOX(MBOX_DONE) != 1 && ++spin < 80000000)
        ;
    check("magic", MBOX(MBOX_MAGIC), 0x534E);
    check("done", MBOX(MBOX_DONE), 1);
    check("68000 checks", MBOX(MBOX_FAIL), 0);
    check("sound requests", requests, SECTIONS);
    check("in order", order_ok, 1);
    check("timer A ticks", MBOX(MBOX_TICKS) > 90, 1);
    tty_print(ok ? "PASS\n" : "FAILED\n");
    tty_done(ok);
    for (;;)
        tty_beat();
    return 0;
}
