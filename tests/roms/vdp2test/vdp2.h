/* VDP2 registers and memories for vdp2test (VDP2 User's Manual ST-058, register map pp.297-310;
   cache-through addresses). MIT. */
#ifndef PEACH_VDP2_H
#define PEACH_VDP2_H

#include "saturn.h"

#define V2REG(o) REG16(0x25F80000u + (o))
#define TVMD V2REG(0x00)
#define RAMCTL V2REG(0x0E)
#define BGON V2REG(0x20)
#define CHCTLA V2REG(0x28)
#define CHCTLB V2REG(0x2A)
#define PNCN(n) V2REG(0x30 + 2 * (n))
#define PLSZ V2REG(0x3A)
#define MPOFN V2REG(0x3C)
#define MPABN(n) V2REG(0x40 + 4 * (n))
#define MPCDN(n) V2REG(0x42 + 4 * (n))
#define SCXIN0 V2REG(0x70)
#define SCYIN0 V2REG(0x74)
#define ZMXIN0 V2REG(0x78)
#define ZMYIN0 V2REG(0x7C)
#define ZMXIN1 V2REG(0x88)
#define ZMYIN1 V2REG(0x8C)
#define SCXN3 V2REG(0x94)
#define SCYN3 V2REG(0x96)
#define BKTAU V2REG(0xAC)
#define BKTAL V2REG(0xAE)
#define CRAOFA V2REG(0xE4)
#define PRINA V2REG(0xF8)
#define PRINB V2REG(0xFA)

#define VRAM8(a) REG8(VDP2_VRAM + (a))
#define VRAM16(a) REG16(VDP2_VRAM + (a))
#define VRAM32(a) REG32(VDP2_VRAM + (a))
#define CRAM16(i) REG16(0x25F00000u + 2 * (i))

/* RGB555 as color RAM mode 1 and the back screen hold it (pp.43-44, p.176) */
#define RGB(r, g, b) ((u16)(((b) << 10) | ((g) << 5) | (r)))

#endif
