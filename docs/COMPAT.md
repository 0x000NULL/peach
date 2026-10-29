# Compatibility

Every test program and title, with its result. Goldens are pinned only after a reviewer
reviews a contact sheet; PNGs from commercial discs are never committed.

## Our own test programs (`tests/roms`, MIT)

| Program | Disc | Result | Gate |
|---|---|---|---|
| hello | hello.cue (our IP.BIN, `HELLO.BIN` as the first-read file at 06004000h) | Header and area codes read back, also through a CHD and an `.m3u` (M0). Boots through the HLE BIOS, reaches main, writes its TTY, the main loop beats (M1) | `own_roms.rs`, `boot.rs` |
| cputest | cputest.cue | PASS under both schedules: the manual's worked examples, DIV1, multiply/MAC, TAS, the slot PC-relative rule, DIVU, FRT, the cache (fill, stale, purge, write-through, two-way RAM), TRAPA/illegal/address-error exceptions | `boot.rs` |
| scutest | scutest.cue | PASS under both schedules: TVSTAT V-blank, 263 H-blank-ins a field, V-blank-in at line 224, taking an interrupt clears IST, Timer 0 at its line, Timer 1 on the Timer 0 line / every line / never when too long, DMA levels 0-2 (GO, B-bus, write add 32, indirect, update bits, V-blank-in start), DMA-illegal, the SMPC interrupt | `boot.rs` |
| dsptest | dsptest.cue | PASS: a DSP program loaded through PPAF/PPD sums work RAM it fetched by DMA in an LPS loop and writes the sum back by DMA; ENDI's status, E cleared on read, PDA/PDD read-back | `boot.rs` |
| disptest | disptest.cue | PASS under both schedules: the dispatcher's observed contract (HLE-BIOS.md): a SYS_SETSINT function in C returns by RTS with the interrupted R0-R7, PR, MACH and MACL kept; 06000304h's answer for V-blank-out (no function) set back with SYS_SETSINT runs as a function. It fails (an address error) on the RTE-trap answer it replaces | `boot.rs` |
| paltest | paltest.cue | PASS under both schedules (its disc lists area E only: a PAL machine): TVSTAT's PAL flag, the area code Ch, 313 H-blank-ins a field, V-blank-in at line 224 and, in the PAL-only 256-line mode, at 256; 249-250 fields in 5 seconds of the SMPC's RTC (ST-169's PAL clock over 1708 x 313) in the 320 mode and again after CKCHG352 (28.4375 MHz over 1820 x 313). It fails on the NTSC-only machine (263 lines, 300 fields) | `boot.rs` |
| vcrtest | vcrtest.cue | PASS under both schedules: the boot's on-chip vectors read back on both CPUs (VCRC 6465h, VCRWDT 6800h; VCRD, VCRDIV, VCRDMA0/1 0), then an FRT compare-match A interrupt at 65h and a WDT interval interrupt at 68h, with only their level and enable bits written, as the titles do. It fails on the boot that left VCRC 6400h and VCRWDT 0 (the compare match took vector 0) | `boot.rs` |
| vdp1test | vdp1test.cue | PASS: one of every part each frame (normal/scaled/distorted sprites in each color mode, polygon, polyline, line, Gouraud, half-transparency, clipping, local coordinates), EDSR CEF polled, MODR/COPR; 30 framebuffer pixels checked; golden `2af0a197e70cd5fc` (approved 2026-10-18) | `vdp1.rs` |
| vdp1cover | vdp1cover.cue | PASS: eleven distorted sprites (convex, concave, bow-tie, triangle, line, point, slivers, off the edges, large), each its own color; every pixel of the 320 x 224 clip equals docs/VDP1.md's rule for its shape; golden `3205aa7fb7e29286` (approved 2026-10-20) | `vdp1.rs` |
| vdp1fb | vdp1fb.cue | PASS: one polygon moved to the next of three slots by each new drawing, checked every field under both schedules (exactly one whole polygon, in the next slot: nothing missing, nothing left over): 1-cycle mode and erase & change (VBE) show a drawing for one field, manual change/erase in turn (as Virtua Fighter Remix writes FBCR) for both fields of its frame (ST-013 Table 4.3(a) p.41). Failed first: the erase field was blank | `vdp1.rs` |
| vdp2test | vdp2test.cue | PASS: back screen, NBG0 16-color checkerboard, NBG1 256-color gradient, NBG2 2x2 character, NBG3 rows, priorities; 17 picture pixels checked (no sprites: covered by host tests); golden `02c441fb7b864ab8` (approved 2026-10-18) | `vdp2.rs` |
| spritetest | spritetest.cue | PASS: VDP1 polygons composited by VDP2 (sprite type 0, PRISA, SPCLMD RGB dots) against NBG0's checkerboard: priority 5 over it, priority 2 only through transparent cells, 0000h erase is no sprite; 10 picture pixels checked golden `b9e9957e0375b84a` (approved 2026-10-18) | `vdp2.rs` |
| smpctest | smpctest.cue | PASS: INTBACK status then peripherals, each announced by the SMPC interrupt status; continue by toggling CONT brings the port block (a pad held by the test comes back 0-when-pressed, SR C0h); break ends it with no block; SETTIME (16h) shows in OREG31 while it runs, and the next INTBACK reads back the time it set with STE = 1 | `smpc.rs` |
| rastertest | rastertest.cue | PASS: the back screen changed by the Timer 0 interrupt (T0C = 100) shows from line 99 on and V-blank-out's change from line 0: lines are drawn at their own H-blank-in; golden `cb60785bfe0ac6ab` (approved 2026-10-18) | `vdp2.rs` |
| vdp2fx | vdp2fx.cue | PASS: color calculation (a half red / half green blend), window W0 (no blend inside), W1 (no blend in dots 240-319); pixels checked golden `db7fbdb878134dc7` (approved 2026-10-18) | `vdp2.rs` |
| rotatetest | rotatetest.cue | PASS: RBG0 as a 30-degree turned checkerboard floor in perspective (per-line 2-word coefficients, lines 0-55 transparent by the coefficient MSB) over NBG0's line-scrolled stripes; over 1000 RBG0 dots checked against §6.1 computed from the setup, NBG0 dots against the line scroll table; golden `3c652d59136332bc` (approved 2026-10-18) | `vdp2.rs` |
| sndtest | sndtest.cue | PASS: the 68000 (SNDON) checks the SCSP's DMA both ways (the gate is the unit test's), its end interrupt, the per-sample interrupt and timer A at level 5, then plays nine sections, each announced by a sound request (MCIPD bit 5, SCU vector 46h): 9 requests in order; the same text and audio sample for sample under both schedules; 440 Hz and 220 Hz within 2%, the pan's silent sides, FM's partials, the silence after (docs/SCSP.md). Audio golden 5bd768b54d1c9f85 (approved 2026-10-21; 0a2ec8d0349aaa03 before the timer fix) | `sound.rs` |
| sndtest2 | sndtest2.cue | PASS: the 68000 checks KYONEX's latch, SBCTL and SSCTL 2, MIXS at 100E80h, STWINH, write-only registers, MOBUF's interrupt, DGATE, CA and timers B and C on SCILV's shared column, then plays five sections: MVOL in steps (9 dB each), EGHOLD, a square tremolo of 24 dB, a square vibrato of ±494 cents; the same text and audio under both schedules (docs/SCSP.md). Audio golden 1298511ca9407b21 (approved 2026-10-21) | `sound.rs` |
| vdp2ilace | vdp2ilace.cue | PASS: double-density interlace, a woven 320 x 448 frame: the back screen's 448-line table (odd and even lines in different colors), NBG0's frame and diagonal of cells over all 448 lines, W0's vertical range in field lines (Table 8.2); TVSTAT ODD alternates field by field and VCNT's VCT0 is the field; every dot checked against the setup, the frame the same whichever field ends it; golden `87f6718cd3fc5059` (approved 2026-10-20) | `vdp2.rs` |
| vdp2zoom | vdp2zoom.cue | PASS: NBG0 reduced to a quarter (ZMCTL N0ZMQT, increment 4), its 2 x 4-plane map showing NBG0's planes above line 112 and NBG2's below (Fig 4.16); NBG2 on but hidden (Table 5.2); NBG1 through a 5 x 4 mosaic; over 23,000 dots checked against the setup; golden `d5278ebe716bb932` (approved 2026-10-18) | `vdp2.rs` |
| dualcpu | dualcpu.cue | PASS: SSHON starts the slave, SINIT capture, cache-through sharing, the spin test; identical results under the reference schedule and slices of 16/64/1000 | `boot.rs` |
| pgomix | pgomix.cue | PASS at frame 300, then keeps running: the PGO workload (scripts/pgo-build.sh). Both CPUs move half of 60 objects each (sine table, MUL/MAC, the on-chip divider) into one cache-through VDP1 list, MINIT/SINIT handshakes; SCU DMA levels 0 and 1 every frame (the list to VDP1 VRAM, a map row to VDP2 VRAM), waited on their end interrupts, V-blank-in pacing; VDP1 polygons, Gouraud, normal, scaled and distorted RGB sprites over vdp2test's four scrolling screens; the 68000 keeps twelve SCSP slots playing, re-keying one each timer A tick, an SCSP DMA every 16. Checked: slave rounds, both DMA counts, V-blanks, the 68000's mailbox. No CD block traffic beyond the boot (CLEAN-ROOM: own programs never use the regs.rs table). Golden `fe26865ca53df1af` at frame 400 (approved 2026-10-21) | `pgomix.rs` |

