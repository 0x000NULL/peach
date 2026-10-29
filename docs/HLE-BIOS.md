# Peach's HLE BIOS

No Sega boot ROM is ever used, asked for or searched for. The 512 KB ROM window holds Peach's own
image (`peach-core/src/bios.rs`), and everything a BIOS does at boot is done in Rust from the end
state the permitted documents describe. Sources: the Boot ROM User's Manual ST-079B (the boot's
flow and the interface it leaves behind; interface only), the Disc Format Standards ST-040 (the
IP.BIN and where it goes), the Dual CPU User's Guide ST-202 (the slave's start), the SMPC manual
ST-169. Section use is listed in `docs/CLEAN-ROOM.md`.

## The ROM image

| Address | Contents |
|---|---|
| 000h-1FFh | the vector table at reset (VBR = 0): power-on and manual reset PC/SP for the master, every other vector to the unhandled trap |
| 400h | `F001`: the boot trap |
| 500h | `F002`: the unhandled-exception trap |
| 800h | the string `PEACH HLE BIOS  ` (a Sega ROM's identification string is not reproduced) |

`F0nn` is an unassigned SH-2 code (Table A.51). Fetched from the ROM window (PC < 80000h) it is not
an illegal instruction but a trap into Rust: `Step::Hle(nn)`. After the service runs the CPU
returns to PR, as the RTS of a real trampoline would. The window is read-only and mirrored up to
FFFFFh.

## The master's boot (trap 01h on CPU 0)

1. Read the IP.BIN header from the disc's first sector (`disc::ip`) and the IP itself (its size
   from E0h).
2. Load the IP at 06002000h and the first-read file at the header's F0h address. The first-read
   file is the root directory's first record after `.` and `..` (ST-040 pp.35-36).
3. Fill both vector tables in work RAM (master 06000000h, slave 06000400h) with the unhandled
   trap, so an exception nobody set up is logged instead of jumping to 0.
4. Set the master's end state: VBR 06000000h (inferred, see CLEAN-ROOM), SP = STACK-M or
   06002000h, SR interrupt mask 15, FRT input-capture vector 64h, SCU RSEL = 1.
5. Set the SMPC's area code from the IP's area symbols (U = 4, J = 1, T = 2, E = Ch; the
   first symbol wins). Peach plays the disc in its own region; the area check is not made. The
   machine is PAL (its clocks, TVSTAT's flag, 313-line fields) for a disc listing E and none of J, T,
   U, else NTSC (`Tv::for_areas`; `PEACH_REGION=pal|ntsc` overrides). Through peach-ffi it stays
   NTSC (v1.8 is frozen), until a new ABI revision.
6. Enter the IP at 06002100h, after the 256-byte system ID.

**Not done:** the security code check and the ring (the CD block HLE answers "authenticated"),
the boot animation, the BIOS's checksum of itself, its CD player and its memory manager. Our test
discs carry our own IP code at 100h, never Sega's security code bytes.

## The on-chip vectors (both CPUs)

The boot leaves VCRC = 6465h and VCRWDT = 6800h on both CPUs (`bios::boot_vectors`):
- **FRT input capture 64h:** ST-202 p8-10.
- **FRT output compare 65h:** observed from titles (the ruling, 2026-10-28; runtime trace, their
  vector use). Five titles (one on its slave)
  install their compare-match handler at 65h and enable it without ever writing VCRC. With 0 there, the
  interrupt took vector 0 (exceptions group Z).
- **WDT interval timer 68h:** observed from titles on the master the same way. On the
  slave it is a CHOICE (unobserved): the same end state as the master.
- **Not set:** VCRD (FRT overflow), VCRWDT's BCMV, VCRDIV and VCRDMA0/1 keep the SH7604's reset value 0, since no
  title has shown one. The levels (IPRA/IPRB) are the titles' own, except the slave's FRT level 1 from its start
  (ST-202).
- **Checked by** `tests/roms/vcrtest` under both schedules: the values read back on both CPUs, and both interrupts
  taken.

## The slave's start (SSHON)

When the SMPC's SSHON completes (its documented duration after the write to COMREG), the slave
powers on at that emulated time and traps to 01h in the ROM. The HLE sets VBR 06000400h, SP =
STACK-S or 06001000h, the FRT input capture on (TIER 81h, vector 64h, level 1, IPRB 0100h), the
on-chip vectors below,
SR = 0, and enters the slave's entry. It is entered directly rather than through an interrupt
(CLEAN-ROOM "Choices on ambiguities"). The entry, in order:
1. **The long at 06000250h** when a title set it (`bios::SLAVE_ENTRY_SLOT`). Observed at
   run time, not from disassembly: each time a title starts the slave it
   calls 06000310h with R4 = 94h and its slave code (0600A594h) between SSHOFF and SSHON;
   06000310h writes the master's vector table, and vector 94h is 06000250h. Started there, the
   slave runs the title's code; idling instead, it faulted on the master's first MINIT.
2. The function the master registered with SYS_SETSINT(164h), the slave's vector 64h (ST-202
   p8).
