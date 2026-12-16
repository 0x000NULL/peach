# Sources

Peach is written from scratch. This file records every source used, every third-party crate and
its licence, every copy of house code, and every exposure. The rules are in `CONTRIBUTING.md`.

Most of the code is written by an AI coding agent. The lists below are the rules it worked
under: what it could open and what it could not. They cover what was read while the code was
written. What a model saw in training can't be checked the same way.

## Rules (2026-10-18)

- **Sega's Saturn hardware user's manuals are allowed** as reading-only reference for
  register-level hardware and interface behaviour: the Overview, SCU, SCSP, SMPC, VDP1 and VDP2
  User's Manuals, and the CD Communication Interface. Each section used is recorded below.
- **Also allowed, under the same rule:** the SH7604 Hardware Manual, the Boot ROM User's Manual
  ST-079B (interface documentation for the HLE BIOS; never the BIOS or a disassembly of it), the
  Disc Format Standards ST-040, Technical Bulletin #47 (Extended RAM Cartridge) and the Dual CPU
  User's Guide ST-202 (ignoring any sample code).
- **Never:** Sega's sample code and programs, the SBL/SGL/Program Library guides, the System
  Library User's Manual ST-162, the sound driver and sound tool manuals, the BIOS or any
  disassembly of it, and any collection that mixes the manuals with SBL/SGL source and samples.
  Nothing is copied from any Sega document.
- **Editions:** the English PDFs listed below; a machine translation of Sega's Japanese
  "Developer's Documentation Electronic Version Rel.2, v2.50, 1997-08-25" for cross-checks only.

## Reference documents

Kept in `tools/ref/sega` (gitignored). Page counts are the PDF's own page tree; the sha256 pins
the edition read.

| File | Title | Bytes | Pages | sha256 |
|---|---|---:|---:|---|
| ST-103-R1-040194.pdf | Saturn Overview Manual (temporary version 1) | 707231 | 67 | `0d44855f9ce5a62cbcd08895c1bf647b409651968c420c2b6a96399be1ce5a82` |
| ST-097-R5-072694.pdf | SCU User's Manual | 1702622 | 189 | `d56a86087f10c61d0bafaf5dfa0de134f92fe413e6e40f69a656df5192ccc8d3` |
| ST-210-110194.pdf | SCU Final Specifications: Precautions | 326397 | 14 | `7842694c3fb747a9db921ac73e2454741d960fe40c2289fc515a2cb2feb7abdb` |
| ST-077-R2-052594.pdf | SCSP User's Manual | 1534386 | 119 | `e4e02013a901d084b2e5156ce1035a5d85cda3857235443c3b4dca41244eba9c` |
| ST-169-R1-072694.pdf | SMPC User's Manual | 1090612 | 118 | `0c9585277fa052995b02df393671cb424875c00fbd3ef3899721b5e169a8c559` |
| ST-013-R3-061694.pdf | VDP1 User's Manual | 1650775 | 178 | `82c47bd988f774ce4cb849437a3040c6536d4aaf561a1ad8698a31ad5974583a` |
| ST-013-SP1-052794.pdf | VDP1 User's Manual Supplement | 238367 | 14 | `ef267ce551e303505836ac46d00be58286fc6a948e5ec324b643435ab1ccbf61` |
| ST-058-R2-060194.pdf | VDP2 User's Manual | 5183615 | 440 | `3de07da7cad665a07ab3671b31e6751a9dd5f407b05d75211b560ef886835d79` |
| sh7604.pdf | SH7604 Hardware Manual (Hitachi) | 2211720 | 633 | `262cfff2abec2fa0cef5c5475495d6a4da390eff107ed3a75575827467daab9f` |
| ST-079B-R3-011895.pdf | Boot ROM User's Manual | 247170 | 18 | `ee2c05e29091ab7aac76624612b1f2eabd17335e8590883d549ab2d7e3a8ea7b` |
| ST-040-R4-051795.pdf | Disc Format Standards Specification Sheet Ver. 1.0 | 436835 | 43 | `066dccf08feb72713f78d371dcaf749cf9aa9ed9264c51629c0fc85d5770f1d2` |
| ST-TECH-47.pdf | Preliminary Technical Bulletin #47 (Extended RAM Cartridge Manual) | 50821 | 8 | `e3a72f50e58600304bc7616648ad6345f550159bac0dcdfaa6679e4047211471` |
| ST-202-R1-120994.pdf | Sega Saturn Dual CPU User's Guide | 268262 | 12 | `d336737d41fe44d7389d4d9a707a1447264341581184178e1e0f67743d9727d6` |
| External_Specifications_-_Saturn_CD_Communication_Interface.pdf | ST-38-R1-121093, External Specification: Saturn CD Communication Interface (Tentative 4, 12/7/93; printed 1/10/94) | 2098934 | 60 | `09be4b8b6e71339edd3c8aff6d85f87e7ee3e5220e28df29403e3680373c8e28` |
| ST-TECH.pdf | Sega Saturn Technical Bulletins: a compilation of #1-#41 and SOA-1-SOA-12. **Not** the same document as ST-TECH-47 | 1375756 | 170 | `bf6c576cb63cb834009bcd64e4adfbe2783a33a6129d2b8a6e5c33b4c00b57cd` |
| hitachi/1995_SH1_SH2_Programming_Manual_3rd_Edition.pdf | Hitachi SH-1/SH-2 Programming Manual, 3rd edition (1995), 298 pp | 11452188 | | `9e204ecf45a49bc6f4eeb04731a8336911fe68a716610944805257ceff7bf445` |

ST-162 (which also carries the CD interface) is never read.

- **ST-38's form.** It describes the CD block (registers, interrupt causes, statuses, the
  selector/filter/partition/connector model, sector modes) through the CDC library's functions.
  It gives neither the registers' addresses nor the command encoding (CR1-CR4). Rules for its
  use:
  - Only the hardware model and the register semantics are used.
  - The library's function signatures, structures and examples are never used.
