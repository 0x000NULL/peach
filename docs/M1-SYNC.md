# M1 note: keeping the two SH-2s (and everything else) in step

For review before any slice is tuned (2026-10-18). Constants and register facts come
from the manuals recorded in CLEAN-ROOM; this note is about the scheduling design only.

## The problem

The master and slave SH-2 share work RAM, the A-bus, the B-bus and the SCU. They talk through
shared memory read **cache-through** (2xxxxxxxh), through each other's FRT input capture
(a write to MINIT or SINIT), and through the SCU's interrupts. Games poll: one CPU spins on a
word until the other writes it. Running each CPU for long stretches is fast but reorders those
accesses; running them instruction by instruction in time order is exact but slow. The same
holds for the SCU DMA, the VDPs, the SMPC and (from M5) the 68000.

## One clock

Everything is timed in **master clock cycles** (the SH-2 clock: 28.6364 MHz in the 352 modes,
26.8466 MHz in 320, NTSC; the SMPC's clock change switches it). Each CPU keeps its own local
cycle count. Devices (VDP2 line timing, VBlank/HBlank, SCU timers, DMA, SMPC command completion,
DIVU completion inside each CPU) are **events** on one queue in the same unit.

## Two schedules, one result

1. **Reference (`PEACH_SYNC=exact`)**: always step the processor whose local time is lowest,
   one instruction at a time; before any shared access, run the event queue up to the accessor's
   time. Accesses then happen in true cycle order (to the precision of our instruction timings).
   Slow; it is the yardstick, run in CI over our programs.
2. **Slices (the default)**: the master runs up to `t + S`, then the slave runs up to `t + S`,
   then due events run; repeat. Within a slice a CPU may see the other's writes up to S cycles
   early or late. Two rules bound the damage:
   - **Device accesses sync.** A CPU touching a device register (SCU, SMPC, VDP1/2, SCSP, CD
     block, MINIT/SINIT) first brings the event queue up to its own local time, so devices never
     run behind the CPU that observes them.
   - **Cutting a slice short.** A CPU ends its slice early at a sync point: a write to MINIT/SINIT,
     SMPC COMREG, an SCU DMA start, SLEEP, or a read of the same cache-through word it read last
     time with nothing else executed between (a spin-wait). The other CPU then catches up to it
     before it continues. This is what makes polling loops converge in a bounded number of
     slices instead of one slice per poll.
   - When the slave is off (SSHOFF) it costs nothing; when it is in SLEEP it is skipped until an
     interrupt.

**The gate for any slice setting:** for every own test program and every pinned title
checkpoint, the frame hashes (and our programs' TTY text) under slices equal those under the
reference schedule. CI runs the reference schedule over our programs. A slice length or
cut-short rule is only adopted with that table green and its speed measured in PROGRESS. Starting
value: S = 64 cycles (about 2.2 us), to be measured, not assumed.

## Interrupts and the FRT capture

- Interrupt lines are levels set by events at their time. A CPU samples them between
  instructions (respecting the manual's interrupt-disabled instructions). In slice mode an
  interrupt raised by an event at time e is taken by a CPU at its first instruction boundary at
  or after e that it reaches; a CPU already past e (the slave, in the master's slice) takes it at
  its next boundary. That lateness is bounded by S and covered by the hash gate above.
- A MINIT/SINIT write stamps the writer's local time. The receiver latches its FRC at that time
  (computed from its local time and FRC state, so the captured value is exact even when it is
  behind or ahead), sets ICF, and raises its interrupt if enabled.

## The other clocked agents (review, 2026-10-18)

The same two schedules and the same equality gate cover every agent:
- **The 68000 (SCSP side, M5)** is a **third CPU** in both schedules: in the reference it is
  stepped when its local time is lowest, like the SH-2s; in slices it runs its slice after the
  slave. Its accesses to sound RAM and SCSP registers are private to the sound side; an SH-2
  access to sound RAM or the SCSP brings the 68000 up to the SH-2's time first (rule (a)).
- **The SCU DSP (M2)** is a **slaved agent**: it has no observable timing of its own except its
  end flag, DMA and interrupt, so it runs inside the event queue, caught up to the accessor's
  time whenever an SH-2 touches the SCU (rule (a)) and at each slice boundary.
- **The CD block HLE (M1 read path, M4 in full)** is **event-driven**: its periodic status
  report, seek and sector-arrival timings are events on the queue; an SH-2 access to its
  registers catches it up first (rule (a)). It never runs on host time.
- **VDP1 and VDP2 worker threads (M2/M3)** only ever compute what the emulated timeline already
  decided: their work is handed over at emulated times and joined before anything that can
  observe it (a CPU framebuffer access, a VDP status read, the frame's end). Their results never
  depend on how fast a host thread runs.

## Invariants, each with a test

1. **The spin-wait rule only ends a slice early. It never changes what a CPU sees**: the read
   returns what memory holds at that point in the schedule either way; the rule only moves the
   slice boundary. Test (`peach-core` dual-CPU tests and our `spin` program): the master spins on
   a cache-through word that the slave writes after a delay, under both schedules; the final
   state (both CPUs' registers, the TTY, the iteration count recorded by each CPU) is identical
   between the two, and identical with the rule disabled.
2. **Determinism.** Slice boundaries depend only on emulated time and these rules, never on host
   time or thread scheduling (the VDP workers included). Test: the same program run twice under
   each schedule gives an identical trace hash (every instruction's PC and cycle, both CPUs, plus
   every event's time), asserted in CI.
3. **The gate is not homebrew-only.** At M1/M2 the reference schedule is run locally against at
   least one checkpoint of two titles: Virtua Fighter 2 (dual CPU) and Daytona USA (the CD path),
   frame hash and RAM hash equal to the slice schedule's; the result goes in PROGRESS.

## As built at M1 (supersedes the spin-wait cut above)

The cut-short heuristic was replaced by a stricter rule that makes slices give the reference
schedule's results by construction, not just within the hash gate:
- **Shared accesses wait for the other CPU.** While the other CPU is behind, an instruction that
  would touch a shared address is not run: the step returns `Yield`, the other CPU is caught up
  to this one's time, and the instruction runs then. Shared (`sh2::exec::shared`): the
  cache-through area (shared RAM, MINIT/SINIT, the SMPC, the SCU), the same devices through the
  cached area (anything but the BIOS ROM and the two work RAMs), and the CPU's own FRT
  registers (the other CPU sets ICF and ICR). A delayed branch is judged by its slot.
- **A yielded step has no effect.** The decision is made on a side-effect-free peek of the
  opcode, before the fetch charges wait states or fills the cache.
- **Capture interrupts.** A CPU with ICIE on yields before every instruction while the other is
  behind, so it takes a capture interrupt at the same boundary as the reference. That is lockstep
  for such a CPU; the slave usually runs behind and pays nothing. Measured cost at M2 with titles.
- **Slices end at the next device event** (the SMPC's command end for now), and events run with
  `now` = the lowest running CPU's time; a CPU's FRT/WDT already counted past that is left alone.
- **Not ordered:** writes to work RAM through the *cached* area. Programs share through the
  cache-through area (ST-202 p10); a title that does not goes in COMPAT with the evidence.
- A sleeping CPU's clock at a frame boundary may differ by a few cycles between schedules (it is
  advanced to the slice end); nothing it can observe differs, and it reconverges at its wake-up.

Tests (`peach-test/tests/boot.rs`): `dualcpu` (the slave started through SSHON, SINIT capture
polled, the spin test) gives the same TTY text (with the master's spin count), shared words,
registers and PCs under the reference and slices of 16, 64 and 1000 cycles; each schedule run
twice gives the same trace hash. The first version (yield after the fetch, FRT reads not
shared) failed this test (spins E3 vs F3), which is what the test is for.

### The SCU and the screen timing join (2026-10-18)

The screen timing (H-blank-in of each line, the start of each line with V-blank-in/out),
Timer 1, SCU DMA ends and the SMPC's command end are events on the same clock; a slice ends at
the next one, and they fire when every running CPU has reached them, as before. The DSP is
slaved: it is run up to the accessor's time when an SH-2 touches its ports, and up to `now` at
every event check. The master's IRL is refreshed from the SCU after every event check, and
taking an SCU interrupt clears its status at once. `scutest` gives the same registers and
frame count under both schedules (`boot.rs`).

### As built: the sound side (2026-10-18; review: "an equivalent simplification")

The 68000 is not stepped as a third CPU instruction by instruction. The sound side (the 68000
and the SCSP) advances in **whole samples at sample events** on the SH-2 timeline. Sample n ends
at `base + n × clock / 44100`, rebased at a clock change. At each one, the 68000 runs its
256 clocks (11.2896 MHz / 44.1 kHz), then the SCSP computes the sample. This is equivalent to
the third-CPU plan because the sound side touches nothing of the main side except through:
- **SH-2 accesses** to 25A00000h-25BFFFFFh. These are shared (area 0 devices), so every SH-2
  access waits until the other CPU has caught up. Both schedules then order them identically
  against the sample events, which fire when both CPUs have reached them.
- **The sound request** to the SCU (the rising edge of MCIPD & MCIEB). It is raised during an
  event check: after a sample event (stamped with the sample's time), or after the SH-2 step that
  wrote MCIEB/MCIPD.

Test: `peach-test/tests/sound.rs`. sndtest's nine sound requests, its TTY text and its whole
audio stream (466,000+ samples) are identical under the reference schedule and slices of 64.

## What is deliberately not done at M1

- No run-ahead with checkpoints and rollback (Starfruit's RSP phase A). Only if M6 measures that
  slices cost too much.
- No per-title slice lengths. If a title needs one, COMPAT gets the evidence first.
- The SCU DSP joined at M2 and the sound side at M5 (pulled forward), under the same two rules
  (see the "As built" notes above).

## Cost estimate, to be checked at M1's first speed number

Two SH-2s at 28.6 MHz with an average CPI near 1.2 are about 48 M instructions a second of real
time. Mango's and Starfruit's interpreters run 100-300 M simple instructions a second on the development PC, so
the CPUs alone should fit with room for VDP work; the slice overhead (a loop exit and an event check
every 64 cycles: ~450 k a second a CPU) is small. M1 reports MIPS for one CPU alone, then both under
slices and under the reference schedule.
