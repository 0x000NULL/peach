//! The backup library (BUP) as titles reach it, AS OBSERVED (HLE-BIOS.md "Backup RAM").
//!
//! No permitted document gives this interface (ST-079B refers to the Backup Library User's
//! Manual, a Program Library guide: off-limits). The ruling (2026-10-18), the CD
//! block's: runtime traces only (each entry's arguments and how the caller uses the result), no
//! reading of library code, no general knowledge of the SDK's backup API. Narrowed (
//! 2026-10-28): trap arguments and results, data reads of the buffers (a reading PC as a label
//! only), value variation and the picture; never a PC or register stream. Every fact here is
//! recorded "observed from <title>, runtime trace, not from disassembly"; what is not observed
//! yet is logged, never guessed.
//!
//! Until an entry is understood it is a trap that logs its arguments and returns 0.

/// The service slot a title calls to start the library. Observed at run time,
/// not from disassembly: a title's main program (06060000h) calls through 06000358h
/// with R4 = 060D8000h, R5 = 060D0000h (two work-RAM areas), R6 = 06001FA4h (a table of longs
/// on its stack that it walks after the call).
pub const INIT: u32 = 0x0600_0358;

/// What the start call leaves in device 0's halfword at R6 + 0 (R6 + 4n is device n): non-zero,
/// "device 0 present", the internal backup RAM, which every Saturn has. Observed: titles
/// read the halfwords at R6 + 4n and act only on zero or
/// non-zero (a title uses a device whose halfword is non-zero; 1, FFFFh and 8000h alike). **The
/// value 1 is a CHOICE (2026-10-29)**; devices 1 and 2 stay as the caller had
/// them (no cartridge or other backup device modelled).
pub const DEVICE_PRESENT: u16 = 1;

/// The service-page slot holding the library's function table, a data pointer, not a service.
/// Observed at run time, not from disassembly (re-derived
/// 2026-10-28): after INIT it reads the long here as data and reaches the trap at table + 1Ch;
/// pointed at zeros (the `PEACH_BIOS_SLOT_06000354` experiment) it calls the long at offset 1Ch.
pub const TABLE_SLOT: u32 = 0x0600_0354;

/// Entries reached so far, each observed at run time, not from
/// disassembly (HLE-BIOS.md's tables have the arguments): +1Ch, +14h, +0Ch, +28h, +10h.
pub const SEEN: [u32; 5] = [0x1C, 0x14, 0x0C, 0x28, 0x10];

/// +10h writes a file: R4 = 0, R5 = a record with the name at 0 and the size at [`SIZE_AT`],
/// R6 = the data. Observed at run time, 2026-10-20: a title passes
/// `GUARDIAN_HE`, 488h and the buffer +14h is given.
pub const WRITE: u32 = 0x10;
/// +14h reads a file: R4 = 0, R5 = the name, R6 = the buffer. Observed at run time
/// at boot, with the name +10h writes and the buffer it writes from; it treats a zero
/// result with the buffer untouched as a damaged file and goes on after a non-zero one.
pub const READ: u32 = 0x14;
/// +0Ch reports a device's space into a record: R4 = the device (0, 1, 2 seen), R5 = a size,
/// R6 = the record (HLE-BIOS.md). Peach answers device 0 (the internal RAM, its store) only,
/// and fills [`FREE_BYTES_AT`] and [`FREE_BLOCKS_AT`].
pub const SPACE: u32 = 0x0C;
/// Where +0Ch leaves the device's free space in bytes. Observed at run time
/// (2026-10-20), re-derived 2026-10-28 by value variation: called with R5 = 99Fh (its
/// file's size), it reads the long here once and needs at least R5 + 32 (Technical Bulletin #9's
/// "+ 32"), unsigned (9BEh warns; 9BFh, 80000000h and FFFFFFFFh pass). The unit is ST-079B's
/// "Memory available" (p.10) in bytes.
pub const FREE_BYTES_AT: u32 = 0x0C;
/// The record's long at 14h. Observed (2026-10-28, value variation and labelled data reads only):
/// three titles read it once after
/// +0Ch and act on zero or non-zero alone (zero: their save-memory warning); at pdz2's save point
/// 1 to FFFFFFFFh behave alike, so its magnitude is not observed. **What Peach writes is
/// a CHOICE (2026-10-28), not an observation:** the store's free space in Technical
/// Bulletin #9's 64-byte blocks ([`free_blocks`]; 1FFh in an empty store).
pub const FREE_BLOCKS_AT: u32 = 0x14;

/// The record's long at 10h: **the same free TB#9 blocks, a CHOICE (2026-10-29)**,
/// consistent with [`FREE_BLOCKS_AT`]. Observed (method 2, value variation and a marker read):
/// a title reads it once after +0Ch (R5 = 0) and warns "an additional one block of free
/// memory is required" below 2; 2 and above pass. The unit is not observed. Another title reads it too.
pub const FREE_BLOCKS_10_AT: u32 = 0x10;

/// The size's offset in +10h's record (observed: 488h there, the options' length).
pub const SIZE_AT: u32 = 0x1C;
/// The longest name, with its terminating zero (observed: `GUARDIAN_HE` and its zero fill the
/// record's first 12 bytes, a second string starts at 0Ch).
pub const NAME_LEN: usize = 12;
/// What +14h answers for a file that isn't there. A model: the title seen only tests for
/// zero; 1, 2, 80h and FFFFFFFFh all behave the same.
pub const NOT_FOUND: u32 = 1;
/// What +10h answers when the file doesn't fit (a model, not yet seen).
pub const NO_ROOM: u32 = 1;