- **ST-TECH.pdf is read bulletin by bulletin.**
  - Allowed: the hardware and interface bulletins, under the manuals' rule:
    - #8, the CD Communication Interface update and errata (pp.11-18);
    - #9, the backup "block" (p.19);
    - SCU, VDP, CD-drive, peripheral and disc-format items such as #10, #12, #22-#24, #29,
      #33, #36, #37, #39, #40 and SOA-6.
  - Never read:
    - #19, #20, #21 and SOA-1 (GFS, the Program Library);
    - SOA-8 to SOA-10 (the SCU DSP tutorial, programmer's reference and demonstration program: sample code and assembler material);
    - SOA-12 (security codes: Peach never writes Sega's bytes).
  - Each bulletin used is listed in "Sections used" when it is first used.

Text copies (`*.txt`, `scripts/pdf-text.py` with pypdf) sit beside the PDFs for searching. Our own
notes distilled from them, each citing pages, are kept with them (gitignored). Motorola's M68000
PRM comes with the Plum copy (Plum's SOURCES).

### Sections used
One row per section as it is used: document, section and page, what it gave us.

| Document | Section | Used for |
|---|---|---|
| Hitachi Programming Manual | §6 instruction descriptions, pp.50-151; Table A.51 p.289 | every SH-2 instruction's operation, flags, state counts; delay slots (p.50, p.52), the slot PC-relative rule (pp.110-111, 118), DIV1 Example 4 (p.83), MAC saturation (p.102); cputest's expected values |
| SH7604 Hardware Manual | §4 exceptions, §5 INTC (Table 4.1, NMI p89) | exception order and stacking, vectors, interrupt priority and masking, interrupt-disabled instructions |
| SH7604 Hardware Manual | §7 BSC, §8 cache (Tables 8.3/8.4, pp.237-238) | the BSC key, the cache: 4-way, pseudo-LRU, write-through, purge/address/data arrays, two-way mode |
| SH7604 Hardware Manual | §9 DMAC, §10 DIVU (pp.308-309), §11 FRT (p.315), §12 WDT, UBC, SCI | the on-chip modules' registers and behaviour |
| ST-169 SMPC User's Manual | pp.13-16, 22-27, 44-53, 59-62, 72-76, 92 | register map, SF protocol, commands and durations, INTBACK status and peripheral data, RTC reset time, clocks |
| ST-202 Dual CPU Guide | pp.7-10 | the slave's start (entry at vector 64h, SSHON), VBR 06000400h / SP 06001000h, MINIT/SINIT capture signalling, cache-through sharing |
| ST-079B Boot ROM Manual | boot flow | the HLE boot's order of checks and loads (interface only) |
| ST-040 Disc Format Standards | pp.33-36 | IP.BIN placement (06002000h), default stacks, the first-read file |
| ST-210 SCU Precautions | No.01-36 (pp.4-14) | DMA legality, add values, the indirect table, held triggers, IST writes, Timer 0/1 line ranges, ARFEN/RSEL at power-on, PPAF read side effects |
| ST-097 SCU User's Manual | §1.3 register map, §2.1 DMA pp.16-26, §2.2 interrupts pp.27-33, §3.2-3.7 pp.41-89 | DMA modes, add values, update bits, start factors, DSTA; interrupt sources, vectors, levels, IMS/IST; Timer 0/1; A-bus and SCU control registers |
| ST-097 SCU User's Manual | §2.3 pp.34-38, §3.3 pp.51-54, chapter 4 pp.75-158 | the DSP: ports, block map, command list, operand execution, special processes, every instruction's encoding and flags (re-extracted from the PDF in layout mode, since the plain text garbles the bit tables) |
| ST-058 VDP2 User's Manual | §2.4 p.16, §3.1/3.4 pp.26-28/43-46, §4.1-4.10 pp.48-116, §5.1-5.2 pp.122-129, §7.2 pp.175-177, §9 pp.199-212, §10 pp.213-222, §11.1-11.2 pp.223-229, §13 pp.249-254 | the renderer: DISP/BDCLMD, color RAM modes, BGON, cells, characters, pattern names, planes, maps, bitmaps, display areas, scroll and coordinate increments, back screen, sprite types and priorities, palette/RGB dots, special function codes, priority, color offset (bit tables re-extracted from the PDF in layout mode) |
| ST-077 SCSP User's Manual | §2.2 Tables 2.1-2.3 pp.11-12, §3 pp.18-21, §4.1 Figs 4.1-4.7 pp.24-33, §4.2 pp.34-102, §4.3 p.103, §5 pp.106-107 | the sound CPU's clock and auto-vectors; the memory map and priorities; every slot and common register's bits (figures re-read from the rendered PDF pages, since the text loses them); KEY_ON, loops, EG states, DL/EGHOLD/LPSLNK, the sound stack and equation 4.1's generations, FM (MDL Table 4.17), TL/ALFO/PLFO scales, OCT/FNS, LFO rates and waves, the mixer's levels and pans (Tables 4.25-4.31), timers, interrupts and levels, DMA; the DSP's register map and field names (Figure 5.1, bit positions not given) |
| ST-169 SMPC User's Manual | p.13 (the clocks), the area code table | the PAL clocks, 26.6875 MHz (320) and 28.4375 MHz (352, CKCHG352); Europe PAL's area code Ch (M8 item 6) |
| ST-058 VDP2 User's Manual | p.17 (VRESO), p.23 (TVSTAT) | the 256-line mode, PAL only; TVSTAT bit 0, the PAL flag (M8 item 6) |
| ST-169 SMPC User's Manual | Table 3.2 p.50 | an INTBACK waiting for continue or break ends at V-blank-in ("time over"), clearing SF |
| ST-169 SMPC User's Manual | Table 1.1 p.3, pp.25-26 | the sound CPU held in reset at power-on, SNDON/SNDOFF, sound RAM kept through SNDOFF |
| ST-169 SMPC User's Manual | p.12 (OREG31), p.56 (SETTIME) | OREG31 = the command code from the start of processing; SETTIME's IREG0-6 layout (BCD year in two bytes, day of the week and month, day, hour, minute, second), applied to the RTC |
| ST-058 VDP2 User's Manual | p.85 (Fig 4.16, from the rendered PDF page), pp.117-119 (§4.11), pp.128-130 (Tables 5.1-5.2, ZMCTL), p.159 ("Rotation Read Out of the Frame Buffer") | quarter-reduction's map and its hidden screens, mosaic sizes and enables, the sprite framebuffer's rotated read |
| ST-013 VDP1 User's Manual | p.13 (8 bits/pixel), p.15 (rotated reading), p.37 (TVMR, Table 4.2) | rotation 16 and rotation 8, their framebuffer sizes, transparency off the framebuffer |
| ST-013 VDP1 User's Manual | p.22 | an all-zero framebuffer dot is transparent to VDP2 |
| ST-058 VDP2 User's Manual | §7.1 pp.172-174, §8 pp.180-197, §9.2 pp.204-212, §11.3 pp.230-231, §12 pp.234-247, §14 pp.256-260, pp.69-73, p.111 | line color screen, windows (rectangle, line, sprite; logic), sprite color calculation, line color insert, color calculation (ratio, add, special, extended, gradation), shadow, the pattern-name CC bit, BMPNA's BMCC |
| ST-058 VDP2 User's Manual | §2.1-2.5 pp.12-24 | TV modes, TVMD, EXTEN, TVSTAT, HCNT/VCNT layouts |
| ST-058 VDP2 User's Manual | §5.3 pp.131-141, chapter 6 pp.144-170, §4.7 pp.79-89, §4.10 pp.114-116, p.49, p.225, p.245, pp.280-288 | line scroll and vertical cell scroll; the rotation scroll screens: §6.1's coordinate equations, rotation parameter tables and their fixed-point formats, RPMD, coefficient tables (sizes, modes, MSB, line color data, KTAOF, CRKTE), screen-over processes and pattern names, the rotation map registers and planes A-P, RBG1 on NBG0's registers (bit tables re-extracted from the PDF in layout mode) |
| ST-013 VDP1 User's Manual | §1.1-1.2 pp.2-15, §2.1 pp.18-22, chapter 5 pp.60-67, chapter 6 pp.70-106, chapter 7 pp.110-132, chapter 9 pp.158-159 | parts drawn as lines with hole filling, color methods, framebuffer pixel data, the tables, every command-table word and command, precautions |
| ST-013-SP1 VDP1 Supplement | pp.1-7 | version 0/1 differences: EOS, high-speed shrink, pre-clipping |
| ST-TECH Technical Bulletin #9 (Size Value for Saturn Memory Manager) | p.19 | the "block": a file's size is (bytes + 32) / 64, rounded up (the "+ 32" a title adds before comparing BUP +0Ch's free bytes); sizes and free space need not add up per device (`bup.rs`) |
| ST-TECH-47 Extended RAM Cartridge | §§3-6, Tables 1-2, pp.1-2 | the cart's map (DRAM0/DRAM1 for 8 and 32 Mbit), the ID byte at 24FFFFFFh (5Ah/5Ch), the initialisation write, the "W" peripheral code that picks the cart (`cart.rs`) |
| ST-013 VDP1 User's Manual | chapters 2-4 pp.23-58 | VRAM tables, the command-table flow and jump modes, the system registers (TVMR, FBCR, PTMR, erase/write, ENDR, EDSR, LOPR, COPR, MODR), raster counts (Table 4.4) |

### Choices on ambiguities
Where the documents are silent or ambiguous, what we chose (none of it from another emulator):
- **PAL (M8 item 6; choices of 2026-10-28):** 313 lines a field, from ST-169's own arithmetic (the
  PAL clock / (1708 x 312.5) = 50.00 Hz exactly, rounded up as NTSC's 262.5 is 263; the 625-line PAL
  broadcast standard, a TV-signal standard, cited as corroboration only); 1708/1820 clocks a line as
  in NTSC; V-blank-in at the last visible line as in NTSC; a PAL machine only for a disc whose
  IP.BIN lists E and none of J, T, U (override: `PEACH_REGION`).
- **+0Ch's R6 + 10h = the store's free TB#9 blocks**, as + 14h (a choice, 2026-10-29): a threshold
  of 2 is observed, the unit isn't.
- **Open question, VDP1's FCT after a manual change with no CPU write** (FCT item, closed 2026-10-29
  at iteration 2). ST-013 p.38 says FCT "is updated internally at the time of frame change"; read
  with p.38's table, that leaves manual erase (FCM FCT = 1 0), which is what Peach does. p.39 says
  erase is "specified by writing". No page says what a cleared FCT does with no CPU write. Titles'
  design is mixed: iteration 1 found R-idle 1 disc, R-erase 7 + 2 partial, all in loading
  stretches; in iteration 2, of 7 steady windows, a no-erase reading removes blank fields on only
  one disc, and shows no leftover. Kept as is, unchanged. Reopen only on new evidence (a second
  steady disc blanking under R-erase, or a hardware reference), with a new plan.
- **VDP1's manual erase (FCM FCT = 1 0) erases the displayed buffer during the field after it is
  latched, while that buffer is shown, so it is erased at the next field change** (a choice,
  2026-10-29). ST-013 p.39 ("Erase (Manual Mode)"): "Erase/write of the display frame buffer is
  performed in the next specified field, and the display frame buffer is cleared", which doesn't
  say before or during that field's display. Table 4.3(a) p.41 (the manual-mode example, "20
  frames/sec", re-extracted in layout mode) marks frame buffer 0 "Display", "Display", then
  "Display and erase/write" over the three fields of a change, an erase and a change: read with its
  rows as fields and each setting taking effect in the next row, as its 1-cycle rows read, the
  erased buffer is still displayed in that field, as 1-cycle mode's is. Observed need: a title
  writes FBCR 3 and 2 in turn. Checked by vdp1fb.
- **SETTIME's day of the week follows the date** (IREG2's high nibble is not kept; p.56 calls data
  that doesn't exist "undefined"), and a date before the cold-reset time (1993-12-31 23:59:59)
  leaves the clock as it was.
- **The backup library's start call leaves device 0 present** (a choice, 2026-10-29): 1 in device
  0's halfword at R6 + 0. Titles are observed acting only on zero or non-zero; the internal backup
  RAM always exists.
- **Delay-slot PC-relative**: a PC-relative load in a slot uses the branch target + 2 as PC
  (the manual's p.111 wording, checked by cputest).
- **SLEEP**: the PC saved by an interrupt that wakes a SLEEP is the next instruction's.
- **MAC.W with S=1** saturates MACL to 32 bits and leaves MACH; **MAC.L with S=1** saturates
  at 48 bits.
- **DIVU overflow**: DVDNTH unchanged; the quotient saturates to 7FFFFFFFh/80000000h, also
  with OVFIE=1.
- **Master VBR 06000000h** after boot: inferred from the slave's 06000400h (ST-202 p8).
- **The slave is entered directly** at the address in its vector 64h after SSHON, not through
  an interrupt.
- **First-read file**: the root directory's first record after `.` and `..` (ST-040 p35-36).
- **Work RAM-H mirrors** through 06000000h-07FFFFFFh; **wait states** per region are
  approximate until timing tests exist.
- **Dual-CPU ordering**: `docs/M1-SYNC.md` (our design, from first principles).
- **Screen timing**: 1708 clocks a line and 263 lines an NTSC field are documented (VDP1
  manual Table 4.4, ST-210 No.30); 1820 in the 352 modes is taken from Table 4.4's 352 row and
  agrees with No.31's Timer 1 range. Chosen: H-blank-in after the active dots; V-blank-in at the start of the
  first line past the visible height; V-blank-out at the start of the field's last line (No.30's
  Timer 0 table). TVSTAT ODD reads 1 (no interlace yet).
- **SCU interrupts**: the master taking an SCU interrupt clears its IST bit (the manual is
  silent; No.07 forbids writing IST, so acceptance must clear it). IST writes still clear on 0
  (p.75). Equal levels go by Table 2.1's order. The slave gets no SCU interrupts (no permitted
  document wires them). VER reads 0 (no document gives it).
