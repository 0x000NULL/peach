//! The backup library (BUP) as titles reach it, AS OBSERVED (HLE-BIOS.md "Backup RAM").
//!
//! No permitted document gives this interface (ST-079B refers to the Backup Library User's
//! Manual, a Program Library guide: off-limits). The ruling (2026-10-18), the CD
//! block's: runtime traces only (each entry's arguments and how the caller uses the result), no
//! reading of library code, no general knowledge of the SDK's backup API. Every fact here is
//! recorded "observed from <title>, runtime trace, not from disassembly"; what is not observed
//! yet is logged, never guessed.
//!
//! Until an entry is understood it is a trap that logs its arguments and returns 0.

/// The service slot a title calls to start the library. Observed at run time,
/// not from disassembly: a title's main program (06060000h) calls through 06000358h
/// with R4 = 060D8000h, R5 = 060D0000h (two work-RAM areas), R6 = 06001FA4h (a table of longs
/// on its stack that it walks after the call).
pub const INIT: u32 = 0x0600_0358;

/// The service-page slot holding the library's function table, a data pointer, not a service.
/// Observed at run time, not from disassembly: after INIT it reads
/// the long here and loads `@(1Ch, table)` (with a trampoline address here that read is
/// misaligned: an address error); pointed at zeros (the `PEACH_BIOS_SLOT_06000354` experiment)
/// it calls the long at offset 1Ch.
pub const TABLE_SLOT: u32 = 0x0600_0354;

/// Entries reached so far, each observed at run time, not from
/// disassembly (HLE-BIOS.md's table has the arguments). +1Ch: R4 = 0, R5 = an address in the
/// title (0601D5F0h), R6 = 1, R7 = on its stack. +14h: R4 = 0, R5 = the same address, R6 = a
/// buffer (0601D7BCh), R7 = on its stack; with 0 returned and the buffer untouched, the title
/// showed its save-file error. Neither is answered yet.
pub const SEEN: [u32; 2] = [0x1C, 0x14];

/// Where Peach's table lives in its ROM, and the `F007` trap each entry points at
/// (`TRAPS + 2 * n` for the long at offset `4 * n`).
pub const TABLE_ROM: u32 = 0x0000_3800;
pub const TRAPS: u32 = 0x0000_3900;
/// Longs in the table: as many as a title has been seen to reach, with room (a model).
pub const ENTRIES: u32 = 32;
// the table stays below its traps, and both below the next ROM area
const _: () = assert!(TABLE_ROM + 4 * ENTRIES <= TRAPS && TRAPS + 2 * ENTRIES <= 0x4000);

/// The table offset of an entry's trap.
pub fn entry_offset(trap_pc: u32) -> u32 {
    (trap_pc - TRAPS) * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traps_name_their_offset() {
        assert_eq!(entry_offset(TRAPS), 0);
        assert_eq!(entry_offset(TRAPS + 2 * 7), 0x1C);
    }

    #[test]
    fn the_slot_reaches_a_trap_per_entry() {
        let rom = crate::bios::image();
        let long = |a: u32| u32::from_be_bytes(rom[a as usize..a as usize + 4].try_into().unwrap());
        let mut bus = crate::bus::Bus::default();
        crate::bios::fill_services(&mut bus);
        let a = TABLE_SLOT as usize & 0xF_FFFF;
        assert_eq!(u32::from_be_bytes(bus.wram_h[a..a + 4].try_into().unwrap()), TABLE_ROM);
        let entry = long(TABLE_ROM + 0x1C);
        assert_eq!(entry_offset(entry), 0x1C);
        assert_eq!(u16::from_be_bytes([rom[entry as usize], rom[entry as usize + 1]]), 0xF000 | crate::bios::trap::BUP as u16);
    }
}
