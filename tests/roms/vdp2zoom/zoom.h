/* The VDP2 registers vdp2zoom uses beyond vdp2test's (VDP2 User's Manual ST-058, register map
   pp.297-310). MIT. */
#ifndef PEACH_VDP2ZOOM_H
#define PEACH_VDP2ZOOM_H

#include "../vdp2test/vdp2.h"

/* mosaic control (§4.11 p.118): sizes in bits 15-8, enables in bits 4-0 */
#define MZCTL V2REG(0x22)
/* reduction enable (p.129): N0ZMHF bit 0, N0ZMQT bit 1, N1ZMHF bit 8, N1ZMQT bit 9 */
#define ZMCTL V2REG(0x98)
/* NBG1's scroll (p.124) */
#define SCXIN1 V2REG(0x80)
#define SCYIN1 V2REG(0x84)

#endif