- **Timers**: T1MD's TENB gates both timers' interrupts; a Timer 1 count that would end past
  the line never fires (No.31); T1S = 0 counts 512.
- **VDP1 frame change**: at V-blank-out (p40: erase/write ends and the frame changes at the
  end of V-blank); the buffer leaving display is erased then in 1-cycle and manual-erase modes;
  drawing runs whole at its start and its end (CEF, sprite-draw-end) follows an estimate. A
  byte write to a VDP1 register is ignored, a long one taken as two words.
- **VDP1 drawing** (each in `peach-core/src/vdp1/draw.rs`'s module note; the quadrangle coverage
  rule written out whole in docs/VDP1.md and tested against the renderer): a segment has
  max(|dx|,|dy|)+1 points rounded half up; line i of n takes character row i·H/n, point k of p
  column k·W/p; quadrangle lines fill the diagonal-step hole with the new pixel's color, polyline
  and line do not; end codes count sampled texels; high-speed shrink applies when a line is
  shorter than the character and forces even/odd columns by EOS, ignoring end codes;
  pre-clipping only changes the time; a flip mirrors the zoom point; prohibited codes draw
  nothing (color calc 5 draws as replace); 8-bit buffers write the low byte with no color
  calculation; MSB ON at 16 bits sets only the MSB; double interlace draws lines of DIL's parity
  at Y/2; clip and local registers persist between drawings, power-on whole 512 x 256 and (0,0);
  time is 16 cycles a command (+5 with pre-clipping), 1 a pixel, 6 under shadow or
  half-transparency; half-transparency over an MSB-0 pixel replaces, shadow leaves it.
