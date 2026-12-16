# Contributing to Peach

Peach is a Sega Saturn emulator, written from scratch in Rust. It's Fruit Basket No. 13. The other fruits share
its layout:
- Starfruit was the template for the workspace, harness, CI, docs, release, FFI, frontend, PGO and bench.
- Durian is the model for the HLE BIOS.
- Fig is the model for the disc layer.
- The 68000 is Plum's, by copy.

No sibling has a SuperH, so the SH-2 was written fresh. `docs/COMPAT.md` lists every test program and title
with its result. `docs/SOURCES.md` records sources, crates, copies and exposures. `docs/HLE-BIOS.md` and
`docs/CD-BLOCK.md` describe the two HLEs.

These decisions shape the code. There are v0.x previews while the milestones run, then v1.0. Rendering is in
software on every platform: VDP1 and VDP2 run on the CPU, threaded. There's no GPU renderer before v1.0.
There's no JIT. The interpreter is the reference, and a cached interpreter ships everywhere. Full speed is a
desktop gate, and phone rows that miss are documented "runs slow". Everything is at native resolution, goldens
included.

## Ground rules

- Allowed sources:
  - Hitachi's SH-1/SH-2 Programming Manual and the SH7604 Hardware Manual; Motorola's M68000 PRM.
  - Sega's Saturn hardware user's manuals (VDP1, VDP2, SCU, SCSP, SMPC, the CD Communication
    Interface, the Overview). They're a reading-only reference for register-level hardware behaviour.
    Under the same rule: the Boot ROM User's Manual ST-079B (interface documentation for the HLE
    BIOS only), the Disc Format Standards ST-040, Technical Bulletin #47 (Extended RAM Cartridge),
    the hardware and interface bulletins, and the Dual CPU User's Guide ST-202. Never their sample
    code or libraries, and nothing copied. Each document and each section used is listed in
    `docs/SOURCES.md`.
  - Community hardware notes written from the author's own hardware tests (author and method
    recorded per document).
  - Observing titles at run time (what a title does on the bus, at service boundaries and on
    screen), recorded in `docs/SOURCES.md`; never decoding a title's code.
  - US/EP patents assigned to Yamaha or Sega on the Saturn's sound hardware, body text and figures
    only. They're read on the patent offices' own sites with the assignee checked. Each is logged in
    `docs/SOURCES.md` before use.
  - The SCSP DSP's program words a title uploads, read by a runtime dump of 100700h-100BFFh only. Never
    a disassembly of the 68000 sound driver. Field positions are inferred only under a pre-registered
    procedure (`docs/SOURCES.md`). They're kept isolated and checked on our own DSP test program.
  - A pinned `sh-elf`/`m68k-elf` gcc toolchain for our MIT test programs, licence-clean test suites
    (licence and authorship recorded first), Plum's 68000 by copy, house code from the other
    fruits, and crates with recorded licences.

  Never use the SBL/SGL/Program Library guides, the System Library User's Manual ST-162, the sound
  driver and sound tool manuals, Sega's sample programs and SDK material (SGL, SBL, sound driver
  source, sample code) or anything built on it (Jo Engine, SaturnRingLib). libyaul is not used.
  These are off-limits (no source, no diffs, no docs):
  - Mednafen/Beetle Saturn, Yabause, Kronos, YabaSanshiro, uoYabause, SSF, Ymir, Satourne, Cassini,
    GiriGiri, MAME's Saturn/ST-V drivers and its SH-2/SCSP/SCU DSP cores, every BizHawk core, ares
  - every other Saturn/ST-V emulator, every SH-2 emulator (32X ones too), every SCSP/YMF292 emulator
  - any BIOS, CD block (SH-1) or SMPC ROM dump or disassembly
  - notes derived from any of these

  The CD block's wire format and the backup library's interface are learned by runtime observation of titles
  only. They're never learned by disassembling their linked libraries. Each is kept in one isolated table
  (`cdb/regs.rs`, `bup.rs`). Linked SDK libraries inside a title are not a spec. I can't accept a contribution that's derived from an
  off-limits source.
- Disc images only. There's no BIOS, no CD block ROM and no SMPC ROM, and there won't be. The
  formats are `.cue`/`.bin`, `.chd`, `.iso` and `.m3u`, streamed and never loaded whole. The HLE
  BIOS fills the ROM window with Peach's own vectors and trampolines. The boot sets the BIOS's end
  state, reads IP.BIN (`SEGA SEGASATURN `), and runs the disc's own IP code. The first-read
  fallback is per title in COMPAT. There's no security-code check and no ring. The CD block HLE
  answers "authenticated". The region comes from IP.BIN's area codes (override in settings). BUP
  (backup RAM), SMPC and the CD block are HLE'd at their interfaces. Some things can't be HLE'd: BIOS
  ROM reads/checksums, undocumented BIOS entry points, the MPEG card, the BIOS's own CD player and
  memory manager. Those are documented in COMPAT, never worked around with a dump.
- Our test discs carry our own IP.BIN (our header and area codes), never Sega's security code
  bytes.
