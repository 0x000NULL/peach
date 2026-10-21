# The SCSP and the 68000 (M5, pulled forward 2026-10-18)

Source: the SCSP User's Manual ST-077 (R2, 1994-05-25; CLEAN-ROOM "Reference documents") and
the SMPC User's Manual ST-169 for SNDON/SNDOFF. Nothing else: every SCSP, YMF292 and AICA
emulator and every note derived from one is off-limits (CONTRIBUTING.md). Where ST-077 gives no
number, the arithmetic below is **ours**. It is written down here so it can be checked by ear
(the listening pass) and against titles at M5, and changed without archaeology.

## What runs

- `peach-core/src/scsp/`: `mod.rs` is the register file, the sound stack, the mixer, timers,
  interrupts and DMA. `slot.rs` is one slot. `tables.rs` holds the curves, computed in integers.
- `peach-core/src/sound.rs`: the sound side (the SCSP, 512 KB of sound RAM and the 68000, Plum's
  copy), stepped one sample at a time.
- `peach-core/src/lib.rs`: the sample events. Sample n ends at `base + n × clock / 44100` on the
  SH-2 timeline. SNDON/SNDOFF and `drain_audio()` are there too.

The output is 44.1 kHz stereo 16-bit, as the DAC gets it (Figure 4.57). `Saturn::drain_audio`
hands it to the host, and `peach-test --wav` writes it out.

## The 68000's place in time

The 68000 runs at 11.2896 MHz (Table 2.1), which is exactly 256 clocks per 44.1 kHz sample. The
sound side advances in whole samples. At each sample event, the 68000 runs its 256 clocks (it may
overrun into the next sample by the length of one instruction), then the SCSP computes the
sample. SH-2 accesses to 25A00000h-25BFFFFFh land between samples. They are "shared" accesses
(`sh2::exec::shared`), so both schedules order them identically. The SCSP's interrupt to the SCU
(the sound request, SCU vector 46h) is raised on the rising edge of `MCIPD & MCIEB`. It is
checked at every event check. See `docs/M1-SYNC.md` "As built: the sound side".

The 68000's bus has no wait states yet. ST-077 §3.2 gives the SCSP's memory priorities (slots
and DSP first, then refresh, DMA, the main CPU, and the sound CPU last), but not the cycles a
sound-CPU access loses. That is measured against titles at M5.

The 68000 map follows Figs 4.1 and 4.58: RAM at 000000h-07FFFFh, mirrored to 0FFFFFh, and the
registers at 100000h with a 4 KB mirror. The whole map repeats every 2 MB (our choice). The
interrupts are auto-vectored (Table 2.1, "Interrupt signal level 1~7 interrupt by auto vector").

## A slot, one sample (Figs 4.18, 4.19, 4.28)

1. **LFO** (Figure 4.52, Tables 4.21-4.24). An 8-bit phase steps once every `lfo_period(LFOF)`
   samples. That is 256 steps a cycle, at Table 4.21's frequency rounded to whole samples (1
   sample at 172.3 Hz, 1013 samples at 0.17 Hz). LFORE holds the phase at 0.
   - ALFO (0-255): saw = phase; square = 0 then 255; triangle up then down; noise.
   - PLFO (signed): saw = phase as signed; square = +7Fh then -80h; triangle 0 → +7F → -80 → 0;
     noise.
   - The noise for both is one shared generator, a 32-bit xorshift stepped once per slot (ours;
     ST-077 says only "white noise").
2. **Phase** (pp.73-75). The step is `(1024 + FNS) / 1024 × 2^OCT` samples per sample (OCT is
   -8..7), kept as Q18. PLFO multiplies it by `2^(PLFO/128 × D/1200)`, where D is Table 4.24's
   displacement for PLFOS (7, 13.5, 27, 55, 112, 230 or 494 cents). The factors are a Q16 table
   built in integers.
3. **Modulation** (pp.54-71). X and Y are read from the sound stack (below) and averaged,
   `(X + Y) / 2`. For MDL 5-F the address shift is `ZD × 2^MDL / 32768` samples (Table 4.17's
   "address max shift" at full scale), with fraction bits kept. MDL 0-4 gives no shift. **The
   clip (ours):** ST-077 says shifts past 1K words "return to 0" and that "the valid address bits
   available for shift was 10". We read that as the shift wrapping into ±1024 samples (11 bits
   signed). This only matters at MDL B and up.
4. **The wave read.** The data is the 16-bit word at `SA + 2n`, or the 8-bit sample at `SA + n`
   shifted up 8 bits. SBCTL then inverts the non-sign bits (bit 0) and/or the sign (bit 1)
   (Table 4.11). The value is linearly interpolated between samples n and n+1 by the phase
   fraction ("primary interpolation", Table 2.2), whatever the direction of play. SSCTL 1 takes
   the noise instead, and SSCTL 2 takes zero (Table 4.12).