- **VDP2 rendering** (`peach-core/src/vdp2/render.rs`'s module note): the color RAM offset is
  added to the top 3 bits of the 11-bit address (Figs 10.2/10.4; the register page's byte
  formulas contradict them for mode 2); modes 0/2 drop address bit 10 (1024 entries, mode 2
  entries 32 bits); the 16-bit sprite types' PR/CC/DC bit positions reconstructed from the
  garbled figure's label order and Fig 10.1's widths (types 2-7 have SD at bit 15); an 8-bit
  framebuffer with type 0-7 is read as type +8; the 1-word pattern-name supplement mapping
  reconstructed from Table 4.6 and Fig 4.10; plane size 10b taken as 2x2; sprite x maps 1:1 to
  the screen at every width; VRAM always 4 Mbit. The HLE boot sets NBG0/NBG1's coordinate
  increments to 1.0 (power-on 0 is unusable; the boot ROM's end state is undocumented).
- **SMPC INTBACK**: a continue (CONT toggled) brings the next peripheral block 300 us later,
  like the status phase; all of both ports' data fits one block (NPE = 0); a peripherals-only
  INTBACK reports at its command time rather than waiting for V-blank-out; the PAD interrupt
  (IST bit 8) is not raised (no permitted document says what raises it in SMPC mode).
- **VDP2 line timing**: each visible line is drawn at its own H-blank-in from the registers,
  VRAM, CRAM and displayed VDP1 framebuffer as they are then; the picture shown is the last field
  completed at V-blank-in; a resolution change takes effect at the next field's line 0.
- **VDP2 windows, color calculation, shadow** (each marked "Choice" in render.rs): the line
  window lead address `((LWTAxU & 7) << 16 | LWTAxL & FFFEh) << 1`, entries per display line in
  the rectangle registers' units; an exclusive hi-res window end covers both dots; a sprite dot
  with only bit 15 marks the sprite window, else a transparent shadow (TPSDSL) or transparent;
  the sprite transparency window hides its shadow too; SPCCCS 3 on palette sprites tests the
  CRAM color's MSB; missing sprite ratio bits read 0; "normal mode" is HRESO 0-1 (Table 12.1
  limits elsewhere); Table 12.2 (garbled) read as written in the code; gradation replaces the
  second image when its screen is top or second, a missing neighbour counts as the dot; line
  color insert off under gradation; color offset follows the top
  image and applies to the blend, shadow halves after it; the sprite shadow halves the sprite
  regardless of SDCTL; a priority-0 shadow sprite casts nothing.
- **VDP2 rotation and line scroll** (each marked "Choice" in render.rs): the rotation
  parameters are computed from the table each line with Vcnt = the display line and Hcnt = the
  dot; RPRCTL's once-only reads of Xst/Yst/KAst are not modelled (they need a latch outliving the
  line); products keep 16 fractional bits, rounded toward minus infinity, and a map coordinate is
  the floor of X and Y; the fixed-point fields are read at the bit positions of Fig 6.2 (Xst/Yst/
  Zst sign at bit 28, dXst/dYst/dX/dY bit 18, A-F bit 19, P/C a 14-bit word, Mx/My bit 29, kx/ky
  bit 23, KAst unsigned, dKAst/dKAx bit 25; fractions' low 6 bits ignored); coefficients are read
  per dot whenever dKAx is not 0, without checking the RDBS coefficient bank; in color RAM a
  2-word coefficient address wraps in the 800h bytes; screen-over 01b with a bitmap repeats the
  area; R1ON without R0ON shows nothing; with RBG1 the normal screens are not drawn; the line
  color data comes from RBG0's coefficient at the dot even where the dot is transparent. Line
  scroll intervals are in the picture's lines (448 of them in double-density interlace, p.138);
  a vertical line scroll value is the
  block's first line's coordinate, later lines in the block adding the vertical increment; the
  vertical cell scroll's cells are the display's 8-dot columns from its left edge, and a
  vertical line scroll and a vertical cell scroll add.
- **CD-DA to the SCSP** (docs/CD-BLOCK.md "CD-DA", docs/SCSP.md "Mixing"; ST-077 Table 4.31 and
  Fig 4.56, TB#2). CD-DA plays at 75 sectors a second whatever the read speed. EXTS0 is the left
  channel, EXTS1 the right. Audio sectors bypass the buffer and its full flag. The queue to the
  SCSP is two sectors deep.
- **VDP2 double-density interlace** (ST-058 §2.2 p14, p17, p23, Table 2.4 p24, Table 8.2
  p183, pp.117-119, 138, 172, 175, 184; lib.rs, vdp2/mod.rs, render.rs). The manual gives the
  field flag but not which field scans which lines: the odd field scans the picture's even
  lines (0, 2, 4, the tables' "1st, 3rd" lines) and the even field its odd ones. Every field is
  263 lines, interlaced or not. ODD alternates at each field start in either interlace mode
  and is 1 without. The shown frame in double-density interlace is the last two fields woven
  (each field draws its lines over the last's); single-density interlace draws as
  non-interlace. VDP1's framebuffer is one field's lines to VDP2 whether VDP1 draws in double
  interlace or not (untested: no title seen mixing them).
- **VDP2 reduction, mosaic and the sprite rotation read** (marked "Choice" in render.rs).
  - Fig 4.16 (p.85), legible once the PDF page is rendered, draws NBG0's planes A-D above
    NBG2's (NBG1's above NBG3's) in one 2-across, 4-down block. We read that as: with
    N0ZMQT/N1ZMQT the map is 2 planes across and 4 down, and NBG2's (NBG3's) map registers give
    the lower two rows. The map offset applies to all eight planes. This fits the text's ban on
    2x2-page planes, since the 11-bit scroll covers a 4-plane-high map only with 1-page or
    2-page planes. The text's "the map size ... become normal" does not settle it either way.
  - Horizontal increments outside Table 5.1's range for the ZMCTL setting are used as set (the
    manual only says not to set them).
  - Table 5.2's hidden screens apply whether NBG0/NBG1 is on or not, as p.61's limits already
    do. A color count deeper than 256 with half-reduction counts as 256.
  - Mosaic areas are counted from the display's left edge and top line. A dot shows its area's
    left column, sampled whole: the coefficient and line color data come from there too. The
    vertical size makes the area's lines use the area's top line's scroll and line scroll
    values. The vertical cell scroll is off for a mosaic NBG0/NBG1. The rotation screens are
    horizontal only, and RBG1 takes N0MZE. Interlace is not modelled.
  - Rotated sprite reads happen whenever VDP1's TVMR is in rotation 16 or 8 (TVM 01xb),
    whatever BGON says. They use rotation parameter A's Xst/Yst, dXst/dYst and dX/dY only (no
    viewpoint, matrix, zoom or coefficients, p.159). The table's 16-fraction words lose their
    low 7 bits, to 9 fractional bits. The line's left end wraps in 20 bits and the increments
    in 12. Positions are floored. Positions off the 512x256 (rotation 16) or 512x512
    (rotation 8) framebuffer are transparent (VDP1 User's Manual p.15).
- **SCU DMA**: data moves when the transfer starts; its end interrupt follows after an
  estimate (a read and a write per long word at the bus's wait states, B-bus writes as two
  16-bit writes). A count of 0 is the largest (1 MB / 4 KB). An indirect table's counts are 20
  bits at levels 1-2 too: ST-097 limits only the D1C/D2C registers to 12 bits, and a 23000h-byte
  picture moved with one level 1-2 table entry was observed at run time (2026-10-19). Write add
  001b off the B-bus moves long words like 010b. Direct transfers reading VDP2 or work RAM-L, or
  writing the A-bus or work RAM-L, raise DMA-illegal and move nothing; indirect ones never do
  (No.24). DSTA's bus-access flags are not modelled.
- **CD-DA sectors are not buffered**: a play over an audio track feeds the audio output, not
  the CD device's filter (ST-38 is silent: its play functions are "standardized" for CD-DA and
  CD-ROM). Determined at run time (2026-10-20): with CD-DA sectors buffered, a title that starts
  its music with the CD device still connected to filter 0 later ran those sectors as data and
  faulted; unbuffered, it reads its file and goes on.
- **Interrupts nobody set a handler for are ignored** (logged once, RTE); exceptions still park.
  The documents don't say what the boot ROM leaves in an unset vector. Determined at run time
  (2026-10-20): a title unmasks SCU sources with no handler set for H-blank-in and the sprite
  draw end (HLE-BIOS.md).
- **BUP +0Ch fills only its free-bytes field.** R6 + 0Ch is the device's free space in bytes,
  determined by value variation (the bound R5 + 32, byte-exact and unsigned; re-derived
  2026-10-28 by method 2, see the BUP section's narrowing), with the "+ 32" from Technical
  Bulletin #9 ((bytes + 32) / 64 blocks, rounded up). The value is the store's free bytes under
  Peach's own layout (the bulletin says a device's "Memory Available" need not match the sum of
  the sizes, and gives no formula). R6 + 14h was left unset until understood (2026-10-20); from
  2026-10-28 it is **a CHOICE**, not an observation: the store's free space in TB#9 blocks (free
  bytes / 64, 1FFh in an empty store). Observed by method 2 only that three titles read it once
  and act on zero or not, and that one save point treats 1 to FFFFFFFFh alike. The start call's
  device halfwords stay unset (only zero / non-zero seen). TB#9's formula fits two titles' own
  numbers exactly (99Fh bytes, 39 blocks; 4FCh, 21); a third title's R5 of 400h would give 17,
  not its 16, so its R5 is probably not its file's size (not resolved).