/// Peach's own layout of the backup RAM's data (the window's odd bytes), used while no title is
/// seen reading the window raw: this magic, then entries of a 12-byte name, a big-endian
/// 32-bit size and the data, until a name starting with 0. A window without the magic holds no
/// files (a blank or foreign RAM) and is laid out afresh on the first write.
pub const MAGIC: &[u8; 8] = b"PEACHBUP";
const HEADER: usize = 16;
const ENTRY: usize = NAME_LEN + 4;

fn entries(data: &[u8]) -> Vec<(usize, [u8; NAME_LEN], usize)> {
    let mut out = Vec::new();
    if data.len() < HEADER || &data[..8] != MAGIC {
        return out;
    }
    let mut at = HEADER;
    while at + ENTRY <= data.len() && data[at] != 0 {
        let name: [u8; NAME_LEN] = data[at..at + NAME_LEN].try_into().unwrap();
        let size = u32::from_be_bytes(data[at + NAME_LEN..at + ENTRY].try_into().unwrap()) as usize;
        if at + ENTRY + size > data.len() {
            break;
        }
        out.push((at, name, size));
        at += ENTRY + size;
    }
    out
}

/// A name as stored: up to its first zero, zero-padded to [`NAME_LEN`].
pub fn name_key(name: &[u8]) -> [u8; NAME_LEN] {
    let mut k = [0; NAME_LEN];
    for (d, &s) in k.iter_mut().zip(name.iter().take_while(|&&b| b != 0)) {
        *d = s;
    }
    k
}

/// Free bytes in the backup RAM's data under Peach's layout (all but the header in a RAM with no
/// files yet).
pub fn free_bytes(data: &[u8]) -> usize {
    let used = HEADER + entries(data).iter().map(|e| ENTRY + e.2).sum::<usize>();
    data.len().saturating_sub(used)
}

/// Free space in Technical Bulletin #9's 64-byte blocks, whole blocks only (a
/// choice for [`FREE_BLOCKS_AT`]).
pub fn free_blocks(data: &[u8]) -> usize {
    free_bytes(data) / 64
}

/// The file `name` in the backup RAM's data, if it is there.
pub fn read_file(data: &[u8], name: &[u8; NAME_LEN]) -> Option<Vec<u8>> {
    entries(data).into_iter().find(|e| &e.1 == name).map(|(at, _, size)| data[at + ENTRY..at + ENTRY + size].to_vec())
}

/// Writes (or replaces) the file `name`; false when it doesn't fit, leaving the data as it was.
pub fn write_file(data: &mut [u8], name: &[u8; NAME_LEN], file: &[u8]) -> bool {
    let mut kept: Vec<([u8; NAME_LEN], Vec<u8>)> =
        entries(data).into_iter().filter(|e| &e.1 != name).map(|(at, n, size)| (n, data[at + ENTRY..at + ENTRY + size].to_vec())).collect();
    kept.push((*name, file.to_vec()));
    let need = HEADER + kept.iter().map(|(_, f)| ENTRY + f.len()).sum::<usize>();
    if name[0] == 0 || need > data.len() {
        return false;
    }
    data.fill(0);
    data[..8].copy_from_slice(MAGIC);
    let mut at = HEADER;
    for (n, f) in kept {
        data[at..at + NAME_LEN].copy_from_slice(&n);
        data[at + NAME_LEN..at + ENTRY].copy_from_slice(&(f.len() as u32).to_be_bytes());
        data[at + ENTRY..at + ENTRY + f.len()].copy_from_slice(&f);
        at += ENTRY + f.len();
    }
    true
}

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
    fn files_are_kept_by_name() {
        let mut data = vec![0u8; 0x8000];
        let gh = name_key(b"GUARDIAN_HE\0GUR_HER");
        assert_eq!(&gh[..11], b"GUARDIAN_HE");
        assert_eq!(read_file(&data, &gh), None, "a blank RAM holds no files");
        assert!(write_file(&mut data, &gh, &[1, 2, 3]));
        assert!(write_file(&mut data, &name_key(b"OTHER"), &[9; 100]));
        assert!(write_file(&mut data, &gh, &[4, 5]), "a rewrite replaces");
        assert_eq!(read_file(&data, &gh).as_deref(), Some(&[4u8, 5][..]));
        assert_eq!(read_file(&data, &name_key(b"OTHER")).map(|f| f.len()), Some(100));
        assert!(!write_file(&mut data, &name_key(b"BIG"), &vec![0; 0x8000]), "too big for the RAM");
        assert_eq!(read_file(&data, &gh).as_deref(), Some(&[4u8, 5][..]), "unchanged after a refusal");
        assert_eq!(free_bytes(&data), 0x8000 - 16 - (16 + 2) - (16 + 100));
        assert_eq!(free_bytes(&vec![0; 0x8000]), 0x7FF0);
        assert_eq!(free_blocks(&vec![0; 0x8000]), 0x1FF, "an empty store");
        assert_eq!(free_blocks(&data), (0x8000 - 16 - (16 + 2) - (16 + 100)) / 64);
    }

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
