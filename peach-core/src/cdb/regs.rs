//! The CD block's wire format as observed: every value here comes from a runtime trace of a
//! title's accesses to the CS2 window and the live registers of its poll loops, never from
//! disassembling the title's linked library (the ruling, 2026-10-18,
//! docs/CD-BLOCK.md). This file is kept isolated: if the ruling is overturned, it is what comes
//! out. The meanings are ST-38's (its register and report descriptions), matched by shape.
//!
//! Each entry: "observed from <title>, runtime trace, not from disassembly", then what was seen.

/// The interrupt cause register (ST-38's HIRQREQ), 16 bits.
///
/// Observed at run time, not from disassembly: every V-blank its
/// handler reads this word (a 16-bit read of 25890008h) and acts on bit 5, ST-38's
/// "disc changed" cause; its CD library polls the same word while it waits on the block.
pub const HIRQ: u32 = 0x0589_0008;

/// The four 16-bit response registers (ST-38: a response is 8 bytes), in order.
///
/// Observed at run time, not from disassembly: the library reads
/// 25890018h, 2589001Ch, 25890020h, 25890024h as 16-bit reads, twice, and compares the two reads
/// before using them (ST-38/TB#8's periodic report, read without a command).
pub const CR: [u32; 4] = [0x0589_0018, 0x0589_001C, 0x0589_0020, 0x0589_0024];

/// The report's layout in CR1-CR4 (ST-38's CD status information: status, CD flag and repeat
/// count, CTL/ADR, TNO, IDX, FAD).
///
/// Observed at run time, not from disassembly: the library copies
/// the eight bytes as status = CR1's high byte, then the next four bytes in order, and masks
/// the last three with 00FFFFFFh (a 24-bit frame address).
pub mod report {
    /// Byte 0 (CR1 bits 15-8): the status.
    pub const STATUS_BYTE: usize = 0;
    /// Bytes 5-7 (CR3 bits 7-0, CR4): the frame address.
    pub const FAD_BYTES: std::ops::Range<usize> = 5..8;
    /// The status FFh is a rejected command (ST-38 p20: "all bits 1 (0xFF) indicates REJECT").
    /// The library compares the status with FFh (live operand R3 = FFh at its check).
    pub const REJECT: u8 = 0xFF;
    /// A periodic report the library accepts has this status bit set. Observed at run
    /// time, not from disassembly: with the bit clear the library
    /// returns its error -8 (live operands: R3 = 20h ANDed with the status, then R14 = -8).
    pub const PERIODIC: u8 = 0x20;
}
