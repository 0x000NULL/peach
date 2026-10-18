/* The rotation scroll and line scroll registers rotatetest uses beyond vdp2test's (VDP2 User's
   Manual ST-058, register map pp.297-310). MIT. */
#ifndef PEACH_ROT_H
#define PEACH_ROT_H

#include "../vdp2test/vdp2.h"

/* RBG0 (§4, Chapter 6) */
#define PNCR V2REG(0x38)
#define MPOFR V2REG(0x3E)
#define MPRA(i) V2REG(0x50 + 2 * (i)) /* MPABRA-MPOPRA: planes 2i (low byte) and 2i+1 */
#define RPMD V2REG(0xB0)
#define KTCTL V2REG(0xB4)
#define KTAOF V2REG(0xB6)
#define RPTAU V2REG(0xBC)
#define RPTAL V2REG(0xBE)
#define PRIR V2REG(0xFC)

/* line scroll (§5.3 pp.131-141) */
#define SCRCTL V2REG(0x9A)
#define LSTA0U V2REG(0xA0)
#define LSTA0L V2REG(0xA2)

#endif
