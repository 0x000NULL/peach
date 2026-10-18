/* Peach's test-program runtime (MIT). */
#include "mrt.h"

void *memset(void *d, int c, unsigned long n)
{
    u8 *p = d;
    while (n--)
        *p++ = (u8)c;
    return d;
}

void *memcpy(void *d, const void *s, unsigned long n)
{
    u8 *p = d;
    const u8 *q = s;
    while (n--)
        *p++ = *q++;
    return d;
}

void tty_init(void)
{
    TTY->status = TTY_RUNNING;
    TTY->heartbeat = 0;
    TTY->len = 0;
    TTY->magic = 0x50545459u; /* "PTTY", written last */
}

void tty_print(const char *s)
{
    u32 n = TTY->len;
    while (*s && n < TTY_TEXT)
        TTY->text[n++] = *s++;
    TTY->len = n;
}

void tty_hex(u32 v)
{
    char buf[9];
    int i;
    for (i = 7; i >= 0; i--) {
        u32 d = v & 15;
        buf[i] = (char)(d < 10 ? '0' + d : 'A' + d - 10);
        v >>= 4;
    }
    buf[8] = 0;
    tty_print(buf);
}

void tty_done(int pass)
{
    TTY->status = pass ? TTY_PASS : TTY_FAIL;
}

void tty_beat(void)
{
    TTY->heartbeat = TTY->heartbeat + 1;
}
