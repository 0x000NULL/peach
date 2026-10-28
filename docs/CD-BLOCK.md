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
     loop's address read and its values. ~~The mask and the compare value (live operands)~~:
     not since 2026-10-28 (CLEAN-ROOM's amended line); the facts that rested on them are
     marked WITHDRAWN in `cdb/regs.rs`.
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
  - reads data at 150 sectors/s (2x; TB#8: standard speed cannot be set for data) and CD-DA
    at 75.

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
- **CD-DA (built, M5 2026-10-20):** audio sectors in PLAY go to the SCSP's EXTS input
  (`Cdb::audio`). Each sector is 588 frames of 16-bit little-endian left, right, read one frame a
  sample. They are mixed there at the levels the title sets (EFSDL/EFPAN for EXTS, slots 16 and
  17), at 44.1 kHz, which is already the SCSP's rate. TB#2 (preemphasis) confirms that CD-DA
  passes through the SCSP's output stage.
  - Choices: CD-DA plays at its own rate, 75 sectors a second, whatever the read speed, because
    no document gives a CD-DA speed. Audio sectors are never buffered, so a full buffer doesn't
    stop them. The queue to the SCSP holds at most two sectors, oldest dropped.
  - Observed at runtime:
    - Daytona USA (USA) plays track 3 once (PLAY 1000 0301 0000 0363, mode 00) and sets EXTS0 and
      EXTS1 to EFSDL 3, centred (0060h).
    - Guardian Heroes (USA) plays track 20 on endless repeat (mode 0Fh) for its title. It sets
      EXTS0 to EFSDL 6 panned hard left (00DFh) and EXTS1 to EFSDL 6 hard right (00CFh), which
      fits our EXTS0 = left.
- **Save states:** a `CDB ` section with the registers, drive, selectors, buffer contents and
  pending events. The disc itself is not saved; it is identified by the game id.
- **Out of scope** (listed in COMPAT): the MPEG card (the MPEG bits and commands answer REJECT),
  the BIOS's CD player, and subcode R-W beyond returning empty packs unless a title needs them.

## Command breadth (the audit, 2026-10-20)

**Method.** Every command the seven probe runs send was counted with `PEACH_CDB_CMDLOG=1`:
gh-play (14000 frames), Daytona, Radiant Silvergun, PDZ2, XvSF, PDS disc 1 and VF2. No title
sends a command Peach does not know: the `_ =>` branch ("unknown command") never fires. All
seven send 02h, 03h, 04h, 06h, 10h, 30h, 42h, 44h, 46h, 48h, 50h-53h, 61h and 62h; six send
60h and 75h. Only XvSF sends 63h, only VF2 sends 40h, and only GH sends 11h. Each command's
distinct arguments were then checked against ST-38 and TB#8.

**Implemented from ST-38/TB#8, with a test each (`cdb/device.rs`):**

| Command | Seen | What changed |
|---|---|---|
| 04h init | `0400 0000 0000 040F/050F` (all); `04FF FFFF 0000 FFFF` (Daytona); `0400 0384 …` (XvSF); `0401` (XvSF, VF2) | TB#8 p.78 (1): data cannot be set to standard speed. Daytona's flag FFh had put its reads at 1x, and data now always reads at 2x. TB#8 p.78 (2): the standby time in CR2: 0 is 180 s, 3Ch-384h is seconds, FFFFh is no change. <PAUSE> becomes <STANDBY> when it runs out (ST-38 1.6(2)). A soft reset also clears the play information (range to the whole disc, mode 0), the standby time and the transfer (§5.4, "host information"). |
| 06h end transfer | `0600` (all) | ST-38 1.9: the answer is the block side's set size, or 0 if the host moved fewer words; moving more still answers the set size. Before, it answered the words moved. Same layout as 53h (CR1 low, CR2). |
| 11h seek | `11FF FFFF` (GH, 41 times) | ST-38 2.2/3.4: a frame address or a track/index moves the pickup and pauses; FFFFFFh pauses where it is (as before). The position is encoded as PLAY's start, matched by shape; only FFFFFFh is observed. |
| 30h connect | `3000 … 0000` (all); `3000 0000 FF00` (VF2) | ST-38 5.3.4: "if the connection is completely cut off, the stream stops." With no filter connected the drive now holds its place, where before it read on and threw the sectors away. |
| 44h filter mode | `4401` (all); `4441` (VF2, after its 40h range) | ST-38 5.5(2): bit 7 returns the conditions to their defaults. The range now counts only with the "valid sector range" bit: 40h, by use (`regs::filter_mode`). |
| 52h/61h/63h | counts 1-0Ah | ST-38 7.1: at the 2048 length a mode 2 form 2 sector gives 2324 bytes, and the actual size counts them. No exit title has form 2 sectors in these runs. |

**Specified by ST-38, but not on the wire we have seen (recorded, not guessed):**
- **42h subheader conditions.** Seen as `4200 0000 0000 0000` (all titles) and `42FF FFFF 0000
  FFFF` (VF2). ST-38 3.6 gives the conditions (FN, CN, SM mask and value, CI mask and value), but
  not where 42h carries them. The mode's FN/CN/SM/CI/reverse bits (0-4 by the list's order) are
  therefore not applied. Every title sets mode 01h, and their data tracks are mode 1, whose
  subheaders are 0 (§5.4).
- **48h reset selector.** Seen as `48FC 0000 FF00` (all) and `4800 0000 0000` (all, up to 101
  times). ST-38 5.9 gives six flags, but its diagram does not say which bit is which; FCh sets all
  six. Its function has no partition argument, yet the wire has one in CR3 high. Kept as before:
  flags other than 0 reset everything, and flags 0 clear the named partition.
- **60h sector length.** Seen only as `6000 FF00` (get 2048, put no change). ST-38 7.1 names
  2336, 2340 and 2352, but not their codes.
- **CDC_SPOS_END / CDC_SNUM_END** (ST-38 2.0): no title sends either. Their codes are not in
  ST-38.
- **10h play mode bit 7** ("doesn't move the pickup", 3.5(1)): never set. Modes seen: 00h, 0Fh.
- **The seek's "home" position** (3.4, CDC_PTYPE_DEF): its code is not in ST-38. An unknown
  position is logged ("seek to an unknown position").
- **The INIT flag's other bits** (RW subcode, mode 2 subheader, form 2 retry, the change
  request): their places are illegible. What Daytona's FFh means beyond bit 0 is open, and bit 0
  is still read as a soft reset.
