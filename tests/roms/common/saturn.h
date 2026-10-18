/* Peach's test programs: the Saturn and SH7604 registers they touch, from the manuals recorded
   in CLEAN-ROOM (SMPC User's Manual, Dual CPU Guide, SH7604 Hardware Manual). MIT. */
#ifndef PEACH_SATURN_H
#define PEACH_SATURN_H

#include "mrt.h"

#define REG8(a) (*(volatile u8 *)(a))
#define REG16(a) (*(volatile u16 *)(a))
#define REG32(a) (*(volatile u32 *)(a))

/* cache-through and purge views of an address (Dual CPU Guide p10) */
#define THROUGH(a) ((u32)(a) | 0x20000000u)
#define PURGE(a) ((u32)(a) | 0x40000000u)

/* SMPC (odd bytes of 20100000h) */
#define SMPC_IREG(n) REG8(0x20100001u + 2 * (n))
#define SMPC_COMREG REG8(0x2010001Fu)
#define SMPC_OREG(n) REG8(0x20100021u + 2 * (n))
#define SMPC_SR REG8(0x20100061u)
#define SMPC_SF REG8(0x20100063u)
#define SMPC_SSHON 0x02
#define SMPC_SSHOFF 0x03
#define SMPC_INTBACK 0x10

/* MINIT / SINIT: a 16-bit write signals the other CPU's FRT input capture */
#define MINIT REG16(0x21000000u)
#define SINIT REG16(0x21800000u)

/* SCU registers (SCU User's Manual Table 3.1; cache-through only, ST-210 No.05) */
#define SCU(o) REG32(0x25FE0000u + (o))
#define SCU_DR(l) SCU(0x20 * (l) + 0x00)
#define SCU_DW(l) SCU(0x20 * (l) + 0x04)
#define SCU_DC(l) SCU(0x20 * (l) + 0x08)
#define SCU_DAD(l) SCU(0x20 * (l) + 0x0C)
#define SCU_DEN(l) SCU(0x20 * (l) + 0x10)
#define SCU_DMD(l) SCU(0x20 * (l) + 0x14)
#define SCU_DSTA SCU(0x7C)
#define SCU_PPAF SCU(0x80)
#define SCU_PPD SCU(0x84)
#define SCU_PDA SCU(0x88)
#define SCU_PDD SCU(0x8C)
#define SCU_T0C SCU(0x90)
#define SCU_T1S SCU(0x94)
#define SCU_T1MD SCU(0x98)
#define SCU_IMS SCU(0xA0)
#define SCU_IST SCU(0xA4)

/* VDP2 (VDP2 User's Manual §2.4-2.5) and the B-bus memories */
#define VDP2_TVMD REG16(0x25F80000u)
#define VDP2_EXTEN REG16(0x25F80002u)
#define VDP2_TVSTAT REG16(0x25F80004u)
#define VDP2_HCNT REG16(0x25F80008u)
#define VDP2_VCNT REG16(0x25F8000Au)
#define VDP2_VRAM 0x25E00000u
#define VDP1_VRAM 0x25C00000u

/* SH7604 on-chip registers */
#define FRT_TIER REG8(0xFFFFFE10u)
#define FRT_FTCSR REG8(0xFFFFFE11u)
#define FRT_FRCH REG8(0xFFFFFE12u)
#define FRT_FRCL REG8(0xFFFFFE13u)
#define FRT_TCR REG8(0xFFFFFE16u)
#define FRT_ICRH REG8(0xFFFFFE18u)
#define FRT_ICRL REG8(0xFFFFFE19u)
#define CCR REG8(0xFFFFFE92u)
#define DVSR REG32(0xFFFFFF00u)
#define DVDNT REG32(0xFFFFFF04u)
#define DVCR REG32(0xFFFFFF08u)
#define DVDNTH REG32(0xFFFFFF10u)
#define DVDNTL REG32(0xFFFFFF14u)

/* The slave's vector 64h, which SYS_SETSINT(164h, entry) sets (Dual CPU Guide p8): our programs
   write it directly, as that call would. */
#define SLAVE_ENTRY REG32(0x06000590u)

/* Issues an SMPC command and waits for it (the SF protocol, SMPC p16, p23). */
static inline void smpc_command(u8 c)
{
    while (SMPC_SF & 1)
        ;
    SMPC_SF = 1;
    SMPC_COMREG = c;
    while (SMPC_SF & 1)
        ;
}

#endif
