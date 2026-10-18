//! Peach's own BIOS: no Sega boot ROM is ever used. The ROM window holds Peach's vectors and
//! trampolines (`F0nn` traps into Rust), and the boot is done in Rust from the documented end
//! state (`docs/HLE-BIOS.md`). Sources: the Boot ROM User's Manual ST-079B (flow and checks), the
//! Disc Format Standards ST-040 (IP.BIN), the Dual CPU Guide ST-202 (the slave's start); notes
//! `saturn-system.md` §5-6. What no permitted document gives (the service table's addresses) is
//! learned by observing titles and recorded in CLEAN-ROOM.

use crate::bus::{BIOS_SIZE, Bus};

/// Trap numbers (the `nn` of `F0nn`).
pub mod trap {
    /// The power-on vector's target: the master's or the slave's boot.
    pub const BOOT: u8 = 0x01;
    /// The default target of every exception vector: logged, the CPU parks.
    pub const UNHANDLED: u8 = 0x02;
}

/// ROM addresses of Peach's code.
pub const BOOT_ENTRY: u32 = 0x0000_0400;
pub const UNHANDLED_ENTRY: u32 = 0x0000_0500;

/// The master's vector table after boot (inferred: the slave's is at 06000400h, ST-202 p8, and
/// the master's sits below it; CLEAN-ROOM "Choices on ambiguities").
pub const MASTER_VBR: u32 = 0x0600_0000;
/// The slave's VBR and stack after boot (ST-202 p8).
pub const SLAVE_VBR: u32 = 0x0600_0400;
pub const SLAVE_SP: u32 = 0x0600_1000;
/// The default stacks when the IP header's STACK-M / STACK-S are 0 (ST-040 p33): the tops of
/// 06001000h-06001FFFh and 06000D00h-06000FFFh.
pub const MASTER_SP_DEFAULT: u32 = 0x0600_2000;
pub const SLAVE_SP_DEFAULT: u32 = 0x0600_1000;
/// Where the IP is loaded (ST-040 p33, as read in the notes) and where execution enters it: the
/// code after the 256-byte system ID (the security code on a licensed disc, our own IP code on
/// ours).
pub const IP_ADDR: u32 = 0x0600_2000;
pub const IP_ENTRY: u32 = IP_ADDR + 0x100;
/// The FRT input-capture vector both CPUs' boots enable (ST-202 p8-10).
pub const FRT_IC_VECTOR: u32 = 0x64;

/// Builds the ROM image: the reset vectors, the trampolines, all exception vectors at reset
/// (VBR = 0) pointing at the unhandled trap.
pub fn image() -> Box<[u8]> {
    let mut rom = vec![0u8; BIOS_SIZE].into_boxed_slice();
    let put32 = |rom: &mut [u8], a: u32, v: u32| rom[a as usize..a as usize + 4].copy_from_slice(&v.to_be_bytes());
    for v in 0..128u32 {
        put32(&mut rom, v * 4, UNHANDLED_ENTRY);
    }
    put32(&mut rom, 0, BOOT_ENTRY);
    put32(&mut rom, 4, MASTER_SP_DEFAULT);
    put32(&mut rom, 8, BOOT_ENTRY);
    put32(&mut rom, 12, MASTER_SP_DEFAULT);
    let put16 = |rom: &mut [u8], a: u32, v: u16| rom[a as usize..a as usize + 2].copy_from_slice(&v.to_be_bytes());
    put16(&mut rom, BOOT_ENTRY, 0xF000 | trap::BOOT as u16);
    put16(&mut rom, UNHANDLED_ENTRY, 0xF000 | trap::UNHANDLED as u16);
    // the "Sega Saturn" string a ROM identifies itself with is not reproduced; ours says PEACH
    rom[0x800..0x810].copy_from_slice(b"PEACH HLE BIOS  ");
    rom
}

/// Fills a CPU's vector table in work RAM with the unhandled trap (so an exception nobody set
/// up is logged instead of jumping to 0).
pub fn fill_vectors(bus: &mut Bus, vbr: u32) {
    for v in 0..128u32 {
        let a = (vbr + v * 4) as usize & 0xF_FFFF;
        bus.wram_h[a..a + 4].copy_from_slice(&UNHANDLED_ENTRY.to_be_bytes());
    }
}
