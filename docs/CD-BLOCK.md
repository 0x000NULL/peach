# The CD block HLE: design (approved 2026-10-18)

The CD block (an SH-1 with its own ROM, never dumped or read) is HLE'd at its host interface,
the A-bus CS2 window at 25800000h. The HLE serves the disc that is already open (`disc/`,
streamed). Our HLE BIOS's boot already reads IP.BIN and the first-read file straight from the disc
(docs/HLE-BIOS.md). Everything after that goes through this interface: the titles' own reads,
file-system queries and CD-DA.

## What the documents give, and what they don't

**ST-38-R1 (the CD Communication Interface) gives the model:**
- The four host registers and their bits:
  - DATATRNS, the data port;
  - DATASTAT (DIR, FUL, EMP);
  - HIRQREQ (CMOK, DRDY, CSCT, BFUL, PEND, DCHG, MPEG; writing 0 clears, and IRQ is the OR of
    the causes);
  - HIRQMSK.
- Commands of 8 bytes in and an 8-byte response (`CDC_SysPrimCmd`), with REJECT (FFh) and WAIT.
- The drive statuses and their codes:

  | Status | Code |
  |---|---|
  | BUSY | 00h |
  | PAUSE | 10h |
  | STANDBY | 11h |
  | PLAY | 20h |
  | SEEK | 21h |
  | SCAN | 22h |
  | OPEN | 30h |
  | NODISC | 31h |
  | RETRY | 32h |
  | ERROR | 33h |
  | FATAL | 34h |

  These are from ST-38 p.20 (Data Types 3.1), checked against the page's layout. Two status
  bits sit above the code: "data transfer requested" and WAIT/ACK. Their bit positions are
  illegible in the scan, so they are observed.

- The drive's transition diagram: after startup it pauses at FAD 150, and the transitions are
  BUSY.
- The status report: status, CD flag, repeat count, CTL/ADR, TNO, IDX, FAD.
- Play ranges (by FAD or track/index), the repeat rules, PEND, and BFUL pausing the drive.
- 24 selectors, each a filter (FAD range, subheader conditions, mode) and a buffer partition,
  joined by connectors (true/false outputs, OR-joins into a partition).
- Sector formats (XA based), what a soft reset clears, and the file system's view: directory
  numbers from the path table, a held window of file information, and reading a file by its id.
- The full function list (sections 1-10), which is the list of operations the HLE has to answer.

**TB#8 adds** (in ST-TECH.pdf, pp.11-18):
- The periodic response, refreshed every 13.3 ms at standard speed, 6.7 ms at double speed and
  ≤16.7 ms otherwise.
- The corrected play and repeat rules (Table 4.5) and the seek-home behaviour.
- The standby time setting.
- The data port is read in long words, upper word first.
- The held file-information window is 254 entries.

**The SCU manual** gives:
- The A-bus external interrupts (vector 50h and up). Which line the CD block drives is not
  stated.
- The SCSP's EXTS (ST-077), the external digital audio input that CD-DA enters through.

**Nothing allowed gives the wire format:**
- the registers' addresses inside the CS2 window;
- which response word is which;
- the command codes and how each command's arguments are packed into the 8 bytes;
- the buffer's total size in sectors;
- the CD block's interrupt line.

ST-38 states all of these only as library calls. ST-162 has them inside the library manual,
and it is never read.

## Proposal: fill the gap by observing titles (Mango's rule)

1. **A trace, not a disassembly.**
   - `peach-test --trace-cdb` logs every access to 25800000h-258FFFFFh: the time, the CPU, the
     PC, the width, the address and the value. It also logs the SCU interrupt lines the CD block
     could use.
   - When a title waits on something we don't answer yet, the trace also records that poll
     loop's live operands (the address it reads, the mask and the compare value) from the
     interpreter at run time.
   - We never statically disassemble or decompile the linked CDC library. The trace is about
     what the title does on the bus, which is exactly what we have to reproduce.
2. **Meaning from the documents.** Each command code is matched to an ST-38 function by the
   shape of its arguments, never by reading library code. Examples:
   - a FAD near 150 plus a sector count is a play or a read;
   - a selector number from 0 to 23 is a filter or partition call;
   - a directory number is ChgDir/ReadDir.

   The response is then built from ST-38's description of what that function returns.