5. **The EG** (pp.40-45), described below, then **the level**. The attenuation is
   `TL×4 + EG + ALFO×2^ALFOS/128`, in units of 1/64 octave (0.09375 dB). TL's bit 4 = 6 dB =
   64 units (Table 4.18), EG 3FFh = 96 dB, and ALFOS 7 at full scale = 24 dB (Table 4.24). The
   gain is `2^(-att/64)`, from a 64-entry mantissa table and a shift. SDIR outputs the data
   untouched (p.72).
6. **The address pointer and loops** (Table 4.14, Figs 4.10, 4.11). The pointer moves after the
   read.
   - *Off*: the slot stops when it reaches LEA. "Sound memory access will end" (p.38), so we turn
     the EG off.
   - *Normal*: at LEA it jumps back by `LEA - LSA`.
   - *Reverse*: the first time it reaches LSA it jumps to LEA and plays backwards, wrapping from
     LSA to LEA.
   - *Alternative*: it plays forwards to LEA, backwards to LSA, and so on.
   - A loop shorter than one sample counts as one.

## The EG (ours where noted)

The level is 10 bits plus 16 fraction bits, from 0 (loudest) to 3FFh (silent).
- **Effective rate (ours).** `e = min(63, 2R + ks)` for R = AR/D1R/D2R/RR (1-31). R = 0 holds the
  level. KRS = Fh means no key scaling (p.43). Otherwise `ks = clamp(KRS + OCT, 0, 15)`, our
  reading of "00H minimum, 0EH maximum scaling".
- **Rate law (ours).** Each sample adds `(4 + e mod 4) << (e/4 + 2)` in 1/65536 units. That
  doubles every 4 steps of e. A full 3FFh sweep takes about 47 s at e = 4, 1.7 ms at e = 63, and
  85 samples for RR 31.
- **Attack (ours).** The level falls at the rate law × (level/64 + 1). That is fast at first and
  slower near the top, the usual shape of an attack heard as linear in loudness. AR 31 is
  instant. Decay 1 starts when the level reaches 0.
- **EGHOLD.** The level is held at 0 for as long as the attack would have taken (p.41).
- **LPSLNK** (Figs 4.15-4.17). Decay 1 starts when the read pointer first reaches the loop
  start, at whatever level the attack has reached.
- **Decay 1 to decay 2** when the level's top 5 bits **equal** DL (p.43, "match"). A level
  already past DL stays in decay 1, as Figure 4.17 shows.
- **Release** from the level reached. At 3FFh the slot is off: it no longer reads memory (p.21)
  and outputs 0.
- **KEY_ON** (Figure 4.8): KYONEX = 1 applies every slot's KYONB through the slot's KEYON
  TRIGGER, a latch. KYONB 1 keys the slot on only when its trigger is off. A second write with
  KYONB still 1 is "Ignore", even after a loop-off one-shot ended by itself. KYONB 0 keys it off
  only when its trigger is on (otherwise "No Meaning"). KEY_ON starts at SA, with the EG at 3FFh
  in attack.

## The sound stack (pp.46, 56-65)

The stack is 64 words: two generations of the 32 slot outputs. Slot C at global slot-time
`g = 32 × sample + C` reads entry `(g + MDXSL) & 63` and `(g + MDYSL) & 63`. Its own output
lands in entry `g & 63` five slot-times later, unless STWINH is set. Five comes from
equation 4.1's "≥ 5" and the lag in Figure 4.31. This reproduces every example on pp.60-64:
- self-feedback 20h = the previous sample, 00h = the one before that;
- slot 2 ← slot 1: 1Fh = latest, 3Fh = past;
- slot 2 ← slot 0: 1Eh/3Eh;
- "J ≥ 28" falls back a generation.

`scsp::tests::sound_stack_generations` checks it. The stack is CPU-readable and writable at
100600h-10067Fh.

## Mixing (pp.80-88, Figure 4.56; our arithmetic)

The accumulators are 32-bit; the final output clips to 16 bits. In order:
- **Direct.** The slot output is shifted right by `7 - DISDL` (6 dB steps, Table 4.27; 0 = not
  sent), then panned by DIPAN (Table 4.28): 3 dB (32 units) a step on one side. 0Fh and 1Fh
  silence that side. Bit 4 = 0 attenuates the left, moving the sound right.
- **To the DSP.** `MIXS[ISEL] += (out << 4) >> (7 - IMXL)` (Table 4.26), 20 bits with no
  overflow protection (p.85). The sums are stored in the MIXS words (100E80h after MEMS at
  100E00h, Figure 4.7; two words an
  entry: bits 3-0, then 19-4).