- Exit titles: Guardian Heroes (USA), Panzer Dragoon II Zwei (USA), Virtua Fighter 2 (USA) (RE),
  X-Men vs. Street Fighter (Japan) (4 MB cart), Daytona USA (USA), Panzer Dragoon Saga (USA) (Disc
  1).
- There's one renderer and it's deterministic. VDP1 rasterises quads the hardware's way (stepped
  lines, not triangles) into a CPU-visible framebuffer. VDP2 composites per line from a register
  snapshot on a worker. Every golden is a hash of its output.
- There are two CPU engines: the interpreter (the reference) and the fast engine (the one that
  ships). `SH2_CHECK=1` compares the two. The cache is modelled exactly in the reference
  (cache-through, purge, the address/data arrays, two-way RAM mode). The CPUs, the SCU DSP and the
  VDPs run in slices with catch-up on shared accesses (`docs/M1-SYNC.md`). Measure a ceiling before
  building speed work.
- A milestone is done only when its gate passes headless via `cargo test`. Don't weaken, skip or
  special-case a test. A change that causes a regression doesn't go in.
- No per-game hacks without a documented justification in `docs/COMPAT.md` (that includes slice
  length, cart choice and the first-read boot fallback).
- Goldens are pinned only after a contact sheet of the PNGs has been reviewed. PNGs from commercial
  discs are never committed.
- Discs are never committed. `PEACH_TESTS_DIR` holds the test data (`scripts/fetch-tests.*`).
  `PEACH_ROMS` points at your own copies of the titles in `docs/COMPAT.md`. A `MANIFEST` beside them
  has the sha1s of the files. Peach only reads them and never writes next to them. Tests that need
  them are skipped when the variable isn't set. `PEACH_TESTS_REQUIRED=1` turns a skip into a
  failure, and CI sets it.
- Big logs and temp disc copies stay on disk. Logs, traces and census output go to `target/logs/`,
  with each run's output capped. Temp disc copies go to `target/tmp-roms/` and are deleted after the
  run. Both are gitignored. Never put them in a RAM-backed `/tmp`.
- The Peach set lives in `docs/branding/`. Read `docs/branding/README.txt` before any UI, README,
  icon, window title or about screen. In short:
  - red only ever the seeds (points, never a fill)
  - the `-small` mark below 32 px
  - the mark only where no game is

  The names and marks are not MIT-licensed (see `NOTICE`).
- Commits are signed.

## Layout

