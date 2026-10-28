//! The CD block's wire format as observed: every value here comes from a runtime trace of a
//! title's accesses to the CS2 window (and, before 2026-10-28, the live registers of its poll
//! loops: those facts are marked WITHDRAWN under CLEAN-ROOM's amended line), never from
//! disassembling the title's linked library (the ruling, 2026-10-18,
//! docs/CD-BLOCK.md). This file is kept isolated: if the ruling is overturned, it is what comes
//! out. The meanings are ST-38's (its register and report descriptions), matched by shape.
//!
//! Each entry: "observed from <title>, runtime trace, not from disassembly", then what was seen.

/// The interrupt cause register (ST-38's HIRQREQ), 16 bits.
///
/// Observed at run time, not from disassembly: every V-blank its
/// handler reads this word (a 16-bit read of 25890008h, the bus trace). WITHDRAWN 2026-10-28:
/// "bit 5 is the one it acts on" (a live operand); its CD library
/// polls the same word while it waits on the block.
pub const HIRQ: u32 = 0x0589_0008;

/// The four 16-bit response registers (ST-38: a response is 8 bytes), in order.
///
/// Observed at run time, not from disassembly: the library reads
/// 25890018h, 2589001Ch, 25890020h, 25890024h as 16-bit reads, twice over, in that order (the
/// bus trace), and uses them only when the two reads agree (ST-38/TB#8's periodic report, read
/// without a command).
pub const CR: [u32; 4] = [0x0589_0018, 0x0589_001C, 0x0589_0020, 0x0589_0024];

/// The data port (ST-38's DATATRNS).
///
/// Observed at run time, not from disassembly: after command 02h
/// answered with CR2 = N, the library reads N 16-bit words from 25898000h (with N in CR3 or CR4
/// instead it reads none).
pub const DATA: u32 = 0x0589_8000;

/// The sector data port, read in longs (TB#8: the data ports are read as long words).
///
/// Observed at run time, not from disassembly: after command 61h
/// with CR4 = 1 the library reads 512 longs (one 2048-byte sector) from 25818000h, as 32-bit
/// reads (the bus trace).
pub const SECTOR_DATA: u32 = 0x0581_8000;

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
    /// (The library's compare with FFh, a live operand: WITHDRAWN 2026-10-28; ST-38 p20 alone.)
    pub const REJECT: u8 = 0xFF;
    /// A periodic report has this status bit set. Observed by value variation (2026-10-28, PROGRESS "CD-model value variation"; the ruling): with it clear,
    /// the title tested diverges and never reaches its title (black at f8745). The earlier
    /// evidence (live operands) is WITHDRAWN 2026-10-28. ST-38 p20 gives CdcRet's encoding (the
    /// library functions' return code, not CR1), with bits 7 (WAIT) and 6 (data transfer
    /// requested) and no periodic bit: the two encodings differ.
    pub const PERIODIC: u8 = 0x20;
}

/// The status code in the status byte's low nibble: ST-38's statuses in the order it lists
/// them (BUSY 0, PAUSE 1, STANDBY 2, PLAY 3, SEEK 4, SCAN 5, OPEN 6, NODISC 7, RETRY 8,
/// ERROR 9, FATAL 0Ah).
///
/// The earlier evidence (live operands at 06016C04h-06016C12h and 0601730Ah) is WITHDRAWN
/// 2026-10-28. ST-38 p20 gives CdcRet's encoding (the library functions' return code, not CR1:
/// BUSY 00h, PAUSE 10h, STANDBY 11h, PLAY 20h, ... OPEN 30h, NODISC 31h, ... FATAL 34h); the two
/// encodings differ. Observed by value variation (2026-10-28, PROGRESS "CD-model value variation"; the ruling): ST-38 p20's values, whole or PAUSE alone,
/// leave the title tested never drawing. Per value: PAUSE observed; PLAY not separated by
/// variation (identical with 20h; ours kept); OPEN and NODISC PROVISIONAL (list order only, not
/// exercised); the rest by list order.
pub mod status {
    pub const BUSY: u8 = 0x0;
    pub const PAUSE: u8 = 0x1;
    pub const STANDBY: u8 = 0x2;
    /// Not separated by variation (identical with ST-38 p20's 20h).
    pub const PLAY: u8 = 0x3;
    pub const SEEK: u8 = 0x4;
    pub const SCAN: u8 = 0x5;
    /// PROVISIONAL: ST-38's list order only, not exercised by any variation (COMPAT).
    pub const OPEN: u8 = 0x6;
    /// PROVISIONAL: ST-38's list order only, not exercised by any variation (COMPAT).
    pub const NODISC: u8 = 0x7;
    pub const RETRY: u8 = 0x8;
    pub const ERROR: u8 = 0x9;
    pub const FATAL: u8 = 0xA;
}

