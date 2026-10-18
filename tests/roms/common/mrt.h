/* Peach's test-program runtime (MIT): the TTY mailbox the harness reads, and the few helpers
   gcc may call (no libgcc, no newlib). */
#ifndef PEACH_MRT_H
#define PEACH_MRT_H

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef signed int s32;
typedef signed short s16;

/* The mailbox at 060FF000h (high work RAM, above the stack): magic "PTTY", status, heartbeat,
   text length, then the text. peach-test reads it (--tty). */
#define TTY_ADDR 0x060FF000u
#define TTY_TEXT 1008u

enum { TTY_RUNNING = 0, TTY_PASS = 1, TTY_FAIL = 2 };

struct tty {
    u32 magic;
    u32 status;
    u32 heartbeat;
    u32 len;
    char text[TTY_TEXT];
};

#define TTY ((volatile struct tty *)TTY_ADDR)

void tty_init(void);
void tty_print(const char *s);
void tty_hex(u32 v);
void tty_done(int pass);
void tty_beat(void);

void *memset(void *d, int c, unsigned long n);
void *memcpy(void *d, const void *s, unsigned long n);

#endif