- **Effects.** EFREG 0-15 at EFSDL/EFPAN from slots 0-15's last word (Table 4.31), shifted and
  panned like the direct path. EXTS0/1 (slots 16-17's EFSDL/EFPAN, Table 4.31) are the external
  digital audio input (Table 2.3, Fig 4.56). On the Saturn that is the CD block's CD-DA (TB#2;
  docs/CD-BLOCK.md "CD-DA"), one frame a sample. Choice: EXTS0 is the left channel and EXTS1 the
  right, which the manual doesn't say; a title's hard-left EXTS0 and hard-right EXTS1
  pans fit it. Test: `exts_mixes_through_slots_16_and_17`.
- **MVOL (ours).** ST-077 gives no curve. We use 3 dB a step down from 15 (0 dB), and 0 mutes.
  It is applied to the sum, which is then clipped to 16 bits.

## Timers, interrupts, DMA, MIDI

- **Timers A/B/C** (pp.92-94). They are 8-bit up-counters. One count happens every
  `2^xCTL` samples of a prescaler shared by all three: the sample count (ours; the manual
  doesn't say whether writing a timer resets its prescaler). Writing TIMx sets the count. The
  interrupt fires when it reaches FFh: `(255 - TIMx) × period`, Table 4.37.
- **Interrupts** (pp.95-100, Figs 4.63-4.65).
  - SCIPD and MCIPD see every source, whatever the enables.
  - Writing bit 5 of either raises the CPU interrupt there.
  - SCIRE/MCIRE clear their bits.
  - The 68000's level is the highest SCILV code (bit 0/1/2 from SCILV0/1/2) among its pending,
    enabled sources. Sources 7-10 share column 7.
  - The per-sample interrupt (bit 10) fires every sample.
  - Write-only registers read 0 (p.35).
- **DMA** (pp.101-102). DTLG words between sound memory at DMEA and the registers at DRGA; DDIR
  sets the direction and DGATE writes zeros. It is done at once when DEXE is written, then DEXE
  clears and the end interrupt (bit 4) fires (our timing). The DMA's own registers are skipped as
  targets ("absolutely prohibited").
- **MIDI.** No port. MIEMP and MOEMP read 1. Writing MOBUF "sends" at the next sample, which
  raises the MIDI-out interrupt.

## Not modelled (COMPAT "Known limits of the sound side")

- **The DSP's execution.** ST-077 Figure 5.1 names the 64-bit microword's fields but not their
  bit positions. MPRO, COEF, MADRS, TEMP, MEMS, MIXS and EFREG are stored and CPU-visible, and
  nothing executes, so titles play dry (2026-10-18). At M5 the layout may be
  inferred by observing titles under Mango's rule. The title's sound driver is never
  disassembled.
- The memory-cycle waits (§3.2), CA's exact timing, and the version number (VER reads 0).

## sndtest and the listening pass

`tests/roms/sndtest` is MIT, with the SH-2 side in C and the 68000 side in `snd/`, built by the
image's m68k cross gcc (`scripts/rom-compile.sh`). The SH-2 clears sound RAM, copies in the
68000 image, writes a 1024-sample sine (an integer "magic circle"), a 256-sample 8-bit triangle
and a 64-sample ramp, then turns the sound CPU on with SNDON. The 68000 checks the DMA both ways
(without the gate; DGATE is covered by the unit test `dma_both_ways_and_gate`), its interrupt,
the per-sample interrupt and timer A (level 5, one tick every
0.1 s). It then plays nine sections, each announced to the SH-2 by a sound request:
1. a 440 Hz sine, centred;
2. the same sine left only, then right only;
3. the 8-bit triangle at 220 Hz;
4. a 689 Hz ramp in the normal, reverse and alternative loops (the last at half pitch);
5. an EG note: slow attack, decay 1 to DL 08h, decay 2, release;
6. FM, MDL 9 then A then B;
7. vibrato (±112 cents at 6.15 Hz), then tremolo (12 dB);
8. a decaying noise burst;
9. silence.

`peach-test/tests/sound.rs` checks the program's PASS and that both schedules give the same text
and the same audio, sample for sample. It measures 440 Hz and 220 Hz within 2%, the pan's
silent sides, FM adding partials, and the silence at the end.

**Audio golden.** The xxh3 of the PCM (`peach_test::pcm_hash`, every sample from power-on until
12 frames after PASS) is pinned in `sound.rs` only after the FLAC has been heard. Pinned:
sndtest `5bd768b54d1c9f85` and sndtest2 `1298511ca9407b21`, approved 2026-10-21 ("the
sound is fine", with GH's and Daytona's CD-DA). sndtest's first golden, `0a2ec8d0349aaa03`
(2026-10-18, "Sound is good"), moved with the timer fix (p.94) and the 16-bit download (p.19). FLACs follow
Mango's form: `peach-test --wav` at 640 frames, encoded with ffmpeg (`-c:a flac`) into
`fruit-basket\_listen\peach\` with a README. They are never committed.

## The ST-077 audit (M5, 2026-10-20)

Every register field and behaviour in ST-077 was checked against the model, from the manual
alone (garbled tables read from the PDF's rendered pages). Fields not listed here match the
manual, or are "ours" where the manual gives no number (above).
- **Fixed:**
  - MIXS was written into the MEMS words (100E00h). It is at 100E80h (Figure 4.7). Test:
    `mixs_is_at_e80h`.
  - KYONEX re-keyed a slot whose trigger was still on: a one-shot that ended by itself restarted
    at any other voice's KEY_ON. It is now Fig 4.8's latch. Test: `key_on_is_a_latch`.
- **Open, waiting on the next sndtest FLAC (they move its timing, so its audio golden):**
  - **Timers.** p.94 says "Counting begins immediately after the settings are set" and makes
    FEh's shortest interrupt one full count. The shared prescaler can fire one sample after the
    write. Each timer's prescaler will start at its TIMx write.
  - **sndtest's SH-2 side.** It copies the 68000 image in bytes, where p.19 says the main CPU
    "cannot access in units of 8 bits". It never sets MEM4MB before downloading (p.5). Both will
    be fixed in the program. Peach accepts both today.
- **Ambiguous in the manual, our reading kept:**
  - p.58's condition 2 vs p.46 and Table 4.16 on the stack's generations: Table 4.16 is followed.
  - Table 4.37's 00h time (256 counts) vs the equation's 255: the equation is followed.
  - MCIEB "(R)" vs Fig 4.63's "W": it reads back.
  - The FM shift clip.
  - KRS's scale.
  - The PLFO sign.
  - The memory mirrors.
- **Not modelled:** MEM4MB's 1 Mbit map, VER (reads 0), the DMA's duration, the memory-cycle
  waits, and the DSP. (EXTS: built since, the CD-DA path.)
- **Untested, for the second program (`sndtest2`):** KYONEX across slots; timers B and C and the
  shared SCILV column; CA/MSLC; MIXS read-back and EFREG through EFSDL/EFPAN; MVOL below 15; KRS,
  EGHOLD, LPSLNK and a measured EG timeline; every LFO wave, LFORE and depth; FM with MDXSL ≠
  MDYSL, self-feedback, STWINH and the clip; SBCTL and SSCTL 2; SOUS from the CPUs; DMA into slot
  registers; DGATE from the 68000; write-only registers reading 0; MOBUF's interrupt.

## The DSP: groundwork and the titles' use (M5, 2026-10-20)

The DSP still doesn't execute (above). Two pieces of groundwork are built:
- **Its words keep only the bits Figs 4.5 and 4.7 give them.** COEF[12:0] sits in bits 15-3. The
  low words of TEMP and MEMS hold bits 7-0, and MIXS's low word bits 3-0. EXTS's words at
  100EE0h-100EE3h "cannot be accessed" (p.107). Test: `dsp_words_keep_their_bits`.
- **A runtime trace, `peach-test --cpu`'s "scsp dsp" line,** at the end of the run:
  - the effect outputs sent (EFSDL above 0 on slots 0-15);
  - RBL and RBP;
  - the slots feeding the input mixer (`*` marks one with DISDL 0, heard only through the DSP);
  - whether the program, coefficient and address words were written. Only whether: their
    contents are the title's DSP program, which is not read without a ruling.

Observed (the Linux box, at each probe's end):

| Run | EFSDL (slot:level) | RBL / RBP | Into MIXS (slot>MIXS:IMXL) | Program |
|---|---|---|---|---|
| GH, 9000 frames (title) | none | 2 / 13h | none | written |
| GH, gh-play to 14000 (stage 1) | 0:7 1:7 | 2 / 13h | 0>0:4 8>1:4 11>0:4 16>1:2 17>1:2 23>1:2 25>0:4 | written |
| Daytona, 3600 frames, Start at 700 | 0:2 1:2 4:6 5:2 6:3 | 2 / 38h | none | written |
| RS, 2400 frames (title) | 0:7 1:7 | 1 / 06h | none | written |
| PDZ2, XvSF, PDS, VF2, 3600 frames | none | 0 / 00h | none | empty |

None of GH's DSP-bound voices is DSP-only (no `*`). They all keep their direct output, so GH
plays dry and complete. Its effects (on EFREG 0 and 1, at full level) are what's missing.