## Exit titles (`PEACH_ROMS`, RomM platform `saturn`)

| Title | Product | Areas | Tracks | Role | Result |
|---|---|---|---|---|---|
| Guardian Heroes (USA) | MK-81035 | UT | 1 data + 23 audio | VDP2-heavy 2D | header reads (M0). Runs its own IP (the licence screen undrawn), then sets its handlers through the BIOS services, runs SMPC INTBACK, reads the CD block's periodic report, then reads its file system through the CD block HLE, loads and runs its main program, starts the slave on its own code (the entry slot 06000250h), and draws its first screen: its save-file error, since the backup library's entries are logged but not answered yet (2026-10-18). 2026-10-20: the backup library's file read/write answered (HLE-BIOS.md): the anime intro, the title (golden at frame 8745), the main menu, Options (saved and read back), Story Mode to Player Select. CD-DA is silent |
| Panzer Dragoon II Zwei (USA) | MK-81022 | JTU | 1 + 3 | VDP1 3D over a rotation floor | header reads (M0). **M3 attract golden (2026-10-28, contact-sheet review), RETIRED the same day by a CHOICE (2026-10-28): +0Ch's R6 + 14h = the store's free space in TB#9 blocks (1FFh empty); H-flag observed, magnitude unobserved:** frame 360, `2d94c593a1d916a4`, was its save dialog. Now it writes `PANDRA_ZWEI` and stops at 0600026Ch (frame 183) on a one-colour black picture: no picture golden while black (as VF2); the tripwire `discs.rs` panzer_dragoon_ii_zwei_reaches_0600026c pins its backup calls and the stall's frame under both schedules. M3's exit (50ac6b7) stands as recorded. Before the choice: The picture is the game's own save warning ("attention!! Game data cannot be saved under these conditions", Yes / No), so **this golden shows the backup-RAM-unavailable path**. From 360 the Yes cursor's colours cycle through 8 pictures every 480 frames. It may need re-pinning if the save-memory work (parked with Daytona's save warning) (first after M3) changes what the game sees. Past the dialog both answers reach the unknown service 0600026Ch (parked); **2026-10-28: reaches its title** (Start at 700-719; f960 pinned under both schedules, `discs.rs` panzer_dragoon_ii_zwei_title; the 0600026Ch tripwire is retired) and its story intro, once the priority change returns with its earlier masks (HLE-BIOS.md). **Verified (2026-10-28): NBG0's text tiles are byte-exact disc art (FAD 539Eh-53A8h, delivered and DMA'd exactly) rendered per ST-058 (Fig 4.10 (8), p.74, our own derivation); believed to be the title's own script (its intro cards alternate English with an ornate script); unconfirmed against hardware** (the item closed; no other-layer question unless hardware evidence turns up) |
| Virtua Fighter 2 (USA) (RE) | MK-81014 | U | 1 + 33 | both SH-2s, 704-wide hi-res | header reads (M0). 2026-10-20: runs its IP and main program, starts the slave (0605AC3Ch), takes H-blank-in and sprite-end interrupts it set no handler for (ignored, HLE-BIOS.md), sets filter ranges (40h) and reads its files through the CD block; still on a blank picture at frame 3600 (the display never turned on: TVMD DISP clear, 2026-10-21): it plays FAD 9D5h for 8 sectors through filter 0, disconnects the filter after seeing 7 buffered, then polls 51h (answered 8, drive PAUSE at 9DDh) without fetching them; the master/slave handshake turned out fine (PROGRESS, VF2, third look). **Known issue (2026-10-27): the attract stalls blank.** VF2 turns the display off itself (TVMD 01C3h from 58.4M cycles, about field 125; for good from 61.99M) for a load that never ends; its CD library idles after the whole-block read, answered per ST-38; 06000108h ruled out (varied, PROGRESS 0aa4a62). The stall is "VF2 never asks for the fetch", possibly something Peach doesn't answer, so the blank is **not pinned**. Every frame before the display-off (1-124) is one-colour black, so VF2 has no attract golden: M3 closes with this known issue (2026-10-28) |
| X-Men vs. Street Fighter (Japan) (3M) | T-1226G | J | 1 + 40 | the 4 MB RAM cart | header reads (M0). 2026-10-20: after the CD block's soft reset raises ESEL it runs on, starts the backup library and draws its save-memory warning (no room for new records, 16 blocks needed; BUP +0Ch, its capacity query, not answered yet). **M3 regression golden (2026-10-28, contact-sheet review):** no input, the warning from frame 420 to 3600 at least; frame 420 `19e155d252372b54` (retired). Under a CHOICE (2026-10-28): +0Ch's R6 + 14h = the store's free space in TB#9 blocks (1FFh empty); H-flag observed, magnitude unobserved, it skips the warning, plays an effect and shows NOW LOADING from frame 956 (its parked MMPACK stall): frame 956 `5c32489d39c1dcb2` under slices of 64 and exact (`discs.rs` x_men_vs_street_fighter_loading; the sheet review, 2026-10-28). |
| Daytona USA (USA) | MK-81200 | BKUT | 1 + 21 | CD-DA music, 3D pad | header reads (M0). 2026-10-20: reaches its save-memory warning (39 blocks of free space needed; the backup start call's per-device entries at R6 read 0), and with Start pressed its title: the Ranking screen, PRESS START BUTTON. **2026-10-29: past its warning.** The backup library's start call now reports device 0 present (a choice): Daytona finds room (+0Ch), writes `DAYTONA__00` and shows its title, PRESS START BUTTON, from frame 526 with no input. **Golden:** frame 600 `de063f9f610c3ca5` under slices of 64 and exact (`discs.rs` daytona_usa_title; the sheet review, 2026-10-29). Before it: its warning, frame 348 `6768bdd94ff0de26` (M3, retired). |
| Panzer Dragoon Saga (USA) (Disc 1) | MK-81307 | U | 1 + 2 | RPG, FMV, disc 1 of 4 | header reads (M0). **M3 regression golden (2026-10-28, contact-sheet review):** no input, its save warning ("Not enough memory. additional 21 blocks ...") from frame 357 to 3600 at least; frame 357 `d55f3f97463ec980` (retired). Under a CHOICE (2026-10-28): +0Ch's R6 + 14h = the store's free space in TB#9 blocks (1FFh empty); H-flag observed, magnitude unobserved, it stops at 0600026Ch (frame 296) on a one-colour black picture: no picture golden while black; the tripwire `discs.rs` panzer_dragoon_saga_reaches_0600026c pins its backup calls and the stall's frame under both schedules.; **2026-10-28:** past the priority change its V-blank-in function runs again and its polled flag cycles, but the picture stays black: **a documented stall** (group A closed after three iterations, 2026-10-28): after its last Level-0 DMA of sector data (whose end runs), the master enters a block-copy loop with a count of 0 and runs it 2^32 times; the count's source is not named (PROGRESS). **Lead:** count entered as 0 about a field after the last 61h; candidate zero sources include the 51h/53h answers; a CD-timing question (the data not yet buffered when read) belongs to M8 item 7 (2026-10-28: reopen it there); pinned as behaviour, not a black hash (`discs.rs` panzer_dragoon_saga_resumes_after_the_priority_change: the restore at f296, 21 V-blank-ins and 5 flag changes in the next 600 frames, both schedules) |
| Radiant Silvergun (Japan) | (M2 title) | J | see MANIFEST | 704-dot double-density interlace title | 2026-10-20: with Start held at frames 700-719 and 1000-1019 it passes the Treasure and ESP logos and reaches its title. Frame 2400 is the woven 704 x 448 frame: the ship art panel on the left over all 448 lines (the title's own layout: the right half of NBG1's map is black fill), the logo, PRESS START BUTTON. Golden `a66673a14b42097c` (approved 2026-10-20, `discs.rs` radiant_silvergun_title). Since the R6 + 14h choice (2026-10-28) no room warning holds it back: the same picture is at frame 1140, pinned there under slices of 64 and exact (the sheet review, 2026-10-28); frame 2400 is now its intro. The presses are input, not a hack |

## Census (2026-10-28): every disc in PEACH_ROMS

Each disc, 3600 frames: with no input, and with Start held at 700/1000/1300/1600 (20 frames). Class at the end:
one colour, a static picture, still running (changing after f3000), an unhandled exception (its return PC),
0600026Ch, display off. `_reports/peach-m8-census` has the contact sheet (tile fNN) and the full table (the
last CD commands too). Observation only (main e7af817); unknown services as Peach logs them (it answers 0).
Since 2026-10-29 the census also hashes the field after each sample (`peach-test
--hash-every 60 --hash-odd`: "odd frames"), so a title that changes its framebuffer every other field is seen in
both fields.

| Tile | Disc | No input | Start run | Unknown services | BUP entries | Notes |
|---|---|---|---|---|---|---|
| f01 | 3D Baseball (USA) | running (still changing) (f3600, 53) | running (still changing) (f3600, 23) | 0280h 0284h 0320h | - |  |
| f02 | Alone in the Dark - One-Eyed Jack's Revenge (USA) | static, one colour (f360, 4) | static, one colour (f360, 4) | 0280h 0284h 0314h 0320h 0358h | +0C +1C | **A documented stall (group W, 2026-10-28):** from about f403 its master polls 00251C4Ch, which is only ever cleared. Its Timer 1 (T0C 8, T1S 8, T1MD 101h, set by itself) and Level-0 DMA-end functions run as programmed, the last DMA's end included, and none writes near the word. What sets it is open |
| f03 | Amok (USA) | running (still changing) (f3360, 30) | exception (vector 09h, return PC 06009004) (f3060, 11) | 0284h | - | **A documented stall (group A, 2026-10-28):** after a Start press enters the main menu and the menu times out, the attract sequence's job (both CPUs) reads a long at 06077F72h (2 mod 4) in O_FAST.GFX: the disc's bytes and a 4-aligned load base, the offset the title's own. With no input there is no fault. **Open question:** why that offset is misaligned on this path (PROGRESS). Its title screen shows two short bars of coloured noise at the top: **a known limit** (M8 item 4, 2026-10-28): the title fills every VDP2 register (000h-0CEh) with F003h, leaving NBG0 in a mode ST-058 says doesn't display correctly (a 32,768-colour bitmap with 1/4 reduction, p.129, plus line and cell scroll and a 16-line mosaic; p.32); Peach draws it literally, and the hardware's picture is undocumented (`_reports/peach-item4-result.md`) |
| f04 | Batman Forever - The Arcade Game (USA) | static picture (f720, 6) | static, one colour (f1020, 6) | 0284h 029Ch 02DCh 0320h 0358h | +0C +14 | **Group DSTA (2026-10-28):** its DSTA polling is its normal DMA wait (no Level-0 DMA-end function is ever installed, by design); its frame loop, functions and DMAs run every field while the picture stays static. A higher-level stall, documented **Lead (2026-10-29, census refresh; recorded only):** its no-input run ends on a backup-load dialog, "FILE CANNOT BE USED / RETRY LOAD" (YES/NO). **2026-10-29:** not deciding (bupload iteration 1: no file written within 9000 frames, Start + A); the lead stays open (`_reports/peach-bupload-result.md`). |
| f05 | Battle Arena Toshinden Remix (USA) | static picture (f240, 3) | running (still changing) (f3420, 15) | 0280h 0284h 0320h 0358h | +0C +14 | **Lead against the R6 + 14h choice:** "An additional one block of free memory is required to save a game" with R6 + 14h = 1FFh; it may read another field or unit **2026-10-29 (+0Ch's R6 + 10h = free blocks, a choice):** past its "one more block" warning to "The file could not be loaded properly" (+14h); the Start run reaches its title and attract (to f3420). **Lead (2026-10-29, census refresh; recorded only):** its no-input run ends on that backup-load dialog ("The file could not be loaded properly. Game may not be saved under this condition. Do you wish to start the game?"). **2026-10-29:** not deciding (bupload iteration 1: no file written within 9000 frames, Start + A); the lead stays open (`_reports/peach-bupload-result.md`). |
| f06 | Battle Arena Toshinden URA - Ultimate Revenge Attack (USA) | running (still changing) (f3600, 46) | static picture (f1380, 17) | 0280h 0284h 0320h | - |  |
| f07 | Blazing Dragons (USA) | running (still changing) (f3600, 47) | running (still changing) (f3600, 47) | 0284h 0314h 0320h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it.  |
| f08 | Break Point Tennis (USA) | running (still changing) (f3600, 12) | running (still changing) (f3600, 14) | 0280h 0284h 0320h | - |  |
| f09 | Bug Too! (USA) | running (still changing) (f3600, 46) | exception (vector 04h, return PC 0606F3DC) (f1620, 13) | 0284h 0314h 0320h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. 0600026Ch closed (returns normally, result unused, 2026-10-28): its black screen comes after the three calls (its loop keeps polling the SMPC); its own item **A documented stall (group I closed after three iterations, 2026-10-28):** with Start held during its "BUG" intro (after skipping the logos) it copies an exact block of its own BONSCORE.BFF (resident in VDP1 VRAM) over its live H-blank-in function (0606F3DCh) without first masking H-blank-in, as its four natural scene ends do, and the next H-blank-in executes data (vector 04h). With Start only at 700/1000/1300, or only at 1600, no fault: it is not a crash on every run. **Open question:** what keeps the function from running there on hardware (PROGRESS) **Known (2026-10-29):** on Peach's FCT reading, steady play shows blank fields every few fields (e.g. f781, f786 of the census no-input run); a no-erase reading removes them (FCT item, `_reports/peach-fct2-result.md`). The open question is in CLEAN-ROOM. |
| f10 | Bug! (USA) | static, one colour (f360, 2) | static, one colour (f360, 2) | 0284h 0358h | +0C +14 | **A documented stall (group W, 2026-10-28):** after the backup start it calls +0Ch and +14h ("BUG_SAVE_00", none in a fresh store) and reads the space record's +10h (which we don't otherwise fill). Varied 1, FFFFFFFFh, 7FF0h and 1FFh, it reads them, nothing changes. Its status word reaches 45h at about f400 from main code and it spins there; the event that would move it on is open |
| f11 | Christmas NiGHTS into Dreams... (USA) | static picture (f360, 4) | static picture (f1620, 6) | 0284h 0320h 0358h | +0C +10 +1C +28 | **Lead:** "Please set the date and time" (the SMPC's RTC as Peach answers it) **Group DSTA (2026-10-28):** its DSTA polling is its normal DMA wait (no Level-0 DMA-end function is ever installed, by design); its frame loop, functions and DMAs run every field while the picture stays static. A higher-level stall, documented **2026-10-29 (device 0 present):** its backup path opens (+0Ch, +1Ch, +28h, +10h: it writes a file); it still stops at its "Set Clock" prompt (an RTC item, not the backup). **2026-10-29 (RTC item, closed: R-other):** the "Set Clock" prompt is its own and appears on every boot; it reads only the SMPC's time bytes (OREG1-7) to prefill it, never STE, and neither STE = 1 nor a current date removes it. It takes A or C (not Start). On OK it issues SETTIME (16h), then takes an illegal instruction with return PC 00000000 (a jump to 0) at about f990: the stall (`_reports/peach-rtc-result.md`). **2026-10-29 (jump-to-0 item, H-cpk):** a documented stall. The call to 0 is through +2Ch = 0 of its 'cpkd_sys_start' record (label 060C6E86h; record 060C9CE0h, +20h-+28h = 04000000h/047FFFF0h/04000010h). The title builds the record itself; no device or service hands it the 0. With SETTIME fixed, the fault is unchanged. **Lead only:** 04000000h-047FFFFFh is the A-bus CS1 window (the cart area, its cached alias), which it never touches before the fault (`_reports/peach-jump0-result.md`). No A-bus CS1 access (04000000h-047FFFFFh and its alias) by any bus master before the fault: reads seen by neither the watch nor trace-io; writes seen by none in the watch (trace-io's top-40 listing bounds them only). nights-cs1, 2026-10-29 (`_reports/peach-nights-cs1-result.md`). |
| f12 | College Slam (USA) | running (still changing) (f3600, 20) | running (still changing) (f3600, 20) | 0284h 029Ch 02DCh 0320h 0358h | +0C +14 +18 |  |
| f13 | Corpse Killer - Graveyard Edition (USA) (Disc 2) | static picture (f720, 3) | static picture (f1080, 5) | 0284h 0314h 0320h 0358h | +0C +10 +1C +28 | 06000330h answered by the semaphore model (2026-10-28): its poll ends; still one colour by f60, now at 06000304h/06000314h **Group Z (2026-10-28):** its vector-0 exception was the FRT compare match with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input static picture (f720, 3), Start run static picture (f1080, 5) **CD-a (2026-10-28, parked after iteration 2):** its last load completes, then 48h + 11h FFFFFFh and no further CD command; STANDBY (provisional), DCHG, DRDY and BFUL at that point varied, none moved it |
| f14 | Custom Web Browser (Version 3.0) (USA) | running (still changing) (f3600, 49) | running (still changing) (f3600, 49) | 0284h 0314h 0320h 0358h | +0C +1C | 06000330h answered by the semaphore model (2026-10-28); the exception moved to return PC 06029842h **Group Z (2026-10-28):** its vector-0 exception was the WDT interval with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input running (still changing) (f3600, 49), Start run running (still changing) (f3600, 49) |
| f15 | Daytona USA C.C.E. Net Link Edition (USA) | static picture (f660, 6) | static picture (f660, 6) | 0284h 0314h 0320h 0358h | +0C +1C | 06000330h answered by the semaphore model (2026-10-28); the exception moved to return PC 06072722h **Group Z (2026-10-28):** its vector-0 exception was the FRT compare match with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input static picture (f660, 6), Start run static picture (f660, 6) **CD-d (2026-10-28):** stalls polling 25895019h, likely the NetLink modem; no allowed source, documented only (section "Known limits of the peripherals") |
| f16 | Daytona USA (USA) | running (still changing) (f3600, 48) | running (still changing) (f3480, 9) | 0284h 0320h 0358h | +04 +0C +10 +14 +28 | exit title (row above); reaches its Mode Select on the Start run **The race (M8 item 3, a documented stall after C1 iterations 1-3, 2026-10-28):** our pad schedule (Start 700, 960, 1050; C 1110, 1170, 1500) reaches "GENTLEMEN START YOUR ENGINES", ROLLING START and the countdown (3, 2, GO! at HEAD, 2026-10-29, with device 0 present or forced absent; the earlier "stops after 3" no longer holds), then the race's HUD and course map. From the race's first pass the master builds the VDP1 table with zero geometry (497 of 500 quads) and posts no slave transform jobs, though it signals the slave (MINIT) every pass. No track or cars. The race scene's load during "GENTLEMEN START" (f1500-f1890) was checked byte for byte: its six files (COURSE0, CS0POLY, CS0_LINE, TEX_C0, TEX_PL, PIT), 311 sectors, equal the disc (the lead closed, 2026-10-28), so it is not a CD delivery fault. The SCU DSP isn't used in the race or at Mission Select (no PPAF/PPD/PDA/PDD access, no DSP-end call). There's no demo race in the attract to compare (to f7200) **2026-10-29 (device 0 present):** no warning; its title from f526 and its attract to f3600 (the exit row above). **2026-10-29 (DMA leads, closed): narrowed.** In the race, SCU DMA copies the VDP1 table unchanged from work RAM 0606BDFCh (+3AA0h); the zero geometry comes from CPU 0's own writes to that table (657,975 writes in f1890-f2400, 291,972 of 0, labels 06028126h-0602815Ch); no slave, DMAC, SCU DMA or SCU DSP DMA writer (`_reports/peach-dma-leads-result.md`, `-result2.md`). Cross-check limit: the io trace counts RAM reads, not writes; for writes the watch and `--trace-dma` are the witnesses. |
| f17 | D (USA) (Disc I) | running (still changing) (f3600, 55) | running (still changing) (f3600, 55) | 0284h 0314h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it.  |
| f18 | Enemy Zero (USA) (Disc 0) | running (still changing) (f3600, 50) | running (still changing) (f3600, 50) | 0280h 0284h 0320h | - |  |
| f19 | Guardian Heroes (USA) | running (still changing) (f3600, 57) | running (still changing) (f3360, 27) | 0284h 0358h | +0C +10 +14 +1C +28 | row above |
| f20 | High Velocity - Mountain Racing Challenge (USA) | static picture (f1740, 7) | static picture (f2100, 5) | 0284h 0320h 0358h | +0C +1C || **A documented stall (census group R, 2026-10-28):** on the Start run it reaches MODE SELECT (seen at f2040), but its main pass runs once every **53 fields** (VDP1's FBCR written twice, 2 fields apart, then 51 fields), identical under slices of 64 and exact and under both engines, so not schedule timing. The menu shows only on a swap, and presses don't take. Ruled out: the divider (182 results exact), the timers (it writes TENB = 0 itself each field, ST-097 Table 3.7), the slave's FRT wait (served), its CD polls (status, answered PAUSE at end + 1, TB#8 4.2(1)). The master's hot loop makes no reads (RAM, devices, on-chip). The wait ends on whole fields; what releases it isn't named |
| f21 | Highway 2000 (USA) | static picture (f180, 2) | static picture (f180, 2) | 0284h 0320h 0358h | +0C +14 +1C | **Lead:** asks "Which memory device would you like to use? (Internal memory / Backup RAM cartridge)" (+0Ch answering 0 for device 1, the cartridge; it reads neither the start call's halfwords nor any record field: M-field, 2026-10-29) **CD-a (2026-10-28, parked after iteration 2):** its last load completes, then 48h + 11h FFFFFFh and no further CD command; STANDBY (provisional), DCHG, DRDY and BFUL at that point varied, none moved it |
| f22 | Horde, The (USA) | exception (vector 04h, return PC 00000000) (f240, 2) | exception (vector 04h, return PC 00000000) (f240, 2) | 0280h 0284h 0358h | +14 | **A documented stall (group N closed after three iterations, 2026-10-28):** its V-blank-in (40h) and V-blank-out (41h) functions are ordinary SYS_SETSINT functions (264 balanced RTS returns each), but on a rare path (4 calls each) 40h pops 1 word and 41h 5 words (14h) above their entry SP, the same counts whatever our dispatcher's frame holds; with our frame the first such return lands at PC 0. No single frame serves both (F1, F2 and F3 = the return word over R11/R10/R9, tried and closed). **Open question:** what the BIOS's dispatcher does that lets a function leave by that path (PROGRESS) |
| f23 | Lost World, The - Jurassic Park (USA) | static, one colour (f2940, 20) | static picture (f1680, 14) | 0280h 0284h 0320h 0358h | +0C +10 +14 |  |
| f24 | Madden NFL 98 (USA) | exception (vector 21h, return PC 06006ADC) (f480, 3) | exception (vector 21h, return PC 06006ADC) (f480, 3) | 0284h 0314h 0320h 0358h | +0C +1C | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. 06000330h answered by the semaphore model (2026-10-28): its poll ends; still one colour by f60, now at 06000304h/06000314h **Group T closed (2026-10-28): needs an undocumented BIOS entry (TRAPA #21h)** (section "Not possible without a BIOS"): at about f440, in both runs, it executes TRAPA #21h, a vector neither its code nor any service ever sets (watch of 06000084h/06000484h from boot), so it relies on the boot ROM's own vector 21h, which no allowed document describes. Peach halts there (vector 21h logged). Not worked around with a dump (CONTRIBUTING.md) |
| f25 | NFL Quarterback Club 97 (USA) | running (still changing) (f3600, 50) | running (still changing) (f3600, 50) | 0284h 0314h 0358h | +0C +10 +28 | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it.  |
| f26 | Olympic Soccer (USA) | running (still changing) (f3600, 57) | running (still changing) (f3600, 38) | 0260h 0284h 029Ch 0314h 0358h | +0C +1C | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. **Group N (2026-10-28):** it set 06000304h's answer for 4Bh (then our RTE trap) back as a function and jumped to 0; with the callable stub (the dispatcher's observed contract) it shows the U.S. Gold logo and its own "Memory full / Save game will be disabled" menu (the backup-RAM path) and stops at f3300 with vector 00h, return PC 0606F062h (group Z) **Group Z (2026-10-28):** its vector-0 exception was the FRT compare match (slave) with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input running (still changing) (f3600, 58), Start run running (still changing) (f3300, 28) **2026-10-29 (device 0 present, the save-memory item):** its Start run no longer stops at "Memory full. Save game will be disabled"; it reaches its main menu (Arcade, Olympic, Exhibition, League, Load, Demo) and its demo (checked against the device forced absent). |
| f27 | Panzer Dragoon II Zwei (USA) | static, one colour (f180, 2) | running (still changing) (f3600, 24) | 0280h 0284h 0320h 0358h | +0C +10 +1C +20 +28 | the priority change's return state (2026-10-28): reaches its title and intro on the Start run; no input stays black after the call |
| f28 | Panzer Dragoon Saga (USA) (Disc 1) | static, one colour (f240, 3) | static, one colour (f240, 3) | 0280h 0284h 0314h 0320h 0358h | +0C +1C | the priority change's return state (2026-10-28): its handlers run and its flag cycles; black **2026-10-29 (DMA leads, closed):** the all-master watch (7739133) found no DMA writer of the count's word or of any of the 425 words the master read as 0 before it (184 last written by a CPU, 241 not since f300); back to its documented stall (`_reports/peach-dma-leads-result.md`). |
| f29 | Panzer Dragoon Saga (USA) (Disc 2) | running (still changing) (f3600, 7) | running (still changing) (f3600, 9) | 0280h 0284h 0320h 0358h | +0C +1C | calls 0600026Ch but keeps drawing (Load Game from Internal RAM) |
| f30 | Panzer Dragoon Saga (USA) (Disc 4) | running (still changing) (f3600, 7) | running (still changing) (f3600, 9) | 0280h 0284h 0320h 0358h | +0C +1C | as Disc 2 |
| f31 | Panzer Dragoon (USA) (5S) | static, one colour (f2580, 7) | running (still changing) (f3600, 28) | 0280h 0284h 0320h | - |  |
| f32 | PGA Tour 97 (USA) | static picture (f240, 3) | static picture (f240, 3) | 0280h 0284h | - | **Group Z (2026-10-28):** its vector-0 exception was the WDT interval with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input static picture (f240, 3), Start run static picture (f240, 3) |
| f33 | P.T.O. - Pacific Theater of Operations II (USA) | running (still changing) (f3600, 45) | running (still changing) (f3600, 45) | 0284h 0314h 0320h 0358h | +0C +14 | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it.  |
| f34 | Quarterback Attack (USA) | static picture (f420, 6) | static picture (f420, 6) | 0284h 0314h 0320h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. 06000330h answered by the semaphore model (2026-10-28): its poll ends; still one colour by f60, now at 06000304h/06000314h **Group Z (2026-10-28):** its vector-0 exception was the FRT compare match with the vector number our boot left at 0; with the boot's on-chip vectors (HLE-BIOS.md) the census has no input static picture (f420, 6), Start run static picture (f420, 6) **CD-a (2026-10-28, parked after iteration 2):** its last load completes, then 48h + 11h FFFFFFh and no further CD command; STANDBY (provisional), DCHG, DRDY and BFUL at that point varied, none moved it |
| f35 | Radiant Silvergun (Japan) | static picture (f180, 2) | running (still changing) (f3480, 37) | 0280h 0284h 0320h 0358h | +0C +10 +14 +20 +28 | row above **2026-10-29 (bupload item):** its no-input run's "the record couldn't be read; a new record was created" is its own first-boot path for an empty backup memory: with the save it writes itself (Start run), a second boot reads it (+14h 0) and shows no dialog (`_reports/peach-bupload-result.md`). |
| f36 | Rayman (USA) (R2) | running (still changing) (f3600, 33) | static picture (f1680, 9) | 0284h 0320h 0358h | +0C | **Not a stall (census group R, 2026-10-28):** the Start run stops at "CHOOSE THE SAVE FORMAT: MEMORY / CARTRIDGE", which wants A. With the `rayman-play` schedule (Pad schedules below) it shows "YOUR MEMORY IS FULL" (a save-memory lead, below), the world map and the first level's gameplay. The presses are input, not a hack |
| f37 | Robo Pit (USA) | static, one colour (f180, 2) | static, one colour (f180, 2) | 0284h 0320h | - | **CD-b (2026-10-28, parked after iteration 2):** it plays N sectors, disconnects the drive itself (30h FF00h) and then polls 51h forever without reading; the awaited event is unnamed (the count, BFUL, DRDY and 51h's other fields varied, none moved it). Reopened under M8 item 7 (CD timing) |
| f38 | Shellshock (USA) | running (still changing) (f3180, 11) | running (still changing) (f3180, 11) | 0284h 0314h 0358h | +0C +14 | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. **CD-c (2026-10-28):** not stalled on the CD: its stream continues at about the 1x rate (52h/61h of 20 sectors, partial reads, 06h answering 0 'interrupted', 3-6 sectors deleted a pass) with the buffer at our 200-sector limit; the static picture is the consumer's question, a case for M8 item 7 (CD timing and pacing) |
| f39 | Shining Wisdom (USA) | running (still changing) (f3300, 24) | running (still changing) (f3600, 31) | 0284h 0314h 0320h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. **Waits on something other than the semaphore** (2026-10-28): its slave alternates acquire/release of 0Ah; its master releases 0Ah once and never acquires it. One colour by f60 |
| f40 | Shinobi Legions (USA) | static, one colour (f60, 1) | static, one colour (f60, 1) | 0284h 0320h | - | **CD-a (2026-10-28, parked after iteration 2):** its last load completes, then 48h + 11h FFFFFFh and no further CD command; STANDBY (provisional), DCHG, DRDY and BFUL at that point varied, none moved it |
| f41 | Sonic 3D Blast (USA) | running (still changing) (f3600, 46) | running (still changing) (f3540, 16) | 0280h 0284h 0320h | - | 06000304h (the interrupt routine reference, 2026-10-28) answers the function it set: it no longer jumps to 0 and plays its intro to f3600 (was an exception at return PC 0 by f1140) |
| f42 | Soviet Strike (USA) | running (still changing) (f3600, 56) | static, one colour (f720, 8) | 0284h 0314h 0320h 0358h | - | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it. 06000330h answered by the semaphore model (2026-10-28): its poll ends; still one colour by f60, now at 06000314h; **verified framing** (M8 item 4, closed, 2026-10-28): its intro video (f600-690) fills only the right ~55% of the picture. NBG0's line scroll shows the right one of its two 256-dot video buffers per ST-058 (§5, p.131: table X 256 + SCXIN0 0), and the black left part is in the frame data; our picture equals the hand derivation on all 76,800 dots at f690 (`_reports/peach-item4-result.md`) **A documented stall (group W, 2026-10-28):** at about f704 the master's acquire of semaphore 1 (label 060049AAh) succeeds and, before its release (060049D2h), the same CPU acquires 1 again at 06004A2Ah and spins. A re-entrant semaphore (the acquire succeeds, 80k re-entries, picture unchanged) and a busy start state for number 1 (it stalls at boot) were tried, and neither moves it; the hardware semantics stay open |
| f43 | Street Fighter Collection (USA) (Disc 2) | running (still changing) (f3600, 49) | running (still changing) (f3600, 34) | 0284h 0314h 0320h 0358h | +04 +0C +1C | 2026-10-28: SYS_SETSINT(4Bh, f) then 06000310h(4Bh, 0) now keeps f on the Level-0 DMA end (the dispatcher model); the classes are after it.  |
| f44 | Virtua Fighter 2 (USA) (RE) | display off (f180, 2) | display off (f180, 2) | 0284h 0320h | - | row above **CD-b (2026-10-28, parked after iteration 2):** it plays N sectors, disconnects the drive itself (30h FF00h) and then polls 51h forever without reading; the awaited event is unnamed (the count, BFUL, DRDY and 51h's other fields varied, none moved it). Reopened under M8 item 7 (CD timing) **2026-10-29 (DMA leads, closed):** its queue words (060FFC40h-060FFC4Fh) and its master's hot-loop words (06002400h/06002D84h) are written by CPU 0 only, no DMA master (its SCU DMA feeds VDP1's command area only); the hot loop ends at f121, before the display-off, so it isn't the stall's wait (`_reports/peach-dma-leads-result2.md`). Cross-check limit: the io trace counts RAM reads, not writes; for writes the watch and `--trace-dma` are the witnesses. |
| f45 | Virtua Fighter Remix (USA) | running (still changing) (f3480, 34) | running (still changing) (f3600, 39) | 0284h 0320h 0358h | +04 +0C +10 +14 +28 | **2026-10-29 (device 0 present):** with no input it no longer holds "insufficient memory ... 17 blocks"; it shows its title, attract and Ranking. Its Start run reaches a fight as before (its player select shows a sky panel where the profile was: noted, not investigated). **2026-10-29 (VDP1 manual erase, F-render):** the panel was every other field losing its sprites: the title writes FBCR 3 and 2 in turn, and our manual erase blanked the displayed buffer before its second field. With the erase done at the end of that field (ST-013 Table 4.3(a), a choice), its player select shows the fighter's profile (`_reports/peach-vfremix-panel-result.md`). |
| f46 | VR Soccer (USA) | running (still changing) (f3480, 9) | running (still changing) (f3600, 18) | 0280h 0284h 0320h 0358h | +0C +14 |  |
| f47 | X-Men vs. Street Fighter (Japan) (3M) | exception (vector 04h, return PC 06022AB8) (f960, 10) | exception (vector 04h, return PC 06022AB8) (f960, 10) | 0280h 0284h 0314h 0320h 0358h | +0C +1C | row above Group I (2026-10-28, observation only, MMPACK parked): the routine at 06022AB8h that V-blank-in's function calls is swept by a later write from the label that first wrote it: Bug Too!'s shape **M8 item 5 (2026-10-28, the MMPACK unparked):** it detects our 4 MB cart as TB#47 says (ID 5Ch), tests all 4 MB (20,000 read-backs match) and never uses it again. Without a cart it shows its own 4 MB warning at f240; with our 1 MB cart it takes the 4 MB path. Its fault is its own unpack (input byte-exact from the disc) writing over a routine its V-blank-in function still calls; the cart isn't the cause |

Classes re-derived at 2052f9a, 2026-10-29 (`_reports/peach-census-2052f9a.md`; sheets `peach-census-2052f9a-sheet-*.png`).
Each changed row is tied to its commits through the earlier comparisons' census snapshots, walked in commit order. Changes
that later reverted (A -> B -> A) are dropped. Snapshots that re-ran only the Start run (their no-input log a symlink to it)
don't count for no input. Exception text gaining "vector XXh" is 53f6b20's log format, not a behaviour change.

## Pad schedules

Named input paths for titles that wait on the pad (`--press FRAME+N:BUTTON`; frames are the machine's). The presses
are input, not a hack.

| Name | Disc | Presses | Reaches |
|---|---|---|---|
| `daytona-press` | Daytona USA (USA) | Start 700+20 | its title and Ranking screen (probe) |
| Daytona's race | Daytona USA (USA) | Start 700, 960, 1050; C 1110, 1170, 1500 | Mode Select, Circuit Select, Mission Select, then the race: the countdown 3, 2, GO! and the race's HUD and course map with no track or cars (M8 item 3, a documented stall). Re-derived 2026-10-29 for the device-0 path (Start at 700 now lands on the title, then the logo and Mode Select): the same presses reach the same race, as they do with the device forced absent |
| `pdz2-press` | Panzer Dragoon II Zwei (USA) | Start 700+20 | its title (f960 golden; probe) |
| Radiant Silvergun's title | Radiant Silvergun (Japan) | Start 700-719, 1000-1019 | its title (golden) |
| `gh-play` | Guardian Heroes (USA) | Start 8800-10000 (every 300), C every 90 from 10500 | stage 1's gameplay (probe) |
| `rayman-play` | Rayman (USA) (R2) | Start 700/1000/1300/1600+20 (the census's), A 1900+20, A 2200+20, C 2500/2900/3300+20 | the save-format menu (A: MEMORY), "memory full" (A: continue), the world map (C), the first level from about f3400 (census group R, 2026-10-28) |

## Save-memory leads

Titles whose save path shows something the backup HLE may answer wrongly. Observations only. Each is input to the
backup work (06000358h's answer, BUP +0Ch), not a change on its own.

- **Battle Arena Toshinden Remix (USA):** ~~"An additional one block of free memory is required"~~ **resolved
  2026-10-29**: it reads +0Ch's R6 + 10h (now free blocks, a choice). It then shows "The file could
  not be loaded properly" (its +14h read of a missing file; any non-zero not-there answer gives it, M-field iteration 2),
  and Start reaches its title.
- **Rayman (USA) (R2), +14h:** its "memory full" follows +14h's not-there answer; only 0 ("found") moves it, and no
  non-zero value does (M-field iteration 2; recorded, reopened only with a new lead).
- **Highway 2000 (USA), devices 1/2:** its device question follows +0Ch answering 0 for device 1; with a non-zero R0
  for devices 1/2 it skips the question into the parked CD-a stall (recorded, not shipped).
- **Rayman (USA) (R2):** "YOUR MEMORY IS FULL / NO SAVES WILL BE POSSIBLE" after choosing MEMORY, following 8 calls
  of 06000358h (answered 0) and **no** access to the library's table (06000354h). 06000358h's iteration 1 (device 0
  present, R0 = 1) couldn't reach the message: its runs used the census's Start-only presses (census group R,
  2026-10-28).


## First-read fallback

The list is empty. Guardian Heroes used the fallback briefly on 2026-10-18 (its security code
calls into the BIOS ROM). Since the ROM's pointer page answers those calls with logged no-ops
(HLE-BIOS.md), all six exit titles run their own IP: the security code, the area code and the
AIP. What remains unshown is the licence screen. A title that needs the fallback again is
listed here with its evidence.

**Known gap: the licence screen.** The ROM routines the security code calls return at once,
so the screen is not drawn and takes no time (on hardware it shows for 2-3.5 s, ST-040 §4.7).
A title whose flow depends on that timing (one that waits for the screen to end) is listed
here, and the trap's return then models the wait instead of skipping it.

## Not possible without a BIOS

Documented per title as found, never worked around with a dump: titles that read or checksum the
BIOS ROM or call it at undocumented addresses, the MPEG/Video CD card, the BIOS's own CD player
and memory manager screens, exact BIOS boot timing.

| Title | What it needs |
|---|---|
| Madden NFL 98 (USA) | **Needs an undocumented BIOS entry (TRAPA #21h)** (2026-10-28; group T). At about f440 (boot/attract, both census runs) it executes TRAPA #21h, a vector that neither its own code nor any BIOS service ever sets (watched from boot on both CPUs). So it relies on the boot ROM's own vector-21h code, which no allowed document describes. Unlike the services we model (named in ST-079B's list, only the slot observed), it has no documented function at all, so it is not HLE'd. Peach halts there with the vector logged. |

## PAL (M8 item 6, 2026-10-29)

PEACH_ROMS has no PAL disc. A disc whose IP.BIN lists area E and none of J, T, U runs on a PAL machine:
ST-169's PAL clocks (26.6875 MHz, 28.4375 MHz after CKCHG352), ST-058's TVSTAT PAL flag and 256-line mode, and
313-line fields (a choice, CLEAN-ROOM "Choices on ambiguities"). `PEACH_REGION=pal|ntsc`
overrides. **Checked by our own `paltest`** (above) only, under both schedules. Through peach-ffi (the apps and
`peach`) a disc still runs NTSC: CORE-ABI v1.8 is frozen and reports the NTSC field rate; PAL there waits on a new
revision.

## Known limits of the system clock (open question)

- **The 352- and 704-dot titles may run on 320-mode timing, about 6% slow.** Daytona, PDZ2,
  XvSF, PDS, RS and VF2 run 352 or 704 dots. None of them sends the SMPC's clock change (0Eh/0Fh),
  and no BIOS service they call has been seen doing it. So Peach keeps the power-on 320 clock
  (26.8 MHz, 1708 clocks a line) where the 352 clock would be 28.6 MHz and 1820 clocks a line.
  The one candidate observed, 06000320h, did not hold up when tested: with it treated as the
  clock change, nothing unblocks and Daytona regresses. Unresolved. Evidence in PROGRESS (the
  0600026Ch write-up, option (b)). On the M8 accuracy list.

## Save states

- A save state loads only into the build's own state version (`state::VERSION`); older ones are
  refused with "a state from version N". Version 12 (1466bea, 2026-10-28) added the BIOS's
  semaphores, so states from version 11 and before don't load. Version 13 (2026-10-28) added the priority change's saved masks, so states from version 12 and before don't load.

## Known limits of the CD block's status values

- **The CD drive statuses' numbering** (`cdb/regs.rs` `status`, in CR1's high byte) is Peach's,
  not ST-38 p20's: p20 gives CdcRet's encoding (the library functions' return code, not CR1:
  BUSY 00h … PLAY 20h … FATAL 34h), and it differs. By value variation on Guardian Heroes
  (2026-10-28): the periodic bit (20h), PAUSE = 1 and the data track's CTRL/ADR 41h are observed
  (each of ST-38's alternatives leaves GH never drawing); PLAY = 3 is not separated (GH identical
  with 20h). **OPEN = 6 and NODISC = 7 are PROVISIONAL**: ST-38's list order only, never exercised
  (no exit title opens the tray on its path). basket's disc-probe cases (no disc, tray open) may
  exercise them later (2026-10-28: proposal only, not now).
- **Known divergences from TB#8's drive timing, not modelled** (2026-10-28; M8 item 7 iteration 1,
  `_reports/peach-item7-it1-result.md`):
  - no <BUSY> or <SEEK> status during transitions (ST-038 §4.1 Fig 4.1; no durations documented);
  - no PEND after a seek without repeat (TB#8, Table 4.5);
  - the status stays <PLAY> when the buffer fills (TB#8 §4.2(7) says <PAUSE>).

  Each was varied on its held titles (CD-a, Shellshock, VF2, Robo Pit, PDS1) and released none, so they stay as
  recorded, with no observed effect.
- **The periodic report's refresh during CD-DA play (T2, open; 2026-10-28):** Peach refreshes it
  every 6.7 ms in every <PLAY>, CD-DA included. TB#8 §3.3(3) gives 13.3 ms for standard-speed play, but no document
  says CD-DA play is standard-speed play. Our CD-DA position advances at 75 sectors a second (a choice, CD-BLOCK.md),
  so the reported FAD changes on every other report. Nothing observed depends on it (Rayman's CD-DA, census group R,
  `_reports/peach-R-result.md`). Recorded, not changed. The rest of a host's view during audio play (the current FAD,
  end of play, repeats, PEND) agrees with TB#8 §4.2.

## Known limits of the dual-CPU schedule

- Writes to work RAM through the **cached** area (0000000h-1FFFFFFh) are not ordered between the
  two SH-2s under slices; only the cache-through area, devices and the FRT are
  (`docs/M1-SYNC.md`). Hardware programs share through the cache-through area (ST-202 p10). A
  title found depending on cached-area ordering is listed here with the evidence before anything
  changes.

## Cartridges

- The **Extended RAM Cartridge** (TB#47, `cart.rs`) goes in whenever the disc's IP.BIN lists
  "W" among its peripherals. That is a rule from the bulletin, not a per-title choice. It is
  always the 32 Mbit cart (ID 5Ch), since TB#47 has titles accept both IDs. Of the exit discs,
  only X-Men vs. Street Fighter (`JW`) gets it. `Saturn::set_cart` overrides the choice before
  the first frame.
- Not in the bulletin, so it is ours: the 8 Mbit cart does not mirror inside its windows, and
  the cart takes the A-bus wait states (TB#47 says about 4x work RAM).
- The backup-RAM cart and the ROM carts (ST-V, the KoF '95 / Ultraman ROM carts) are not
  modelled.

## Known limits of the sound side

- **The SCSP DSP does not execute** (ST-077 gives the microword's fields, not their bit
  positions; 2026-10-18). Its registers are kept and CPU-visible, so titles play
  dry: no reverb, echo or chorus. A title that routes everything through the DSP (DISDL 0, sound
  only via EFREG) would be silent. Each such title is listed here when found. Route B rounds 1-2
  (CLEAN-ROOM, 2026-10-21/26) settled no field, so the DSP stays storage-only for v1.0 and titles
  play dry (2026-10-26); a third round may follow after the v1.0 tag, never blocking it.
- The EG's rate law, the attack curve, key scaling, MVOL's curve, the FM shift clip and the
  timers' shared prescaler are our own arithmetic (docs/SCSP.md), to verify by ear and against
  titles at M5.
- The 68000 has no memory wait states. SCSP DMA is instant. There is no MIDI port.

## Known limits of the peripherals

- **The analog device** (Settings' "Analog device", called "3D pad" until 2026-10-21: the name
  is ST-169's) answers as ST-169's analog device (Table 3.11, ID 15h: X, Y, Z = the
  right trigger). The 3D Control Pad's own two-trigger layout is later than ST-169 and in no document we may
  use. A title that needs it is listed here with what it reads (docs/M4-DESIGN.md).
  If one does, runtime observation of what the title sends and expects is allowed
  (2026-10-18, on the Orange chip-ID precedent): values from the trace only, one
  named constant, and a CLEAN-ROOM entry.
- **The NetLink modem** (2026-10-28; CD group, CD-d): Daytona USA C.C.E. Net Link Edition (USA)
  polls a byte at 25895019h (and 2589501Dh), outside the CD block's registers (25890000h-2589003Fh), about 10,000
  times in 600 frames from about f660, likely the NetLink modem's. No allowed document describes the modem, so
  **it is not modelled and not probed further**. Peach answers what its CS2 window already answers there. Documented
  only.

## Readings to verify against titles at M2

The approved goldens lock these in; if a title proves one wrong, the golden changes with a new
contact sheet (expected, not a regression):
- **The color RAM address offset** taken from Figs 10.2/10.4 (the register page's byte
  formulas disagree for mode 2).
- **The 16-bit sprite types' PR/CC/DC bit layout**, reconstructed from a garbled figure.
- **Extended color calculation (ST-058 Table 12.2)**, garbled in our copy; read as written in
  `vdp2/render.rs`.
- **RPRCTL is not modelled**: the rotation parameters are re-read from the table every line
  (exact unless a title rewrites the table mid-frame or relies on RPRCTL's latch).
- **The rotation parameters' fixed-point formats**, our reading of ST-058 Fig 6.2 (sign bits,
  fraction widths, the low 6 bits ignored; CLEAN-ROOM "Choices").
- **Quarter-reduction's map** (ST-058 Fig 4.16): read as NBG0 (NBG1) taking NBG2's (NBG3's)
  map registers as its lower two plane rows (CLEAN-ROOM "Choices").
- **Mosaic's area origin** (the display's top-left) and **the sprite framebuffer's rotated
  read** (parameter A's start and increments at 9 fractional bits, p.159).

## 68000 SingleStepTests

The 68000 copied from Plum (M5 pulled forward) passes every case of the pinned set: 127000/127000
by default (1000 a file), 317500/317500 with `PEACH_SST_FULL=1`, bus transactions included
(`peach-test/tests/m68k_sst.rs`). Exclusions: none.