```
peach-core/        no deps (feature `savestate`)
  disc/            mod.rs (Disc, tracks, raw/data reads; Fig's, adapted), cue.rs, iso9660.rs (Fig's),
                   ip.rs (IP.BIN header: parse, write, read_ip), testdisc.rs (our discs: system
                   area + ISO9660 + audio tracks; cue_sheet)
  sh2/             the SH-2 interpreter (exec.rs, all 142 forms), cache.rs (exact), onchip.rs
                   (INTC, DIVU, FRT, DMAC, WDT, BSC), tests.rs
  bus.rs           the memory map, wait states, MINIT/SINIT captures; SCU/VDP2 register routing
  cart.rs          the A-bus slot: TB#47's Extended RAM cart (1/4 MB, ID), chosen by IP.BIN's "W"
  cdb/             mod.rs (the CS2 window's runtime trace), regs.rs (the CD block's wire format AS
                   OBSERVED: the isolated table), device.rs (the HLE: ST-38's model, the drive,
                   filters, partitions, state)
  bios.rs          our ROM image (F0nn HLE traps) and boot constants (docs/HLE-BIOS.md)
  bup.rs           the backup library's interface AS OBSERVED (isolated, like cdb/regs.rs): the
                   06000354h table of F007 traps
  smpc.rs          SMPC HLE (SF protocol, commands, INTBACK, RTC)
  m68k/            the 68000, Plum's copy (SOURCES "House code copied"); never edited beyond that
  scsp/            mod.rs (registers, sound stack, mixer, timers, interrupts, DMA; the DSP is storage
                   only), slot.rs (PG, loops, FM, LFO, EG, level), tables.rs (integer curves);
                   our arithmetic in docs/SCSP.md
  sound.rs         the sound side: SCSP + sound RAM + the 68000, one sample at a time (256 clocks)
  state.rs         save states (Mango's framework): sections, `fields!` per struct in its module
  scu/             mod.rs (registers, interrupts, timers), dma.rs (transfers, DSP catch-up),
                   dsp.rs (the DSP interpreter + its tests)
  vdp1/            mod.rs (registers, framebuffers, frame change), draw.rs (the command list)
  vdp2/            mod.rs (VRAM, CRAM, registers, screen timing, the write log), render.rs (one line
                   at a time), worker.rs (the render thread: replays the write log, so it draws
                   exactly what the emulation thread would; PEACH_VDP2_WORKER=0 turns it off)
  io_trace.rs      the device-register bus trace (`peach-test --trace-io`)
  lib.rs           Saturn: boot, the two schedules (docs/M1-SYNC.md), events (SMPC, screen
                   timing, Timer 1, SCU DMA, sound samples), run_frame = one 263-line field, tty(),
                   drain_audio()
peach-test/        lib (open_disc .cue/.chd/.iso/.m3u, open, run, frame_hash xxh3, write_png,
                   describe, pcm_hash, write_wav) + CLI `peach-test` (--frames --png --expect --info
                   --tty --wav; exit 0/1/2) + `peach-mkdisc` + `dsp-census`; tests: own_roms.rs
                   (MANIFEST current; hello's header reads back, also via CHD and .m3u), discs.rs
                   (the exit discs, PEACH_ROMS; PEACH_ROMS_SHA1=1 checks every file), m68k_sst.rs
                   (the 68000 SingleStepTests), engine_check.rs, vdp1.rs, vdp2.rs, sound.rs, ...
peach-chd/         the CHD reader (Fig's, the chd crate), DISC-PROBE's caps before the decoder
peach-frontend/    bin `peach`: the windowed player on basket-ui/basket-app/basket-build v0.6.0
                   (library, pause panel, states, settings) and --headless
peach-ffi/         rlib for the iOS and Android apps: CORE-ABI v1.8 (docs/ffi-v1.8.md, frozen);
                   tests/abi.rs on our discs, tests/disc-probe (basket's error CHDs, the PEACHBUP
                   layout-0 image)
tests/roms/        our MIT programs: common/ (crt0.S, peach.ld, mrt.c/.h: the TTY mailbox "PTTY" at
                   060FF000h, saturn.h registers, ip.S our IP code), hello/, cputest/, dualcpu/,
                   scutest/, ...; a program's snd/ is its 68000 side (m68k cross gcc, .incbin'd:
                   sndtest); bin/ (.cue/.bin + MANIFEST, COMMITTED)
scripts/           build-toolchain.sh (+ toolchain/Dockerfile, rom-toolchain-pin.txt),
                   build-test-roms.sh -> rom-compile.sh (in the image) + peach-mkdisc;
                   fetch-tests.sh / .ps1 (sst-pin.txt); pgo-build.sh (the PGO build, trained on
                   tests/roms/bin); title-probes.sh (+ title-probes.txt: headless title runs
                   against floors, needs PEACH_ROMS); site-data.py; pdf-text.py; measure/
.github/           ci.yml (tests on every push and pull request); release.yml (tests, then four
                   PGO player packages; a tag publishes, a manual run uploads artifacts only)
```
Workspace: edition 2024, rust-version 1.89 (the toolchain is pinned in `rust-toolchain.toml`),
release = thin LTO, `dist` = fat LTO (+ PGO through `scripts/pgo-build.sh`).

## Commands

```sh
sh scripts/fetch-tests.sh tools/tests          # the 68000 SingleStepTests (pinned)
PEACH_TESTS_DIR=tools/tests cargo test --workspace
PEACH_ROMS=/path/to/your/saturn/discs cargo test -p peach-test --test discs
cargo run --release -p peach-test -- <disc.cue> --info --frames 60 --png out.png
cargo run --release -p peach-frontend -- --headless --frames 60 --dump out.png <disc.cue>
bash scripts/pgo-build.sh                      # the PGO build into target/pgo-use/dist/
bash scripts/build-test-roms.sh                # after editing tests/roms (needs Docker); commit tests/roms/bin
```
On Windows, `pwsh -File scripts/fetch-tests.ps1` does what `fetch-tests.sh` does. Linux builds
need the ALSA and udev headers (`libasound2-dev libudev-dev`). Reference documents are kept in
`tools/ref`, which is gitignored. `scripts/pdf-text.py` makes text copies for searching.

## Shared docs

The fruit-basket repository's `docs/` cover re-pins, releases and launcher flags: ECOSYSTEM,
LAUNCHER-CONTRACT, RELEASING, DEPS. basket-* crates are used at tag v0.6.0 and never edited from here.
CORE-ABI is defined in the fruit-basket-ios repository's `docs/CORE-ABI.md`. Peach's mapping and v1.8 are in
`docs/ffi-v1.8.md`, and any ABI change is a new revision. The launcher's disc probe recognises a Saturn disc by
`SEGA SEGASATURN ` at the start of sector 0. `.cue .chd .iso` overlap with Fig, Pomegranate, Kumquat and Mango.

## CI

`.github/workflows/ci.yml` runs on GitHub-hosted runners on every push and pull request. It:
- fetches the test data (cached between runs)
- runs `cargo test --workspace` debug and `--release` with `PEACH_TESTS_REQUIRED=1` and `SH2_CHECK=1`
- runs the PGO build, which proves the profile regenerates from our own programs without a disc
- builds peach-ffi for aarch64-apple-ios(-sim), and checks it and peach-core's tests for
  aarch64-linux-android

It does not build tests/roms. The discs are committed, and `own_programs_are_current` checks bin/MANIFEST.
`release.yml` runs the tests, then builds the four PGO player packages. It checks each binary's architecture
and goldens. Only a `v*` tag publishes a release.