3. **One table of named constants.**
   - All observed facts sit in one table in `cdb/regs.rs`: the register offsets, the command
     codes and their argument packing.
   - This document records each one as "observed from <title>, <what was seen>".
   - Anything not yet observed answers REJECT and is logged.
4. **The order of titles:** Guardian Heroes first (a small boot, plain data reads), then Virtua
   Fighter 2 and Daytona USA (CD-DA), then Panzer Dragoon II, X-Men vs. SF (the 4 MB cart) and
   Panzer Dragoon Saga.

## The HLE's shape (`peach-core/src/cdb/`)

- `mod.rs`:
  - the host registers and the HIRQ/mask logic;
  - the command and response latch, with the response after a fixed delay (ST-38: 50-70 µs);
  - the periodic report at TB#8's cycles;
  - the interrupt to the SCU.
- `drive.rs`:
  - the status machine of Fig 4.1 and Table 4.5;
  - FAD, the play range, repeat and seek;
  - reads at 75 or 150 sectors/s (1x or 2x).

  Seek time is a simple function of distance, kept in one place and measured against titles at
  M8. Each sector is a scheduler event on the SH-2 timeline, like the SCSP's samples, so the
  timing is deterministic under both schedules.
- `select.rs`: the 24 filters and partitions, the connectors, and the shared sector buffer (its
  size is observed; until then it is a named assumption). BFUL pauses the drive.
- `xfer.rs`:
  - the data port: sector data, TOC, file information and the subcode buffers;
  - DATASTAT;
  - long-word reads;
  - SCU DMA from the port (A-bus reads already exist).
- `files.rs`: the file-system commands on Fig's `iso9660.rs` (directory numbers, the 254-entry
  window, file ids).
- **CD-DA:** audio sectors in PLAY go to the SCSP's EXTS input. They are mixed there with the
  levels the title sets (EFSDL/EFPAN for EXTS), at 44.1 kHz, which is already the SCSP's rate.
- **Save states:** a `CDB ` section with the registers, drive, selectors, buffer contents and
  pending events. The disc itself is not saved; it is identified by the game id.
- **Out of scope** (listed in COMPAT): the MPEG card (the MPEG bits and commands answer REJECT),
  the BIOS's CD player, and subcode R-W beyond returning empty packs unless a title needs them.

## Tests

- **`cdtest`, our own MIT program**, on a `testdisc.rs` disc with a data track and two audio
  tracks. It drives the interface through the observed constants:
  - status and the periodic report;
  - TOC and session;
  - a filtered read into two partitions;
  - the file-system calls on a nested directory;
  - CD-DA play with repeat and PEND;
  - BFUL.

  Its checks come from ST-38 and TB#8, never from a title's behaviour.
- **Titles:** each exit title past its boot to a fixed frame (`discs.rs`, PEACH_ROMS), with
  goldens only after the contact sheet. The first-read boot fallback stays per title in COMPAT
  until the title's own reads work.
- `SH2_CHECK=1` and both schedules agree on `cdtest`. A save state taken mid-read round-trips
  (`tests/state.rs`).

## The answers (2026-10-18)

The design is approved.

1. **Observation: yes.** A runtime trace of CS2 traffic is inside Mango's rule; it is the same
   ruling Orange got for the PVR chip ID. Conditions:
   - Values come only from bus accesses and live register state at run time.
   - No static disassembly, and no walking of the linked library's code or literal pools.
   - Commands are matched to ST-38 functions by argument shape.
   - All observed facts sit in one isolated named-constant table (`cdb/regs.rs`). Each entry is
     recorded "observed from <title>, runtime trace, not from disassembly", with the title and
     the field. If the ruling is overturned, that table is what comes out.
2. **ST-38: the model and the register semantics only.** Its signatures, structures, names and
   examples are never copied into code; we use our own names and types.
3. **The order:** Guardian Heroes; then VF2 and Daytona USA (CD-DA); then PDZ2, XvSF and PDS.

## Open questions

1. **The observation method.** Is a run-time trace of the title's CS2 accesses, plus a stuck
   poll loop's live operands, inside Mango's rule? I read "Linked SDK libraries inside a title
   are not a spec" as forbidding reading the library's code, not watching its bus traffic.
   Please confirm, or rule it out (that would leave the CD block undoable without another
   document).
2. **ST-38's use.** Is it OK to use it for the model and register semantics only, never its
   function signatures, structures or examples (as in CLEAN-ROOM)? It is the standalone
   External Specification, not ST-162.
3. **Guardian Heroes first**, then as listed?