- **06000330h/06000334h, the semaphores** (2026-10-28; ruled): observed only by value variation of
  R0 at the service boundary and the services called next (no PC or register stream): three titles
  poll 06000330h(n) until non-zero and then call 06000334h(n). The slot mapping (acquire / release)
  is an observed hypothesis matched by shape with ST-079B p8's "Simple semaphoring"; no allowed
  document gives the slots or their form. **Choices:** one bit per number shared by both CPUs, all
  clear at power-on, a clear bit answering 1 ("C1"), selected over "C0" by the titles'
  acquire/release counts.
- **06000304h, the interrupt routine reference** (2026-10-28; ruled): observed only by value
  variation of R0 at the service boundary (0 jumps to 0, 1 faults at 3, the function the title set
  runs on). The slot mapping is an observed hypothesis matched by shape with ST-079B p8. The answer
  for an unset interrupt is a callable stub that logs and returns to PR (an observed contract,
  2026-10-28): service-boundary arguments (06000304h(4Bh), then SYS_SETSINT(4Bh, that answer)), the
  trap's return as a function by value variation of the answer, and 11 census discs that re-install
  the answer for 4Bh the same way (service log only). 06000314h's reading (a CPU vector's handler)
  is not separated by any title and is not modelled.
- **The boot's on-chip vectors** (2026-10-28; ruled): VCRC's output-compare half 65h and VCRWDT's
  WITV 68h, observed from titles by their vector use only:
  - each installs its handler at that vector number (06000310h's arguments at the service boundary,
    or a data write to its own vector table with a PC label), then enables the source;
  - a data watch of the on-chip registers shows that none writes VCRC or VCRWDT.

  OCI 65h: five titles (one on its slave). WDT 68h: two titles. The slave's WDT value is a choice
  (unobserved). The SH7604 Hardware Manual's reset values (0) stay for the rest.
- **06000310h with R5 = 0 on an SCU vector keeps the dispatcher** (2026-10-28; ruled): observed by
  service-boundary arguments (the order SYS_SETSINT(4Bh, f), 06000310h(4Bh, 0)), a CPU data watch of
  the vector table (no title writes it) and value variation (restoring the dispatcher's entry runs
  f: two of three titles' flags clear). An observed hypothesis: what the BIOS writes for R5 = 0 is
  not documented.
- **0600026Ch's return state** (2026-10-28; ruled): observed by service-boundary arguments
  (06000340h(BFFFh) directly before 0600026Ch(BFFFh) in two titles; FFFFFFFFh in others) and value
  variation of the masks on return (only restoring both IMS and the SR mask restarts the titles'
  loops). What Peach saves and when is a choice of ours; the BIOS's mechanism is unknown. The call
  itself stays closed as "returns normally, result unused".
- **A CD block soft reset raises ESEL** (40h in HIRQ), as the selector reset (48h) does. ST-38
  says a soft reset re-initialises the selector information but names no HIRQ flag: our
  inference by analogy with 48h, recorded as a choice. Determined at run time (2026-10-20): after
  0401h a title polls HIRQ for 40h.
- **SCU DSP** (each noted in `peach-core/src/scu/dsp.rs`): one instruction per 14 MHz bus cycle
  (2 system clocks); JMP, MVI to PC and BTM take effect after the next instruction, END/ENDI at
  once; LPS repeats the next instruction LOP+1 times; within one instruction every part reads
  the state from before it, X and Y write before D1 (D1 wins), each CT counts once and a D1 write
  to a CT wins; ALU NOP keeps the output and flags; 32-bit ops leave the output's high 16 bits =
  ACH; SUB's C is the borrow; ADD/SUB overflow at 32 bits, AD2 at 48; V is sticky until PPAF is
  read; a D1 write to PL leaves PH; ALH is sign-extended from 16 bits; unassigned codes do
  nothing; DMA runs inside its instruction (T0 reads 0 between instructions); RA0/WA0 are
  long-word addresses, add values count longs on the A-bus/work RAM and 16-bit units on the
  B-bus; with hold the addresses and TN0 keep their values; a count of 0 moves nothing; DMA into
  program RAM loads from 0; port writes are ignored while running; RAMs power on as zero.

- **The SCSP** (2026-10-18): every choice where ST-077 is silent (the EG's rate law, attack curve
  and key scaling; MVOL's curve; the FM shift's clip; the timers' prescaler; the noise
  generator; the DMA's timing; MIDI with no port; the 68000's map mirrors) is ours and listed in
  `docs/SCSP.md`. The DSP is storage only (2026-10-18).

## Observed from titles

Observing what a title does at run time is allowed, under the same rule as Mango's, and recorded
per case. Observation means the device command streams, service-boundary arguments and results,
data reads (a reading PC as a location label only), value variation and what the title draws;
never the title's instructions.

- **IP.BIN header layout** (M0), from the exit discs' first sector: the hardware id
  `SEGA SEGASATURN ` at 00h (16 bytes), the maker id at 10h (16), the product number at 20h (10),
  the version at 2Ah (6), the release date at 30h (8, YYYYMMDD), the device information at 38h (8,
  `CD-1/1  `), the area codes at 40h (10, letters then spaces), the peripherals at 50h (16), the
  game name at 60h (112), and big-endian longs at E0h (IP size), E8h and ECh (the master and slave
  stacks, 0 = default), F0h (the first-read address) and F4h (the first-read size, 0 = default).
  To be checked against ST-040.
- **BIOS services** (2026-10-18), determined at run time (`--trace-services`: registers at the
  service call; `--trace-insns`: PCs as locations). Audited 2026-10-28 on the amended line below:
  every fact here is a service boundary's registers or a PC as a location, so they stand.
  - Titles reach the services through slots in work RAM between the master's 128-entry vector
    table and the slave's (06000260h is read; 06000300h, 06000340h, 06000344h and 06000310h are
    called).
  - **06000300h is SYS_SETSINT** (R4 = an interrupt number, R5 = a function), matched by shape
    with ST-202 §4.3's `SYS_SETSINT(164H, EntryFunc)`.
  - **The handlers return to PR, as functions**, not from the exception (the PC after the handler
    is the PR it holds, with SR left at mask 8 and the exception frame still stacked). So the BIOS
    calls them as functions, and Peach's dispatcher does the same (`bios::DISPATCH_SAVED`).
    Rechecked 2026-10-21 from the PC stream alone: in 26 returns from three handlers the PC went to
    the dispatcher's return trap, the PR each was called with, every time.
  - **06000340h sets the SCU interrupt mask**: R4 = BFFFh, IMS's all-masked value.
  - **06000344h changes the SCU interrupt mask**: taken as AND R4, OR R5; not yet
    distinguishable from "set".
  - ST-079B p8 lists these services by purpose only.
  - **06000310h** sets a CPU vector's handler, matched by shape (vectors 4, 6, 9, 0Ah and 0Ch, the
    SH7604 §4 illegal-instruction and address-error vectors; 20h, 30h and 94h).