/// HIRQ's bits as the library uses them.
///
/// Observed at run time, not from disassembly: before each command
/// the library writes HIRQ with 0 in CMOK and in the bits it will wait for (FFFEh, FDFEh,
/// FFBEh), then polls HIRQ until those bits are set; with CMOK clear when it starts, it returns
/// -2 (ST-38's "CMOK flag is not 1").
pub mod hirq {
    /// ST-38 bit 0: a command can be issued (the response is set).
    pub const CMOK: u16 = 0x0001;
    /// ST-38 bit 1: data is ready at the data port. The library clears it after command 02h's
    /// data is read and before the next data command.
    pub const DRDY: u16 = 0x0002;
    /// ST-38 bit 2: a sector was stored (named by ST-38; not yet observed in use).
    pub const CSCT: u16 = 0x0004;
    /// ST-38 bit 3: the buffer is full (named by ST-38; not yet observed in use).
    pub const BFUL: u16 = 0x0008;
    /// ST-38 bit 4: play ended (named by ST-38; not yet observed in use). The library clears
    /// bits 3 and 4 together (FFE7h) after its first selector setup.
    pub const PEND: u16 = 0x0010;
    /// ST-38 bit 5: the disc changed; the title's V-blank handler reads HIRQ every field.
    pub const DCHG: u16 = 0x0020;
    /// The library waits for this bit after commands 42h, 44h, 46h, 48h and 60h (it clears it
    /// with FFBEh first). ST-38's text names bit 6 differently; its bit diagram is illegible,
    /// so this is named by use: the end of a selector operation.
    pub const SELECTOR_DONE: u16 = 0x0040;
    /// The library requires this bit before commands 61h and 62h and waits for it after them
    /// (by the bus trace: HIRQ read until it holds 80h). Not in ST-38's list; named by use.
    pub const TRANSFER_DONE: u16 = 0x0080;
    /// The library waits for this bit after command 75h (FDFEh first). Not in ST-38's list.
    pub const FILE_DONE: u16 = 0x0200;
    /// TB#8's SCDQ flag: set when the periodic report is refreshed ("the update timing for the
    /// SCDQ flag is the same"). Observed at run time, not from
    /// disassembly: the library clears it (FBFFh) and then polls for it (060182C0h, 060183B0h:
    /// testing 400h) before reading the report; set at each refresh, the library goes on.
    pub const SCDQ: u16 = 0x0400;
}

/// The filter mode's bits (ST-38 5.5(1)). ST-38's list gives them in order (FN, CN, SM, CI,
/// reverse, sector range, initialise) but its bit diagram is illegible; bit 7, initialise, is in
/// its text (5.5(2)).
pub mod filter_mode {
    /// "Valid sector range". Observed at run time, 2026-10-20,
    /// not from disassembly: a title sets filter 0's range (4000h 09D5h 0000h 0008h) and then
    /// its mode as 41h (4441h), where every exit title sets 01h and no range; matched by use
    /// with the list's sixth item (bits 0-4 the first five).
    pub const RANGE: u8 = 0x40;
    /// "Initialize filter conditions" (ST-38 5.5(2), in its text).
    pub const INIT: u8 = 0x80;
}

/// Issuing a command.
///
/// Observed at run time, not from disassembly: the library writes
/// CR1, CR2, CR3 and CR4 in that order, as 16-bit writes (the bus trace, PCs 06014170h to
/// 06014188h), and the command's code is CR1's high byte. The block answers after the CR4 write.
pub const ISSUE_ON: u32 = CR[3];

/// Command codes, each matched to an ST-38 function by the shape of its arguments.
///
/// The codes seen so far fall into groups by tens that follow ST-38's sections 1-8 in order:
/// 0xh section 1 (common), 4xh section 5 (selectors), 5xh section 6 (buffer information),
/// 6xh section 7 (buffer I/O), 7xh section 8 (file system). Only the ones confirmed by their
/// arguments or their answer are named here; the rest are listed in docs/CD-BLOCK.md as seen.
pub mod cmd {
    /// The current status: no arguments; answered with the report.
    pub const STATUS: u8 = 0x00;
    /// The table of contents (ST-38 1.4). Observed at run time, not
    /// from disassembly: answered with CR2 = N, the library reads N words at the data port and
    /// later reads 4-byte entries at (track - 1) x 4 (ST-38 1.4: 102 entries, 408 bytes). The
    /// data track's CTRL/ADR 41h: Observed by value variation (2026-10-28, PROGRESS "CD-model value variation"; the ruling) (01h instead: the title never draws); the
    /// earlier "testing 40000000h" (a live operand) is WITHDRAWN 2026-10-28.
    pub const TOC: u8 = 0x02;
    /// Session information (ST-38 1.5): CR1's low byte is the session (0, then 1). Observed at
    /// run time, not from disassembly: CR3's high byte of the answer
    /// is taken as a track number and looked up in the table of contents.
    pub const SESSION: u8 = 0x03;
    /// Initialise the CD block (ST-38 1.6): CR1's low byte the initialise flag, CR2 the standby
    /// time, CR4 the ECC repetitions (high byte) and the retries (low byte). Observed at
    /// run time, not from disassembly: 0400h, 0000h, 0000h, 040Fh
    /// (ECC 04h within ST-38's 01h-05h, retries 0Fh within its 01h-0Fh).
    pub const INIT: u8 = 0x04;

