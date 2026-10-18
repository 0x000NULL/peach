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

## What is deliberately not done at M1

- No run-ahead with checkpoints and rollback (Starfruit's RSP phase A). Only if M6 measures that
  slices cost too much.
- No per-title slice lengths. If a title needs one, COMPAT gets the evidence first.
- The 68000 and SCU DSP join the same queue at M5 and M2, under the same two rules.

## Cost estimate, to be checked at M1's first speed number

Two SH-2s at 28.6 MHz with an average CPI near 1.2 are about 48 M instructions a second of real
time. Mango's and Starfruit's interpreters run 100-300 M simple instructions a second on the development PC, so
the CPUs alone should fit with room for VDP work; the slice overhead (a loop exit and an event check
every 64 cycles: ~450 k a second a CPU) is small. M1 reports MIPS for one CPU alone, then both under
slices and under the reference schedule.