3. **None:** the slave idles at ROM 2500h (`SLEEP; BRA`) with interrupts open, until one of the
   above and the master's MINIT reach it. Daytona USA and VF2 start the slave this way. A model:
   the boot ROM's behaviour here is not documented.

The master's vector table runs to 060003FFh (256 vectors); the service page (06000200h on) is
its upper half, so a slot may hold a vector a title sets as well as a service.

## Unhandled exceptions (trap 02h) and ignored interrupts (trap 08h)

Vectors below 40h (the CPU's exceptions and TRAPA's) default to an `F002` trap of their own
(ROM 3B00h + 2 x v; 2026-10-28): the vector number, the CPU's stacked PC and SR
are logged (`cpu N: unhandled exception, vector 09h, return PC ..., SR ...`; SH7604 §4's numbers:
04h illegal, 06h slot-illegal, 09h CPU address error, 0Ah DMA address error, 20h-3Fh TRAPA) and
the CPU parks. A slot past the table (e.g. 94h) keeps the plain trap at 500h (`no vector`). A title that reaches this is a bug in Peach, never a reason to load a dump.

Interrupt vectors (40h-7Fh) default to an `F008` trap of their own (ROM 3A00h + 2 x (v - 40h)),
which logs the vector once per CPU and returns with RTE; SYS_SETSINT or 06000310h with function
0 puts that default back. A choice (no permitted document says what the boot ROM leaves in a
vector nobody set): determined by runtime trace, 2026-10-20: a title
unmasks SCU sources through 06000344h (AND FFFF8080h) with no handler set for H-blank-in (42h)
or the sprite draw end (4Dh); parking there stopped it before its first picture.

## BIOS services

Titles call BIOS services through addresses held in work RAM. ST-079B p8 lists the services by
purpose: interrupt routines, the SCU mask, a semaphore, the clock change, priorities, the CD
Multiplayer and memory init. Their addresses are only in ST-162, which is off-limits, so they are
learned by observing titles (CLEAN-ROOM "Observed from titles").

- **The service page.** The page 06000200h-060003FFh, between the master's 128-entry vector
  table and the slave's, holds an `F003` trampoline address in every slot (ROM
  1000h + 2 x slot). A call through any slot traps into Rust, which knows the slot from the PC.
  A slot Peach doesn't know is logged with R4-R7 and returns 0.