- **The first-read fallback's reason** (2026-10-18): a disc's IP code (ST-040 §4.4: Sega's security
  code, which draws the licence screen) calls BIOS-internal routines through pointers in the BIOS
  ROM's page at 000005E4h-000005ECh, which no permitted document describes. Every pointer there now
  leads to a logging trap that returns 0, so every exit title runs its own IP (`bios::ROM_ENTRY_FIRST`).
- **The CD block's wire format**: every fact is in `peach-core/src/cdb/regs.rs`, each with its
  observation. That file is the isolated table the rule asks for. **Standing rule (2026-10-21):
  our own programs never use the regs.rs table.** The committed MIT programs (tests/roms) stay free
  of title-observed values; the table stays inside the emulator, isolated, never in anything we
  ship as our own program. So no own program drives the CD block: their CD coverage is the boot's
  first read.
- **Standing rule (2026-10-21): a title's code is never decoded, at run time or statically.** Its
  own code and a linked library's cannot be told apart, so all of it is treated as possibly library
  code: runtime observation means PCs, register and memory values as the code runs, the device
  command streams and the interrupt status, never the instructions themselves.
  `peach-test --trace-insns` records PCs and registers only (its opcode column reads `----`);
  `--trace-opcodes` records opcodes for our own test programs only.
  - **Amended (2026-10-28).** A PC as a LOCATION is fine: where execution is or returns to, loop
    membership, counts, a label on a data access. Registers and PCs stepped to reconstruct what
    individual instructions do (compares, tests, addressing modes, branch conditions) are not,
    whether the code is a title's or a linked library's. So `--trace-insns` keeps a title's PC at
    every step but its registers only at a trap or service boundary (a step in Peach's ROM, or the
    first step back out of it); `--trace-opcodes` (our programs only) keeps them all (`boot.rs`
    instruction_trace_keeps_registers_only_at_boundaries). Every note resting on a register stream
    was audited the same day: the withdrawn facts are marked WITHDRAWN 2026-10-28 where they stood.
  - **`peach-test --trace-io FROM`** (2026-10-28): a bus trace of the devices' registers (counts per
    address, the last value read, the reading PCs as labels) and each CPU's PC-location counts, no
    registers: inside this rule (`peach-core/src/io_trace.rs`).
