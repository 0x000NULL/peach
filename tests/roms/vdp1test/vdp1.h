/* VDP1 system registers and command tables, from the VDP1 User's Manual (ST-013) chapters 4-7.
   Registers take word access only (p23). MIT. */
#ifndef PEACH_VDP1_H
#define PEACH_VDP1_H

#include "saturn.h"

#define VDP1_REG(o) REG16(0x25D00000u + (o))
#define VDP1_TVMR VDP1_REG(0x00)
#define VDP1_FBCR VDP1_REG(0x02)
#define VDP1_PTMR VDP1_REG(0x04)
#define VDP1_EWDR VDP1_REG(0x06)
#define VDP1_EWLR VDP1_REG(0x08)
#define VDP1_EWRR VDP1_REG(0x0A)
#define VDP1_ENDR VDP1_REG(0x0C)
#define VDP1_EDSR VDP1_REG(0x10)
#define VDP1_LOPR VDP1_REG(0x12)
#define VDP1_COPR VDP1_REG(0x14)
#define VDP1_MODR VDP1_REG(0x16)

/* A command table (Figure 5.5, p66): 1Eh bytes on 20h boundaries. */
struct vdp1_cmd {
    u16 ctrl, link, pmod, colr, srca, size;
    s16 xa, ya, xb, yb, xc, yc, xd, yd;
    u16 grda, dummy;
};

#define VDP1_VRAM_AT(a) ((u32)VDP1_VRAM + (a))
#define VDP1_CMD(n) ((volatile struct vdp1_cmd *)VDP1_VRAM_AT(0x20 * (n)))

/* CMDCTRL (Table 6.1, p71) */
#define CMD_NORMAL 0x0
#define CMD_SCALED 0x1
#define CMD_DISTORTED 0x2
#define CMD_POLYGON 0x4
#define CMD_POLYLINE 0x5
#define CMD_LINE 0x6
#define CMD_USER_CLIP 0x8
#define CMD_SYSTEM_CLIP 0x9
#define CMD_LOCAL 0xA
#define CMD_END 0x8000

/* CMDPMOD (p79) */
#define PMOD_MON 0x8000
#define PMOD_HSS 0x1000
#define PMOD_PCLP 0x0800
#define PMOD_CLIP 0x0400
#define PMOD_CMOD 0x0200
#define PMOD_MESH 0x0100
#define PMOD_ECD 0x0080
#define PMOD_SPD 0x0040
#define PMOD_COLOR(m) ((m) << 3)
#define PMOD_NONTEXTURED (PMOD_ECD | PMOD_SPD)

#endif
