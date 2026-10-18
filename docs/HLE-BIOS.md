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
   first symbol wins). Peach plays the disc in its own region; the area check is not made.
6. Enter the IP at 06002100h, after the 256-byte system ID.

**Not done:** the security code check and the ring (the CD block HLE answers "authenticated"),
the boot animation, the BIOS's checksum of itself, its CD player and its memory manager. Our test
discs carry our own IP code at 100h, never Sega's security code bytes.

## The slave's start (SSHON)

When the SMPC's SSHON completes (its documented duration after the write to COMREG), the slave
powers on at that emulated time and traps to 01h in the ROM. The HLE sets VBR 06000400h, SP =
STACK-S or 06001000h, the FRT input capture on (TIER 81h, vector 64h, level 1, IPRB 0100h),
SR = 0, and enters the address the master stored in the slave's vector 64h (ST-202 p8). It is
entered directly rather than through an interrupt (CLEAN-ROOM "Choices on ambiguities").

## Unhandled exceptions (trap 02h)

The CPU's stacked PC and SR are logged (`cpu N: unhandled exception, return PC ..., SR ...`) and
the CPU parks. A title that reaches this is a bug in Peach, never a reason to load a dump.

## BIOS services

Titles call BIOS services through a table of addresses in low work RAM. The addresses are not in
any permitted document (they are in ST-162, which is off-limits). They are learned by observing
what titles call, each one recorded in CLEAN-ROOM as "observed from <title>", and implemented as
`F0nn` traps behind table entries Peach writes. None exist yet; the first come with the exit
titles at M2-M4.

## Backup RAM (BUP)

The BUP library a title calls lives in the BIOS. It is HLE'd at its interface when a title is
observed using it (M8), storing to a file beside Peach's settings, never beside the disc.