- **Known so far** (`bios::service`):

  | Slot | Service | Arguments | Implementation |
  |---|---|---|---|
  | 06000300h | SYS_SETSINT | R4 = interrupt number (100h = slave), R5 = function (0 = default) | as below |
  | 06000340h | set the SCU interrupt mask | R4 = mask | IMS = R4 |
  | 06000344h | change the SCU interrupt mask | R4 = AND mask, R5 = OR mask | IMS = (IMS & R4) | R5 |
  | 06000310h | set a CPU vector's handler | R4 = vector (100h = slave), R5 = handler | written into the vector table; R5 = 0 restores the default, which for an SCU vector (40h-7Fh) with a SYS_SETSINT function is the dispatcher (an observed hypothesis, the ruling 2026-10-28: two titles call SYS_SETSINT(4Bh, f) and then this with (4Bh, 0), and wait for f to clear a flag) |
  | 06000330h | acquire semaphore R4 (an observed hypothesis: ST-079B p8's "Simple semaphoring") | R4 = number | a bit per number shared by both CPUs, all clear at power-on (a choice): a clear bit is set and answers 1, a set one answers 0 (the "C1" reading, the ruling 2026-10-28) |
  | 06000334h | release semaphore R4 | R4 = number | clears the bit, answers 0 |
  | 06000304h | reference interrupt R4's routine (an observed hypothesis: ST-079B p8's "Setting up and referencing the interrupt processing routine") | R4 = interrupt number (100h = slave) | the function SYS_SETSINT set for R4, else the vector table's entry for it (the ruling, 2026-10-28); for an interrupt with no function, its callable stub (`F009` at ROM 3C00h + 2 x (v - 40h)), not the RTE trap the vector holds (the observed contract below) |

  Basis for 06000304h (2026-10-28, PROGRESS "06000304h", value variation at the service boundary):
  One title calls it once (R4 = 41h) and later calls the answer: 0 jumps to 0, 1 faults at 3,
  the function it set (0607122Eh) runs on into its intro. 14 other discs call it with R4 = 4Bh and
  nothing they reach uses the answer.
  **06000314h** (always right after 06000304h, same R4/R5): by the same reading it would reference
  CPU vector R4's handler, but no title separates its answer yet (V0/V1/V2 identical everywhere), so
  it stays logged and answers 0 until one does (2026-10-28).

  Basis for 06000330h/06000334h (2026-10-28, PROGRESS "06000330h", value variation at the service
  boundary only): three titles poll 06000330h until it answers
  non-zero and then call 06000334h with the same R4; with a table they make one acquire per release
  when a clear semaphore answers 1, and two when it answers 0 ("C0"), as predicted. Another title's
  slave waits on something other than this (its master releases 0Ah once and never acquires it).

  Seen, not identified, logged and returning 0:
  - 06000284h (R4 = 200h, R5 = 25F00000h; every IP);
  - 06000320h (R4 = 1; tested as the clock change on 2026-10-20, not supported);
  - 06000280h (2026-10-28, `_reports/peach-0280-result.md`): called once by about 17 discs, with arguments that
    vary widely (VDP1's registers and VRAM in 9). Its answer (1, FFFFFFFFh, R4) changes nothing on its 7 stalled
    callers, and a clock change at the call makes four of them worse with no SSHON after it. It stays unknown and
    answers 0.
  - **The clock change, by shape, has been tested on three slots, 0600026Ch, 06000320h and 06000280h, and none was
    supported** (2026-10-28). **Don't re-test a slot as the clock change by shape alone without
    new evidence** (a title's own behaviour that only a clock change explains: its dot-clock-dependent timing, or
    SSHON after the call as ST-202 §3.0 implies).
  - 0600026Ch: **its return state** (2026-10-28, the ruling; an observed hypothesis,
    mechanism unknown; `bios::service::PRIORITY_CHANGE`, `_reports/peach-026c-return-model.md`): only
    when the caller's most recent service call was 06000340h and R4 equals the IMS that call wrote,
    it returns with IMS as it was before that 06000340h and the caller's SR mask as it was at its most
    recent service call below Fh (each per CPU, each only if saved); otherwise as the caller left it.
    PDZ2 and PDS1 meet it (06000340h(BFFFh) then 0600026Ch(BFFFh)); PDS discs 2 and 4 (R4 FFFFFFFFh) don't.
  - 0600026Ch: **closed 2026-10-28 (three iterations, the bound): it returns normally
    and its result is unused, so Peach's no-op (answers 0) stands.** Callers pass R4 = BFFFh at
    interrupt mask Fh; R5 is 503h (pdz2, PDS1 after their saves), 0/5Ch/1 (Bug Too! at boot), or
    0607EE80h/1 (pdz2/PDS1 with no data track). R0 = 1, FFFFFFFFh or R5 changes nothing in any of
    them (PROGRESS). By ST-079B p8 it reads as the "SCU interrupt routine priority change" (an
    observed hypothesis only). Not a clock change, not an exit on failure (iterations 1, 2).

- **The ROM's pointer page.** Every disc's IP starts with Sega's security code, which calls
  routines inside the BIOS ROM through pointers at 000005E4h, 000005E8h and 000005ECh (the same
  on all six exit discs). Every long in 580h-7FCh points at its own `F006` trap (ROM 3000h on),
  which logs the call and returns 0, so the licence screen is not drawn and the IP goes on. No
  permitted document describes these routines; nothing is copied from a ROM.
- **The dispatcher.** SYS_SETSINT's functions return to PR, as functions do (the PC stream,
  rechecked 2026-10-21: CLEAN-ROOM), so the vector points at Peach's
  dispatcher (`F004` at ROM 2000h + 2 x index; masters 0-7Fh, slaves 80h-FFh).
  - It saves R0-R7, PR, MACH and MACL on the interrupted CPU's stack and calls the function,
    with PR set to the `F005` return trap at 2400h.
  - The return trap restores them and does the RTE.
  - The functions are kept in the save state (MISC).
  - The slave's start uses the function set for 164h when there is one (ST-202 §4.3).
