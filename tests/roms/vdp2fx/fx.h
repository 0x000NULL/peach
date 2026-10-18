/* The VDP2 window and color calculation registers vdp2fx uses beyond vdp2test's (VDP2 User's
   Manual ST-058, register map pp.297-310). MIT. */
#ifndef PEACH_VDP2FX_H
#define PEACH_VDP2FX_H

#include "../vdp2test/vdp2.h"

/* window positions (§8.2 pp.182-185): start x, start y, end x, end y; x in normal-mode units
   (dots * 2, Table 8.1) */
#define WPSX(w) V2REG(0xC0 + 8 * (w))
#define WPSY(w) V2REG(0xC2 + 8 * (w))
#define WPEX(w) V2REG(0xC4 + 8 * (w))
#define WPEY(w) V2REG(0xC6 + 8 * (w))
/* window controls (pp.192-196) */
#define WCTLA V2REG(0xD0)
#define WCTLD V2REG(0xD6)
/* color calculation (§12 pp.234-243) */
#define CCCTL V2REG(0xEC)
#define CCRNA V2REG(0x108)

#endif