- **The slave's entry slot** (2026-10-18), determined at run time (`--trace-services
  --trace-smpc`): between SSHOFF and SSHON a title calls 06000310h with R4 = 94h and its slave
  code, so the long lands at 06000250h; the slave's boot takes its entry from there (HLE-BIOS.md
  "The slave's start").
- **The backup library (BUP)** (2026-10-18, under the same runtime-observation rule as the CD
  block): no permitted document gives its interface (ST-079B refers to the Backup Library User's
  Manual, a Program Library guide), so it is learned from runtime traces only: each entry's
  arguments and how the caller uses the result. No reading of library code, and no general
  knowledge of the SDK's backup API. The isolated table is `peach-core/src/bup.rs`; the data lives
  in the backup window, which the frontend keeps in the shared `internal.bup`. Our layout of that
  window is ours only while no title reads it raw: a title seen doing so fixes the layout, observed
  the same way (`peach-test --cpu` prints the window's access counts). Which titles go through BUP
  and which read raw is recorded in HLE-BIOS.md.
  - **Narrowed (2026-10-28).** A PC/register stream of executed instructions (stepping registers
    after a trap) is a way of reading code: it falls under the 2026-10-21 rule and is **outside**
    this one. The `PEACH_TRACE_AFTER_BUP` experiment is deleted from peach-core. Allowed: trap
    arguments and results; data reads of the buffers (a reading PC logged as an address label only,
    never followed or listed in sequence); value variation; what the title draws. Facts that rested
    on a PC stream are marked WITHDRAWN 2026-10-28 in HLE-BIOS.md, each re-derived this way or
    dropped. R6 + 0Ch (free bytes) stands on method-2 evidence (the trap argument R5, one labelled
    read, value variation, re-run 2026-10-28); its units are Technical Bulletin #9's "+ 32" (p.19)
    and ST-079B's "Memory available" (p.10), in bytes.

### The SCSP DSP's microword layout

ST-077 gives the DSP's controls and their widths (Figure 5.1, p.106: TRA 7, TWT 1, TWA 7, IRA 6,
IWT 1, IWA 5, XSEL 1, YSEL 2, YRL 1, RSEL 1, ZERO 1, NEGB 1, CRA 6, SHFT 2, FRCL 1, ADRL 1, ADRGB 1,
NXADR 1, TABLE 1, MASA 5, NOFL 1, MWT 1, MRD 1, EWT 1, EWA 4 = 60 bits, with one label possibly a
61st bit) and MPRO's 128 steps of 64 bits (Figure 4.6), but no bit positions. Route B tried to
infer the positions from the program words titles upload, under rules fixed and committed before
any data was taken:

- **Input:** runtime dumps of 100700h-100BFFh only (COEF, MADRS, MPRO), as the 68000 left them;
  never the 68000's program, sound RAM's code or any SDK material, never a decode of the 68000's
  instructions. Dumps went to temp only and were deleted after; only counts and the inferred
  layout could be committed.
- **Rules:** a candidate layout places each field as a contiguous bit range; it passes a title when
  every placed field is set in some step (R0), IRA stays within the 50 inputs when IWT is clear
  (R1), the memory-address fields appear only with MRD or MWT (R2, at most 1% of steps), and every
  MASA used with MRD or MWT addresses a non-zero MADRS entry (R5, at least 95%). A field is settled
  only when every passing candidate agrees on it across at least three titles with a program. The
  search (`peach-test`'s `dsp-census`) splits by rule and is exhaustive, never sampled.
- **Round one (2026-10-21): no verdict.** Only two titles had a non-zero MPRO at the registered
  dump points, under the three needed; 15 bit positions were never set, so the unused-bit count
  placed nothing.
- **Round two (2026-10-21/26): no candidate.** A seeded random sample of 40 titles (seed 20261021)
  plus two scripted in-game points was screened for whether MPRO, COEF and MADRS were written (one
  bit per field, never contents); 5 had a program and were dumped as registered. No placement of
  MASA and {MRD, MWT} passed every title, so no field was settled. Nothing was analysed or changed
  after the counts.
- The DSP stays storage-only; nothing from either round entered the model. A layout from an
  allowed document, if one is ever found, is checked against the rounds' dumps under the same
  rules and never adjusted to fit them.

A fixed four-value variation of one vector word a title polls (00000000h, FFFFFFFFh, 00003A7Eh,
06080000h; one run each, no search, positions only) was likewise registered before its first run
(2026-10-26).

## House code copied

| From | Commit | Files | Into | Changes |
|---|---|---|---|---|
| Fig | `72e8913` (last change to these files; Fig HEAD `6c8cc42`) | `fig-core/src/disc/cue.rs`, `iso9660.rs`; `mod.rs` and `testdisc.rs` adapted | `peach-core/src/disc/` | Saturn discs are Mode1: Fig's PlayStation licence-region reader dropped, testdisc builds Mode1 with an IP.BIN in the system area |
| Fig | `72e8913` | `fig-test/src/chd.rs` | `peach-test/src/chd.rs`, moved 2026-10-21 to `peach-chd/src/lib.rs` | crate names; the caps check below added |
| Orange (from the launcher's `probe.rs`) | `a609d46` (Orange HEAD `27bd23e`) | `orange-core/src/disc/chd.rs`: `within_caps` and DISC-PROBE's three caps | `peach-chd/src/lib.rs` | generic over `Read + Seek`; called by `open_chd_reader` before the decoder |
| Fig | `844926a` (Fig HEAD `6c8cc42`) | `fig-ffi/src/lib.rs`: the crate's shape (`with_ref`/`with_mut`, poisoning, `give`, the status helpers), the Catmull-Rom resampler | `peach-ffi/src/lib.rs` | Peach's calls and types (docs/ffi-v1.8.md); the resampler fed by the SCSP's sample count instead of the CPU's cycles, two samples late |
| Orange | `16ee959` (Orange HEAD `27bd23e`) | `orange-ffi/src/lib.rs`: `FbStatus` with `ErrIo`, the `FbFile` callback reader, `put_str`, `game_id`'s folding, the sheet-text test | `peach-ffi/src/lib.rs` | short reads per v1.8 (legal at EOF), `ss-` in place of `dc-` |
| Pear | `f4efab6` | `pear-core/src/gpu3d/mod.rs`: `performance_cores` | `peach-core/src/vdp2/worker.rs` | none (the VDP2 worker calls it, v1.8 rule (b)) |
| basket | `4f7b3f1` (basket HEAD `aabe99c`; MIT, ours) | `testdata/disc-probe/error-truncated.chd`, `error-hunk-cap.chd` | `peach-ffi/tests/disc-probe/` | none (the read-error fixtures v1.8's tests name) |
| Plum | `0bb9cfb` (last change to these files; Plum HEAD `8456ca6`) | `plum-core/src/cpu/m68k/{mod,decode,exec,disasm}.rs` | `peach-core/src/m68k/` | the serde derives under `savestate` dropped and Peach's rustfmt applied (import order); one `crate::fields!` line per struct for Peach's save states (2026-10-18), in their place; nothing else. Its sources (the M68000 PRM and User's Manual, the SingleStepTests data) are in Plum's SOURCES |
| Mango | `6aadb82` (last change to the file; Mango HEAD `57e9818`) | `mango-core/src/state.rs` | `peach-core/src/state.rs` | the magic, version 1, a 32-byte game id (IP.BIN product/version/device + a title hash), fixed-length `Box<[u8]>`/`Box<[u16]>` memories and `Box<T>`; the `fields!` macro and section format unchanged |
| Plum | `8456ca6` | `plum-test/tests/singlestep.rs`, `scripts/sst-pin.txt`, the m68000 part of `scripts/fetch-tests.*` | `peach-test/tests/m68k_sst.rs`, `scripts/` | PLUM_ to PEACH_ names, crate paths |
| Mango | Mango main `78fc2bc` (the working tree of 2026-10-18; Mango's frontend is Starfruit's port) | `mango-frontend/src/{affinity,app,brand,config,debug_ui,glue,input,main,pixels,render_tests,runner,settings,window}.rs`, `screens/{game,library,mod,settings,states}.rs`, `assets/drawings/{tv-library,pencil-ring}.svg` | `peach-frontend/` | the Saturn in place of the GameCube: `glue` over `Saturn` (the picture, `PECH` slots with Mango's lz4 body tags, the backup RAM by comparison, the region, `SaturnPlatform` on IP.BIN), `input` for the two SMPC ports (the Saturn pad and the 3D pad as the analog device, the SMPC's bits), the game window's fixed 4:3 rectangle, Settings' port, region, worker and slice rows in place of the renderer, scale, JIT and shader cache, `render_tests` with pending hashes; the renderer, rumble, memory card and bench code dropped. New: `bup.rs`, the Saturn pad drawing, the 16 px sprites (from Peach's `-small` mark). Peach's brand rules: basket-ui's spot redrawn in Ink/Cream (`brand::PAPER`/`NIGHT`) and the drawings' red accents in ink, so red is only the mark's stone; Mango's pixel face (`overlay/`) not kept, the headings in the UI's Display type |
| Starfruit | Starfruit main `f4eeb33` | `starfruit-frontend/src/sound.rs` | `peach-frontend/src/sound.rs` | none (the SCSP's 44.1 kHz in, `config::AUDIO_RATE` out) |

## Patents (ruling 2026-10-21)

US/EP patents assigned to Yamaha or Sega on the Saturn's sound hardware, body text and figures
only, read on Google Patents (patents.google.com, the patent's own page), the assignee checked
on that page; nothing assumed to carry over from other chips. Each row is logged before anything
from it is used.

| Document | Assignee (checked) | Inventor, priority | Read | What it gives on the DSP |
|---|---|---|---|---|
| EP0675481A1 "Tone signal generator having a sound effect function" (EP95104336A) | Yamaha Corp | M. Kurata; JP 1994-03-31 | whole text, 2026-10-21 | a DSP running "256 steps of the program stored in a micro program memory 40"; inputs MIXS 16 words, EXTS 2, MEMS 32; coefficient registers 45/46 and selector 47, selector 48 into multiplier 49, adder 50, a 1-clock delay 51, a shift circuit 52 ("set externally"), TEMP-RAM 53, selector 54 (delay, TEMP or 0); a DRAM ring buffer addressed by "DRAM address generator 44", delays "from 10 ms to 1 s". **No microinstruction fields, widths or bit positions; no datapath widths; no address arithmetic** |
| US5869781A (same title; continuation of 08/414,193) | Yamaha Corp | M. Kurata; JP 1994-03-31 | whole text | as EP0675481A1; FIGS. 9A/9B register configurations (input combinations), not an instruction format. **No layout** |
| US5741991A "... and efficient memory access" | Yamaha Corp | M. Kurata; JP 1994-03-31 | whole text | as above (256 steps, MIXS/EXTS/MEMS, address generator 44). **No layout** |
| EP0675483B1 "Tone signal generator" | Yamaha Corp | M. Kurata; JP 1994-03-31 | whole text | the slot side (a 16 x 9 register area per channel, KB at bit 11 and KX at bit 12 of the first row; SA, LSA, LEA), nothing of the DSP. **No layout** |
| EP0675482B1 "Tone signal generator having a sound effect function" | Yamaha Corp | M. Kurata; JP 1994-03-31 | whole text | as EP0675481A1, plus Fig. 5's DRAM map with a "DSP ring buffer" area (no addresses). **No layout** |

Not used for anything. The family's "256 steps" differs from ST-077's 128 (Figure 4.6): these
documents may describe another member of the family, so nothing in them is taken as the SCSP's.
Route B's pre-registration is unchanged. US5677504A (the slot-side relative of EP0675483):
not read. EP0947979B1/A2 (Yamaha Corp; Kurata; JP 1994-03-31): abstract only, read
2026-10-21: level-monitored memory-access stop and the attack-to-next envelope phase change at
the end address, nothing of the DSP, so its body is not read.

One targeted search round (2026-10-21; Google Patents and USPTO domains only; Yamaha or Sega,
1993-1997, DSP/effect/microprogram terms): hits beyond the family above, bibliographic data
only, no body opened: US5567900A "Electronic tone generator system with CPU and DSP" (Yamaha
Corp; I. Higashi; JP 1993-06-15; abstract: a CPU and a DSP sharing one memory on one chip
through an access controller and a CPU wait signal); Sega's hits were speech, voice
recognition, vibration and cabinet designs, none on its sound DSP.

## Test suites

| Suite | Licence | Author | Ruling |
|---|---|---|---|
| StrikerX3/saturn-tests | MIT | StrikerX3, Ymir's author ("to help develop a Sega Saturn emulator") | **Not used** (emulator research behind its expected values) |
| buhman/saturn-examples | MIT | buhman | **Not used** (examples, not tests; author not vetted) |
| yaul-org/libyaul | MIT, (c) Israel Jacquez 2012-2023 | Israel Jacquez | **Not linked, not read**; Peach's programs have their own runtime |
| yaul-org/libyaul-examples | none | | **Off** (no licence) |
| Peach's own SH-2/SCU/VDP/SCSP programs + the host-side SH-2 suite | MIT | Peach | Yes |
| Plum's 68000 suites: SingleStepTests/m68000 `v1/*.json.bin` | MIT | SingleStepTests (generated; per its README recorded from MAME's microcoded 68000: Plum's recorded exception, data only and not Saturn-specific; MAME's Saturn/ST-V drivers and its SH-2, SCSP and SCU DSP cores stay off-limits) | **Yes**, pinned 64b2531 (`scripts/sst-pin.txt`, Plum's pin), fetched by `scripts/fetch-tests.*` into the tests dir, never committed; `peach-test/tests/m68k_sst.rs` (Plum's harness, renamed). 2026-10-18: 127000/127000 by default, 317500/317500 with `PEACH_SST_FULL=1` |

No SH-2 single-step suite exists (SingleStepTests has none, 2026-10-18).

## Toolchain (test programs only; ruling 2026-10-18)

GPL tools build our MIT programs; nothing of theirs is linked (no libgcc, no newlib; our runtime
is `tests/roms/common`).

- Base image `debian@sha256:7c7b2c966bc9ee8cedfeef67e0e279108992c77681fa595db4a9d65c06ccc587`
  (Debian 12.15, Mango's pin), packages from snapshot.debian.org 20261015T000000Z: build
  dependencies plus `gcc-m68k-linux-gnu` / `binutils-m68k-linux-gnu`.
- `binutils-2.45.tar.xz` (sha256 `c50c0e7f...bfbef5d2`), signature good from Nick Clifton
  (RSA 3A24BC1E8FB409FA9F14371813FCEF89DD9E3C4F); `gcc-15.2.0.tar.xz` (sha256
  `438fd996...6fe025d24e`), signature good from Richard Guenther
  (RSA 7F74F97C103468EE5D750B583AB00996FC26A641); both checked with GNU's keyring
  (`gnu-keyring.gpg`, sha256 `0fe55175...550be6ca`) on 2026-10-18.
- Built as `peach-roms:a17e11704cf6` (image id `sha256:9b49e1ae90bbbb58b6b25326f78f3b18afd495283b2998031d5e02d7bf0add6f`);
  the tag is the hash of the pin file and the Dockerfile. Two builds of tests/roms gave
  byte-identical discs.

## Exposures

- **2026-10-18, README and LICENSE only** of StrikerX3/saturn-tests, buhman/saturn-examples,
  yaul-org/libyaul (README, AUTHORS, LICENSE) and the libyaul-examples directory listing, read
  through the GitHub API to report licence and authorship. No code was read.
- **2026-10-18, index pages only** of the document archives (file lists, titles and dates), to
  establish the documents' editions before the rules above.
- **2026-10-21, three executed opcodes of a title's code were read** in an instruction trace and
  decoded to name what generic wait and fill loops did. Whether they were the title's own code or a
  linked library's cannot be told, so they are counted as possibly library code. Nothing derived
  from them went into Peach's code; the notes were reworded to rest on runtime data alone, the
  exposure was assessed as minor with nothing to remove, and the trace tool was changed so it
  cannot recur (the standing rule above).
- **Earlier decodings, before the 2026-10-21 rule** (made in good faith before it, not
  violations): notes written 2026-10-18 to 10-20 in `cdb/regs.rs`, `bios.rs`, HLE-BIOS.md and this
  file named instructions of title code, as read from executed opcodes. All were reworded on
  2026-10-21 to state the behaviour and how it is observed at run time (the bus trace, value
  variation, the PC stream). The three facts that rested on a decoding alone were rechecked that
  way and agree: the handlers' return to PR, the unsigned "at least size + 32" bound, an address
  error (methods beside each fact). No emulator code changed.

## Crates

| Crate | Licence | Used by | Why |
|---|---|---|---|
| `chd` 0.3.4 | BSD-3-Clause | peach-test | CHD images (Fig's choice) |
| `anyhow`, `clap` | MIT/Apache-2.0 | peach-test, peach-frontend | the harness |
| `png` | MIT/Apache-2.0 | peach-test, peach-frontend | PNG dumps |
| `xxhash-rust` | BSL-1.0 | peach-test | golden hashes (xxh3) |
| `lz4_flex` 0.11 (block format only: `std`, `safe-encode`, `safe-decode`) | MIT | peach-frontend | save-state bodies (Mango's pin and features) |
| basket-app, basket-ui, basket-build at `v0.6.0` | house (fruit-basket) | peach-frontend | the shared frontend; never edited from here |
| `minifb` 0.29, `gilrs` 0.11, `tiny-skia` 0.12, `dirs` 7, `toml` 1, `serde`, `chrono` 0.4, `windows-sys` 0.61 (Windows), `libc` 0.2 (Linux) | MIT/Apache-2.0 (`tiny-skia` BSD-3-Clause, `minifb` MIT) | peach-frontend | the window, pads, drawing, settings, dates, CPU pinning (Mango's and Starfruit's set) |