- **The dispatcher's observed contract (what a function may assume)** (the ruling,
  2026-10-28). This is what titles were observed to rely on, not the BIOS's own layout, which no
  allowed document describes:
  - a function is called with PR at the return trap, and R0-R7, PR, MACH and MACL of the
    interrupted code survive it (`tests/roms/disptest`);
  - 06000304h's answer for an interrupt with no function is callable as a function: its `F009`
    stub logs the vector once and returns to PR. So a title that saves "the previous handler" with
    06000304h and sets it back with SYS_SETSINT keeps running. Observed at run time:
    a title reads 06000304h(4Bh), sets the answer back as 4Bh's function, and is then
    called through the dispatcher. Ten census discs re-install the answer for 4Bh the same way.
  - The vector table's own default stays the `F008` RTE trap, which the CPU enters by an exception.
  - Not part of the contract: The Horde's V-blank-in function pops a word at its entry SP that our
    frame doesn't provide (group N, open). A clean stack (F1) and a return word on top (F2) were
    tried and closed (PROGRESS).
- **The first-read fallback** (`bios::FIRST_READ_ENTRY`, COMPAT) would enter the first-read
  program at its load address. It is empty since the ROM's pointer page exists: every exit
  title runs its own IP.

## Backup RAM (BUP)

The BUP library a title calls lives in the BIOS. It is HLE'd at its interface when a title is
observed using it (M8), storing to a file beside Peach's settings, never beside the disc.

No permitted document gives that interface: ST-079B (pdf page 12) points at the Backup Library User's
Manual, a Program Library guide (off-limits). What is observed so far at run time
(2026-10-18), not from disassembly:
- Its main program (loaded at 06060000h) calls through 06000358h with R4 = 060D8000h, R5 =
  060D0000h, R6 = 06001FA4h, then walks a table of longs at R6.