- **The periodic report while CD-DA plays.** TB#8 gives 6.7 ms for double-speed play and
  13.3 ms for standard-speed play. It does not say which a CD-DA play is, and our 75 sectors a
  second for CD-DA is a choice. Every play stays at 6.7 ms, as data reads are 2x. Tried
  2026-10-20: 13.3 ms during CD-DA moves Guardian Heroes' stage 1 golden (frame 14500, the
  title's music being CD-DA). It was not kept, because it rested on our choice and not on a
  document.
- **ECC and retry counts** (1.6(3)(4)): an image reads without errors, so they change nothing.
- **75h**: not in ST-38's list (as before).
- **50h buffer size** (6.1): the total of 200 sectors is still a model.

## The tray (M7, for the apps' disc swap)

From ST-38 alone (Fig 4.1, 4.2, the HIRQ bits): `Cdb::open_tray` is the "Manual Open". The
drive goes to <OPEN>, DCHG (HIRQ bit 5, "disk has changed (tray is open)") is raised, and the
session information, the TOC, is cleared ("initialized when the tray is opened"). The host
information (filters, partitions, sector lengths) stays ("tray opening is ignored").
`Cdb::close_tray` is the "Manual Close": the TOC is read and the drive pauses at FAD 150 ("there
is a disc"), or reports <NODISC> with none. Our choices, since ST-38 gives no times: the
transition's <BUSY> and the TOC read take no time, and the apps hold the tray open for 60 fields
(CORE-ABI v1.3's swap). How a title reacts to DCHG is the title's own code, which is not read;
which discs may go in is the apps' rule (docs/ffi-v1.8.md rule (g)).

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
- `SH2_CHECK=1` (from M6, with the cached interpreter) and both schedules agree on `cdtest`. A save state taken mid-read round-trips
  (`tests/state.rs`).

## The answers (2026-10-18)

The design is approved.

1. **Observation: yes.** A runtime trace of CS2 traffic is inside Mango's rule; it is the same
   ruling Orange got for the PVR chip ID. Conditions:
   - Values come only from bus accesses and live register state at run time (amended
     2026-10-28: bus accesses, with PCs as locations; no live register state).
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

## Observation log

Facts go in `cdb/regs.rs`, each with its observation. This log keeps the sequence and the open
hypotheses.

**The first title traced, 2026-10-18.**
- **Booting.** The title boots by the first-read fallback. It reads the periodic report (CR1-CR4
  twice) and polls HIRQ bit 5 every field.
- **Probing.** Experiments with `PEACH_CDB_*` (diagnostic only; `cdb/mod.rs` marks them; off by
  default):
  - The library accepts a report whose status has 20h set.
  - It needs CMOK before each command.
  - A command's answer is read from CR1-CR4 after the CR4 write.
- **Commands in the order seen** (CR1 CR2 CR3 CR4):

  | Command | Notes |
  |---|---|
  | 7500 0000 0000 0000 | waits for HIRQ 200h |
  | 0400 0000 0000 040F | init, matched by shape |
  | 6000 FF00 0000 0000 | waits 40h; §7.1 set sector length? FFh = "no change"? |
  | 0000 0000 0000 0000 | status |
  | 0600 0000 0000 0000 | then clears DRDY; ends a data transfer? |
  | 0200 0000 0000 0000 | TOC: 204 words read from 25898000h when CR2 = 00CCh |
  | 0600 / 0300 / 0301 | sessions 0 and 1; CR3's high byte = a track number |
  | 48FC 0000 FF00 0000 | waits 40h; §5.9 reset selector (flags FCh, partition FFh = none)? |
  | 4401 / 4200 / 4603 00FF | wait 40h; §5.5 filter mode, §5.3 subheader, §5.7 connection? |
  | 5000 / 5100 / 5200 ..0001 / 5300 | §6.1-6.4 buffer information? With 5000 answered as an empty buffer (free C8h, 18h partitions, total C8h; a guess), it moves on |
  | 0000 repeated | the status, polled tens of thousands of times: it waits for a drive state. Next step |

- **The section hypothesis.** The groups by tens follow ST-38's sections 1-8 in order. In
  section 1, GetLastStat and DataReady would not be commands: TB#8 says the last status comes
  from the last response, and DataReady is the wait for DRDY. That gives 00h current status,
  01h hardware info, 02h TOC, 03h session, 04h init, 05h open tray, 06h end data transfer. Only
  04h is confirmed by its arguments, and 02h/03h by their answers.
- **Later the same day: the title reads its files.** Settled, each in `regs.rs`:
  - 53h is not sector information: its CR1 low/CR2 is the size in words the library fetches
    (answer 0400h: 512 longs; 0200h: 256). 52h calculates the size, 53h returns it.
  - Session 1's start is 0: the library adds it to the TOC's FADs (answered 150, it played
    013Ch = 150 + 166 for the primary volume descriptor at FAD 166).
  - The FADs in the TOC, reads and the lead-out are absolute (track 1 at 150).
  - Then the library reads the volume descriptors and the directory one sector per play
    (`10 80 00A6 0080 0001`, then 51h, 52h, 53h, 61h, 06h, 62h), and a 46-sector file from FAD
    4584h in one play (`1080 4584 0080 002E`), sector by sector.
- **Open (the original list, as it stood before):**
  - the status the polling loop waits for;
  - the answer formats of 06h and 50h-53h;
  - what 75h is (not in ST-38's list);
  - the buffer's size;
  - the service 06000310h.