    // Hypotheses (the section numbering; argument shapes so far consistent), each to be
    // confirmed by its arguments or its answer before it moves above this line.
    /// 1.9 end the data transfer: the library sends it before and after a data command.
    pub const END_TRANSFER: u8 = 0x06;
    /// 2.1 play (10h): the start in CR1 low and CR2, the end in CR3 low and CR4, the play mode
    /// in CR3 high; bit 23 of a position marks a frame address (the end then a sector count,
    /// ST-38 3.4), FFFFFFh "no change". Observed at run time: 1080h 013Ch 0080h
    /// 0001h, one sector at FAD 13Ch. With bit 23 clear a position is a track and index (bits
    /// 15-8, 7-0): observed at run time, 2026-10-19: 1000h 1401h
    /// 0F00h 1463h after a title's intro, then it polls the report until TNO reads 14h; matched by
    /// value with ST-38 3.4 (track 20, index 1 to index 99, the track's end) and 3.5 (play mode
    /// 0Fh, endless repeat).
    pub const PLAY: u8 = 0x10;
    /// 2.2 seek: 11h with FFFFFFh in CR1-low/CR2 ("no change").
    pub const SEEK: u8 = 0x11;
    /// 4.1 connect the CD device to a filter (30h, the filter in CR3 high; seen 3000h with
    /// filter 0 after the selector setup).
    pub const CD_CONNECT: u8 = 0x30;
    /// 5.1 the filter's sector range (40h): the start FAD in CR1 low and CR2, the count in CR3
    /// low and CR4, the filter in CR3 high (PLAY's layout). Observed at run time
    /// (2026-10-20, runtime trace): 4000h 09D5h 0000h 0008h; to be confirmed by what it reads.
    pub const FILTER_RANGE: u8 = 0x40;
    /// 5.3 filter subheader conditions (42h, filter in CR3 high).
    pub const FILTER_SUBHEADER: u8 = 0x42;
    /// 5.5 filter mode (44h, mode in CR1 low, filter in CR3 high).
    pub const FILTER_MODE: u8 = 0x44;
    /// 5.7 filter connection (46h: CR1 low which outputs, CR2 high the true connection, CR2
    /// low the false one, CR3 high the filter; seen 4603h, 00FFh).
    pub const FILTER_CONNECTION: u8 = 0x46;
    /// 5.9 reset selectors (48h: CR1 low the reset flags, CR3 high the partition, FFh all).
    pub const RESET_SELECTOR: u8 = 0x48;
    /// 6.1 buffer size: answered with the free sectors in CR2, the selectors in CR3 high, the
    /// total in CR4, the library goes on (a model of the answer).
    pub const BUFFER_SIZE: u8 = 0x50;
    /// 6.2 sectors in a partition (51h, partition in CR3 high).
    pub const SECTOR_COUNT: u8 = 0x51;
    /// Calculate the actual size (52h: CR2 the first sector, CR3 high the partition, CR4 the
    /// count); completes with SELECTOR_DONE, the size is fetched with 53h.
    pub const CALC_ACTUAL_SIZE: u8 = 0x52;
    /// Get the actual size (53h): the size in words in the answer's CR1 low/CR2. Observed at
    /// run time, not from disassembly: the library fetches that many
    /// words through SECTOR_DATA (answer 0400h: 512 longs; 0200h: 256), and with zero there it
    /// asks again. (An earlier reading of 53h as sector information was wrong: its FAD-sized CR2
    /// set the length of the fetch.)
    pub const GET_ACTUAL_SIZE: u8 = 0x53;
    /// 7.1 sector length (60h: CR1 low the get length, CR2 high the put length; 0 = 2048).
    pub const SECTOR_LENGTH: u8 = 0x60;
    /// 7.2 get sector data (61h: CR2 the first sector, CR3 high the partition, CR4 the count);
    /// the data is read at SECTOR_DATA (observed: 512 longs for one sector).
    pub const GET_SECTORS: u8 = 0x61;
    /// 7.3 delete sector data (62h, the same arguments).
    pub const DELETE_SECTORS: u8 = 0x62;
    /// 7.4 get and delete (63h).
    pub const GET_DELETE_SECTORS: u8 = 0x63;
    /// Seen first after power-on, waiting for FILE_DONE; not in ST-38's list. Taken as aborting
    /// a file read (nothing to abort at start).
    pub const ABORT_FILE: u8 = 0x75;
}