- It then reads the long at 06000354h as a pointer, not a function. ~~With our trampoline
  there (10AAh), the CPU takes an address error ... 10AAh + 1Ch is not long-aligned.~~ **WITHDRAWN 2026-10-28** (rested on a PC/register stream; the narrowing, CLEAN-ROOM "The backup library (BUP)").
  Re-derived 2026-10-28 by method 2 (a data read and the trap reached): a long read of
  06000354h (= 3800h, Peach's table; reading PC 060600DEh as a label) and then the trap at
  table + 1Ch, logged as `BUP entry +1Ch`. Pointed at zeros (the experiment hook
  `PEACH_BIOS_SLOT_06000354`, off by default), it calls the long at offset 1Ch: a function
  table.
- Its arguments to that entry (R4-R7 at the call) are to be recorded when it is answered.

**How it is learned** (2026-10-18; CLEAN-ROOM "Observed from titles"): runtime
traces only, each entry's arguments and what the caller does with the result; no library code
read, no general SDK knowledge. `peach-core/src/bup.rs` is the isolated table. Until an entry is
understood, 06000354h points at Peach's table in ROM (3800h), whose every long points at its own
`F007` trap (3900h + 2n): the call is logged as `BUP entry +<offset>h` with R4-R7 and returns 0.
06000358h (the start call) is still a logged unknown service.

**Where the data lives:** in the backup window (20180000h, the odd bytes), which the frontend
keeps in the shared `internal.bup`. That layout is Peach's own only while no title reads the
window raw. `peach-test --cpu` prints the window's reads and writes; a title seen reading it
directly fixes the layout, observed the same way.

| Title | Backup access | Seen |
|---|---|---|
| Guardian Heroes (USA) | through BUP (06000358h, then the table at 06000354h); no raw access to the window by frame 1800 | 2026-10-18 |

**Entries seen** (each logged with R4-R7; all return 0 until understood):

| Title | Order | Entry | R4 | R5 | R6 | R7 | What the caller did next |
|---|---|---|---|---|---|---|---|
| Guardian Heroes (USA) | 1 | 06000358h (start) | 060D8000h | 060D0000h | 06001FA4h (its table of longs) | 0 | walked the R6 table, then took the table pointer |
| | 2 | +1Ch | 0 | 0601D5F0h | 1 | 06001F50h | called the start again |
| | 3 | 06000358h (start) | 060D8000h | 060D0000h | 06001F30h | 06001F50h | called +14h |
| | 4 | +14h | 0 | 0601D5F0h (same as +1Ch's) | 0601D7BCh | 06001F50h | showed its save-file error: "The game cannot be started with this file. Please clear this file using Sega Saturn's Memory Manager." |

What these entries do is not settled yet. The run says only this much: after +14h returned 0,
the title treated its buffer at R6 (left as it was) as a file it could not use.

**Varying the results** (2026-10-19, the experiment hook `PEACH_BUP_RET_<offset>`, off by
default; `PEACH_BUP_DUMP=1` logs 32 bytes at R5-R7 per call):
- R5 at both calls points at the string `GUARDIAN_HE` (zero-terminated, more names follow it):
  a file name.
- +1Ch returning 1, 2, 80h or FFFFFFFFh changes nothing: the same calls follow and the same
  picture at frame 900.
- +14h returning any of those four values: no error screen. The title starts its slave again
  and goes on to its next screens, every value giving the same pictures. Only zero versus
  non-zero is tested.
- So far a reading, not a fact: +14h reads the named file into R6 and non-zero means it is not
  there. Peach still returns 0 by default until a save is observed and the reading holds.

**A save, observed** (2026-10-20, runtime trace; peach-test `--press` from the title: Start,
Option Mode, Start to leave Options; with +14h answering 1). Leaving Options, GH calls:

| Order | Entry | R4 | R5 | R6 | R7 | Seen at R5/R6 |
|---|---|---|---|---|---|---|
| 1 | +0Ch | 0 | 488h | 06001F90h (stack) | 0602BC3Ch | R5 is a number, not an address |
| 2 | +28h | 06001F64h (stack) | 2 | FFFFFF94h | 0602BC3Ch | |
| 3 | +10h | 0 | 06001F6Ch | 0601D7BCh | 0 | R5: a record, `GUARDIAN_HE` (12 bytes with its zero) at 0, `GUR_HER` at 0Ch, 488h at 1Ch. R6: +14h's buffer, now holding the options |

So +10h takes the same name and the same buffer as +14h, with a size (488h) in its record: it
reads as the write that +14h's read pairs with.

**+0Ch, third title** (2026-10-20, runtime trace; hooks
`PEACH_BUP_FILL_0C=<off>:<long>` and `PEACH_BUP_RET_0C`, off by default; the instruction-trace
hook used then is deleted, 2026-10-28):
- Two calls at boot: (R4 = 2, R5 = 0, R6 = a stack buffer), then (R4 = 0, R5 = 400h, R6 = a
  stack buffer). GH's single call had R4 = 0, R5 = 488h (its file's size). R4 reads as a device
  number, R5 as a size.
- ~~After the first, the caller compares R0 with 1; after the second, with 2.~~ **WITHDRAWN 2026-10-28** (rested on a PC/register stream; the narrowing, CLEAN-ROOM "The backup library (BUP)").
  Re-derived 2026-10-28 by varying +0Ch's result (`PEACH_BUP_RET_0C`, both calls): 1 and
  FFFFFFFFh give the same calls and pictures as 0 to frame 600; **2** gives a different
  picture from frame 420 (3055d73af68c4ef6) and no +1Ch call. Which call's result decides is
  not separated.
- After the second, it reads the long at R6 + 14h, once, and acts on zero or not. Re-derived
  2026-10-28 by method 2: with a marker filled there (5A5A5A5Ah) the only read of the record
  that returns it is a long read of R6 + 14h (reading PC 060227DEh, a label); R6 + 0Ch (7FF0h)
  is not read before the slot is reused. With 0 there (Peach
  leaves the buffer as it was) it draws its save-memory warning ("no room for new records; 16
  blocks needed; press a button to start"). With Fh, 10h or 100h there: no warning, more BUP
  calls (+0Ch, +1Ch), then NOW LOADING. Only zero versus non-zero is seen so far (Fh and 10h
  behave the same).
- Not answered yet: what the other fields are, and the units. The buffer stays untouched until
  that is observed or ruled on.
- +1Ch takes a name as GH's does: R5 = `XMEN_VS_SF`, R6 = 1.

**+0Ch, second title** (2026-10-20, runtime trace;
`peach-test --watch` on its buffer, a global at 0604B048h):
- Calls for devices 0, 1 and 2 (R4), with R5 = 0 or 4FCh; +1Ch per device with a name and
  R6 = 0.
- The only read of the buffer is its long at +14h (0604B05Ch), the same field XvSF tests.
- With 0 there it tries devices 0, 1 and 2 in turn, then draws "Not enough memory. additional
  21 blocks of free memory is required to save a game ... press the Start Button". With 1 or
  100h it stays on device 0 and goes on (fewer BUP calls, no warning).
- So two titles agree that zero at +14h means "not enough". Neither compares it with its need
  here (1 passes PDS's 21 blocks, Fh passes XvSF's 16), so what it holds is not understood
  (see "as built" below: it is left unset).

**+0Ch, first title** (2026-10-20, runtime trace; it calls the table only
when the start call's device halfword is non-zero, so learned with `PEACH_SERVICE_FILL_06000358`):
~~its registers hold its file's size (99Fh, read from 0604A5C0h) and then that plus 32 (9BFh)~~
**WITHDRAWN 2026-10-28** (rested on a PC/register stream; the narrowing, CLEAN-ROOM "The backup library (BUP)"). Re-derived 2026-10-28 by method 2 (trap arguments, one labelled data read, value
variation): +0Ch is called with R5 = 99Fh (its file's size), Daytona reads the long at R6 + 0Ch
once (reading PC 0601E428h), and the long there must be at least R5 + 32 = 9BFh, unsigned. By value variation: 9BEh gives its
warning, 9BFh lets it write its file, and 80000000h and FFFFFFFFh also let it write (a signed
bound would refuse them; rechecked 2026-10-21, and again 2026-10-28 with the committed hooks
only: `PEACH_SERVICE_FILL_06000358=r6+0:2:1`, `PEACH_BUP_FILL_0C=0C:<value>`; 9BEh warns and
reads `DAYTONA__00` only, 9BFh, 80000000h and FFFFFFFFh go on to +28h and +10h). So R6 + 0Ch is the device's free space in bytes, and the "+ 32" is
Technical Bulletin #9's (a file's size in blocks is (bytes + 32) / 64, rounded up).

**+0Ch, as built** (`bup.rs`, 2026-10-20): for device 0 (the internal RAM) Peach
writes the store's free bytes under its own layout at R6 + 0Ch (7FF0h in an empty store) and
answers 0. Devices 1 and 2 answer 0 and nothing is written. The record's fields, set or not:

| Field | Set | Why | Read by |
|---|---|---|---|
| R6 + 0Ch, long | free bytes | understood: Daytona's compare with size + 32 | Daytona USA |
| R6 + 14h, long | **free blocks (TB#9: free bytes / 64; 1FFh empty)**, from 2026-10-28 | a CHOICE, not an observation: read once and acted on as zero / non-zero only (method 2, 2026-10-28); at pdz2's save point 1 to FFFFFFFFh behave alike | XvSF, PDS, pdz2 |
| R6 + 10h, long | **free blocks, the same as + 14h**, from 2026-10-29 | a CHOICE: Toshinden Remix reads it once (a marker read) and warns "an additional one block of free memory is required" below 2; 2 and up pass (value variation); the unit is not observed | Toshinden Remix, Bug! |
| R6 + 1Ch, halfword | not ours | Daytona's own device index, written by Daytona | Daytona USA |

Measured before landing: with only R6 + 0Ch set, every title probe is unchanged (pdz2 19, pds1
4, xvsf 4, daytona 3 screens; GH 219, frame 9000 still 3758ef1979fd3e3d).

**The start call (06000358h)'s halfwords at R6 + 4n** (device n): **device 0's is set to 1**
(`bup::DEVICE_PRESENT`, 2026-10-29), "device 0 present", the internal backup RAM; devices 1 and 2
are left as they were. Guardian Heroes and High Velocity (n = 0, 1) and Daytona USA (n = 0-2) read
them (markers, method 2) and act only on zero or non-zero; 1, FFFFh and 8000h behave alike, so **the
value 1 is a CHOICE**. With it, Daytona finds room and writes `DAYTONA__00`
instead of warning, and Christmas NiGHTS opens its backup path (`_reports/peach-savemem-result.md`;
12 other discs unchanged). `buptest` (MIT) checks it.

**The pair, as built** (`bup.rs`, 2026-10-20): +10h writes the named file (the record's name,
its size at 1Ch, the data at R6) and +14h reads it into R6; both answer 0, and +14h answers 1
for a file that isn't there (a model: GH tests only zero). The files live in the backup
window's data bytes in Peach's own layout (`bup::MAGIC`), so the frontend's `internal.bup`
carries them. The other entries still log and answer 0.

**Verified at run time, no experiment hooks** (2026-10-20):
1. A blank RAM: +14h answers 1, there is no error screen, and the title shows at frame 8745
   (3758ef1979fd3e3d, the reviewed contact sheet's picture).
2. From the title: Option Mode, DIP Switch, LEVEL NORMAL to HARD, then out of DIP Switch and
   Options. GH calls +0Ch, +28h, then +10h, writing `GUARDIAN_HE` (488h bytes; its byte 8 is
   now 02, 01 before).
3. A new boot with that RAM: +14h answers 0 with the file, there is no error screen, the title
   is the same picture, and DIP Switch shows LEVEL HARD.
