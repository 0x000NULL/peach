# peach-ffi: CORE-ABI mapping and v1.8

**Status: FROZEN 2026-10-21 at 85eb760 (head CI 39650039851 at 4e3da4e green), agreed by both apps; any change is a new revision. Implemented in peach-ffi at 7bab73c (CI 39651867314).**
Android agreed to the five open questions, to FB_ERR_IO (its glue reads
statuses as u32) and to iOS's amendments (a), (b), (d), (e). iOS agreed after six amendments (the
trigger threshold, a short `set_axes`, the multi-disc rule (g), `disc_id`'s alphabet, short reads,
the worker's QoS), three smaller points (`title`'s UTF-8, `sram_write`'s two statuses, the
unrestored backup RAM: an empty store, no console format invented) and three conditions (the
PEACHBUP layout's compatibility, the backup round-trip test, the golden's two hashes), all applied
here. The head CI containing the freeze is recorded in PROGRESS. A change is a new CORE-ABI
revision.

Peach (Sega Saturn, No. 13, `fb_peach_`) on fruit-basket-ios `docs/CORE-ABI.md` (v1.6) and
Mango's v1.7 draft (`..\mangosteen\docs\ffi-v1.7.md`; still in iOS's review, so v1.8 is numbered
after it). **v1.8 depends on v1.7 for one thing only: `set_axes`' axis numbering, axes 4 and 5
being the triggers** (v1.7 item 2), which the analog device's Z uses. It takes no other call,
type or rule from v1.7. If iOS's review changes that numbering, v1.8 follows it; v1.8 never
defines axis 5 on its own. Part 1 is what the existing calls mean on the Saturn. Part 2 is
v1.8: the few additive calls nothing earlier covers, and one status, `FB_ERR_IO`.

What the Saturn brings, and where it lands:

| Saturn need | Where |
|---|---|
| a disc game (`.cue`/`.bin`, `.chd`, `.iso`), multi-disc games (Panzer Dragoon Saga: 4) | v1.3 `FbFile`, `create_disc`, `set_disc`, `disc_id` |
| a six-button pad (A B C, X Y Z) plus L and R | the v1.0/v1.1 mask by position, Plum's six-face layout, L and R on bits 12/13 |
| the analog device (SMPC Table 3.11: X, Y, Z) | v1.3 `set_pad` kind 2, `set_axes` |
| the internal backup RAM, one per console | `sram_*` (Mango's "one per console" precedent) |
| the SMPC's RTC | v1.8 `set_rtc` (the GBA/Durian contract) |
| the region (area codes in IP.BIN; an override) | v1.8 `set_region`, `region` (Durian's power-on setting) |
| the Extended RAM cartridge (X-Men vs. Street Fighter) | nothing: chosen by IP.BIN's "W" peripheral code, as on the desktop |
| a picture of 320/352/640/704 x 224/240, doubled interlaced | v1.1 variable size with v1.3's 4:3 flag |
| identity for saves, states and the library | v1.8 `game_id`, `title`, core-less `probe` (Kumquat/Mango shapes) |

## 1. Mapping onto v1.0, v1.1 and v1.3

`abi_minor()` returns **8**. Peach implements all of v1.0 and v1.1, **none of v1.2** (one screen,
no touch, no lid), **none of v1.4** (a game is one disc's files), **none of v1.5** (no C buttons,
paks or expansion), **none of v1.6** (no memory stick), **none of v1.7's calls** (one renderer, the
CPU's; no JIT; only its `set_axes` numbering, above), and of v1.3: `FbFile`, `create_disc`, `set_disc`, `disc_id`, `FB_DISPLAY_ASPECT_4_3`,
input bits 12-13, `set_pad`, `set_axes` and `pad_analog`. Not `rumble` (no Saturn pad has a motor;
the call is not exported) and not `card_*` (no backup cartridge in v1.8).

| Call | Peach |
|---|---|
| `create` | **`FB_ERR_ROM` always**: the Saturn has no executable format to direct-boot; every game, ours included, is a disc. `bios` is never read (HLE BIOS only; the ABI never takes a BIOS, Durian's rule (d)). Discs use `create_disc` |
| `create_disc` | `files[0]` is a **CUE** (its FILE lines name the other files, matched against `files[1..]` by name, ASCII case-insensitive, no directories), a **CHD** or a **2048-byte ISO**, told by content, never by extension. **v1.3's disc rules**: the array and names live only for the call; `ctx` and `read` stay valid until `destroy` or a `set_disc` that replaces the disc returns; reads only inside `fb_peach_` calls on their thread; the disc is streamed, never loaded whole; a read error is a disc error to the game. NULL and `FB_ERR_ROM` for anything whose sector 0 does not start `SEGA SEGASATURN ` (DISC-PROBE's Saturn row): a readable image that is not a Saturn disc. NULL and **`FB_ERR_IO`** (v1.8) when the disc cannot be read: the app's `read` fails (< 0), or comes back short for a range inside the file (`offset + len <= FbFile.size`; a short read at the end of the file is v1.3's legal "less at EOF", and the bytes past it are missing sectors, never an error), a file the CUE names is not among `files`, or a container cannot be opened (a damaged CHD, or one past DISC-PROBE's caps). **The core's own CHD reader applies DISC-PROBE's caps** (a hunk map of at most 16 MB, at most 4.5 M hunks, a hunk of at most 1 MB) from the header, before decoding anything, and returns `FB_ERR_IO` past them, so `create_disc` can never be made to allocate gigabytes |
| `set_disc` | v1.3's swap (the lid held open 60 fields, then closed on the new disc). `count` 0 opens the lid. **Rule (g)** decides which discs it takes: a disc of another set is `FB_ERR_ROM`, one that cannot be read `FB_ERR_IO` (as `create_disc`); either changes nothing |
| `disc_id` | ASCII `[a-z0-9_-]`, **at most 48 bytes** (iOS uses it as a folder name): `<game_id>-<disc>-v<version>`. `<disc>` is the x of IP.BIN's device information "CD-x/y" (38H, ST-040), 1 or 2 digits, or `0` when the field does not read so; `<version>` is the four digits of IP.BIN's version "Vn.nnn" (2AH), or `0000` when it does not read so. Panzer Dragoon Saga (USA)'s first disc (product MK-81307, "V1.000", "CD-1/4") is `mk-81307-1-v1000`. At most 32 + 1 + 2 + 2 + 4 = 41 bytes. Apps keep states per `disc_id` |
| `FbInfo` | **320 x 224**, NTSC; `fps_num`/`fps_den` = one 263-line field at the CPU clock: **6718525 / 112301 (59.8260 Hz, 16.715 ms)** in the 320 mode the boot sets (26 874 100 Hz from the SMPC manual, over 427 x 4 x 263 cycles, VDP2's line length); the 352 mode (28 636 400 Hz over 455 x 4 x 263 = 110140 / 1841) differs by 3 ppm, so `FbInfo` reports the 320 pair, constant; 48000 Hz; **2 ports**. PAL timing is not modelled (COMPAT records it): a disc runs NTSC whatever its area |
| `FbDisplay` | base 320 x 224, max **704 x 480**, `tv_par` 1/1, flags `FB_DISPLAY_VARIABLE_SIZE \| FB_DISPLAY_ASPECT_4_3`: every frame fills 4:3 |
| `frame_size` | VDP2's picture as the game programs it: 320, 352, 640 or 704 wide; 224 or 240 high, doubled to 448/480 interlaced |
| `framebuffer` | RGBA8888 of `frame_size`, A = 255, the field just run (Peach's VDP2 worker is drained inside `run_frame`). The pointer never moves (allocated at max) |
| input mask | ports 0 and 1, **by position on a six-face pad, Plum's layout** (UI-SPEC §19) so the two Sega fruits agree: the bottom row **A B C** = the ABI's west, south, east (**Y bit 11, B bit 1, A bit 0**); the top row **X Y Z** = left bumper, north, right bumper (**L bit 9, X bit 10, R bit 8**); **Saturn L, R = L2, R2 (bits 12, 13)**, the triggers; Start; the D-pad. Select and bits 14-20 are ignored (the Saturn pad has no Select) |
| `set_pad` | `FB_PAD_NONE` unplugs; `FB_PAD_DIGITAL` the standard pad; `FB_PAD_DUALSHOCK` (2, "the system's analog pad") the **analog device** as the SMPC manual's Table 3.11 reports it (ID 15h), which Peach's SMPC already models. Default: port 0 standard pad, port 1 none. A host input |
| `set_axes` | on an analog device: LX, LY = its **X, Y** (-32768..32767, Y positive down, mapped to 0..255 with 128 at rest; no dead zone, the app's), and axis 5 (v1.7's numbering: the right trigger) = its **Z** (0 released .. 32767 fully down, mapped to 0..255; Table 3.11's Z, 0 at the bottom). RX, RY and axis 4 are ignored. On a standard pad: ignored. **The right trigger feeds both** (v1.7 rule (d)'s shape): its travel is Z, and bit 13 is the device's R TRG. **Both apps derive bit 13 from axis 5 at one threshold: set when axis 5 >= 29491** (0.9 of 32767), so R TRG fires at the same point of travel on both. A set bit 13 with axis 5 at 0 (a trigger with no analog, a keyboard) reads Z fully down. **`set_axes` with `count` < 6** (an app that passes only the sticks) leaves Z released (0); it is never an error. **The left trigger is a plain L** (bit 12 = L TRG). This is Peach's desktop's mapping (2026-10-21, superseding the left-trigger draft; Android agreed). Which analog device: the SMPC User's Manual (ST-169-R1) documents one analog format, peripheral type 1, ID 15h, 5 bytes, X, Y, Z (Tables 3.11 and 3.19: "the analog joystick, analog steering wheel, and tablet"). The 3D Control Pad's format is in no allowed document, so Peach does not model it; it is a later revision if an allowed source (a bulletin, or a title's runtime trace) gives it |
| `pad_analog` | true for a port with the analog device plugged in |
| `audio_read` | 48 kHz stereo, resampled from the SCSP's 44.1 kHz mix (CD-DA included), paced by emulated time |
| `sram_*` | the console's **internal backup RAM**: exactly **32768 bytes** (the window's odd bytes, the desktop's `internal.bup`). **One per console, not per game: the apps store it per core, not per game**, one Peach backup file restored before every first frame. This is the same app behaviour as Mango's `sram_*` (v1.7 part 1: "One per console, not per game: the apps keep a single Mango SRAM file ... and restore it before every first frame"). `sram_write` takes exactly 32768 bytes before the first frame: **a wrong length is `FB_ERR_ARG`** (as for every fixed-size buffer call: Pear's precedent, and the line for consistency with v1.7), and **the right length at the wrong time, after the first frame, is `FB_ERR_SAVE`**; either changes nothing. **The 32768 bytes are Peach's own `PEACHBUP` layout** (`peach-core/src/bup.rs`; the HLE BIOS's backup calls keep the files there, because no allowed document gives the console's own format): the magic `PEACHBUP`, 8 header bytes that are 0 in this first layout (layout 0), then entries of a 12-byte name, a big-endian 32-bit size and the data, until a name starting with 0. **Every later peach-ffi keeps reading every earlier layout:** a layout change is versioned in those header bytes, and the core migrates old bytes on `sram_write`, so a re-pin never loses a phone's saves. With nothing restored, the backup RAM is as the machine powers on, the desktop's behaviour for a missing `internal.bup`: bytes without the magic hold no files, so the game's backup calls find an empty store, and the first file a game writes lays it out (the core invents no console format). `sram_dirty` after the game writes it |
| `state_*` | Peach's own format (the `save_state` sections, its version, the disc's identity, the machine), a few MB (measured at implementation), plus the cartridge's RAM when the game uses the Extended RAM cart (+1 or 4 MB). **No disc and no backup RAM**: a load keeps the live ones and never rolls a save back. Another identity or version, or garbage, is `FB_ERR_STATE` and changes nothing |
| `reset` | a power-on with the same disc; the backup RAM, the region and the host inputs stay |

## 2. v1.8

### Additions

```c
// The SMPC's clock, set to local time: the contract of fb_gba_set_rtc and fb_durian_set_rtc (the
// app calls it after create and after every state_load; the clock runs on in emulated time).
void     fb_peach_set_rtc(FbCore* core, int64_t local_unix_secs);

// The region: 0 = from the disc (IP.BIN's area codes: U before J before T before E, as the
// desktop), 1 = North America (U), 2 = Japan (J), 3 = Asia NTSC (T), 4 = Europe (E). Default 0.
// A Durian-style power-on setting: before the first run_frame it applies at once, after that at
// the next reset; it survives reset and state_load. Unknown values: FB_ERR_ARG, nothing changes.
FbStatus fb_peach_set_region(FbCore* core, uint32_t region);
uint32_t fb_peach_region(const FbCore* core);   // the area in effect, 1-4 as above

// Identity. snprintf style, as Durian's game_id (full length returned, out may be NULL when cap
// is 0, NULL core 0).
size_t   fb_peach_game_id(const FbCore* core, char* out, size_t cap); // rule (a)
size_t   fb_peach_title(const FbCore* core, char* out, size_t cap);   // IP.BIN's game name (60H),
                                                                      // trimmed; always valid UTF-8: a
                                                                      // byte outside printable ASCII
                                                                      // becomes U+FFFD

// Core-less, for the library: reads only IP.BIN (sector 0 of the first data track; through a
// CUE that is the first FILE, so files[0..count] as create_disc takes them) and writes game_id,
// title (as fb_peach_title) and the disc's areas (a bit set: 1 U, 2 J, 4 T, 8 E). FB_OK; FB_ERR_ROM for a readable
// file that is not a Saturn disc; FB_ERR_IO (v1.8) for one that cannot be read, as create_disc
// (DISC-PROBE rule 5: "couldn't read the disc", never "not recognised"); FB_ERR_ARG for NULL files. id and title may be NULL when their cap is
// 0; areas may be NULL. Every read happens inside the call and nothing is retained (v1.4's
// stricter FbFile rule).
FbStatus fb_peach_probe(const FbFile* files, size_t count, char* id, size_t id_cap,
                        char* title, size_t title_cap, uint32_t* areas);
```

**FbStatus gains ERR_IO = 7** (after OK 0, ARG 1, ROM 2, BIOS 3, STATE 4, SAVE 5, PANIC 6): the
disc could not be read. Additive: a core before v1.8 never returns it. Otherwise v1.8 uses v1.3's
`FbFile` and `FbPadKind`.

```c
FB_ERR_IO = 7,   // v1.8: the disc could not be read (the app's read failed or was short, a file
                 // a sheet names was not given, a container that cannot be opened or is past
                 // DISC-PROBE's caps); returned by create_disc, set_disc and probe
```

For the apps: `FbStatus` is a shared type, so the header must carry the new value (`gen-header.sh`
takes it with peach-ffi, and fbcore's `assert_v1_types!` checks 0-6 for every crate and 7 for
peach-ffi), and code that receives a status as another crate's Rust `FbStatus` must read it as a
`u32` first: 7 is not a variant of a pre-v1.8 crate's enum. Orange's v1.9 depends on v1.8 for it.

### Rules

- **(a) `game_id`** is ASCII `[a-z0-9_-]`, at most 32 bytes, stable across runs and devices: IP.BIN's
  product number, lower case, every other character as `-`, runs folded, ends trimmed
  (a product number "AB-12345" -> "ab-12345"). It is **per disc**: whether the discs of a set
  share a product number is in no allowed document (ST-040 defines the field as "the SEGA
  specified product number", and the set only through the device information) and cannot be
  observed here (only Panzer Dragoon Saga's first disc is in `PEACH_ROMS`), so the apps never
  rely on a set's discs sharing a `game_id`. Nothing is lost by it: the backup RAM is one per
  console (part 1), states are per `disc_id`, and an app that lists a set as one game keys it by
  its first disc. Which discs make one set is rule (g). An empty or unusable product number: `ss-<FNV-1a 64 of IP.BIN's 256-byte header, 16
  hex>` (19 bytes). Our test discs carry our own product numbers.
- **(b) One renderer, on the CPU** (2026-10-18): VDP1 and VDP2 in software on every platform.
  **Threads:** Peach's VDP2 worker is a thread the core owns (as v1.7 rule (b) allows a renderer's);
  it never calls into the app and never touches the core's state outside the core's own calls;
  **on Apple platforms it asks for QoS user-interactive itself** (as Pear's v1.2 worker threads),
  and the app's emulation thread runs at QoS user-interactive too (v1.2; `EmulationLoop` sets it);
  the core stays single-threaded to the app, and may move between threads between calls, never
  used from two at once. `destroy` joins it.
- **(c) No JIT on mobile**, v1.5/v1.6 rule (e): the interpreter and the cached interpreter (which
  predecodes into data) are the engines on both apps. Phone rows that miss full speed are
  documented "runs slow" (2026-10-18).
- **(d) Host inputs** (the masks, the axes, pad kinds) and the region survive `reset` and
  `state_load`, as v1.2 rule (d). A loaded state runs in the region it was made in until the next
  reset.
- **(e) The backup RAM** takes exactly 32768 bytes (another length is `FB_ERR_ARG`), before the
  first frame only (after it, `FB_ERR_SAVE`: it is the console's, no mid-game swap). Its bytes
  are Peach's `PEACHBUP` layout, versioned in its header; every later core reads every earlier
  layout and migrates it on `sram_write`. Unrestored, it is an empty store. A state never carries
  it.
- **(f) The Extended RAM cartridge** is chosen by the disc (IP.BIN's "W"), as on the desktop; the
  apps see nothing of it except a larger state.
- **(g) A set, for `set_disc`.** The new disc must be a readable Saturn disc (`FB_ERR_ROM`,
  `FB_ERR_IO`, as `create_disc`) of the running disc's set: the **same maker ID** (IP.BIN 10H,
  ST-040's "unique company code") and, where both device fields read as "CD-x/y", the **same y**
  (ST-040: "the set number it belongs to"). Product numbers are not compared (rule (a)). A disc
  whose device field does not read as "CD-x/y" is taken on the maker ID alone; the same disc again
  is a swap like any other. What it rests on: the two fields ST-040 defines, and nothing observed
  of a real set's later discs, which `PEACH_ROMS` does not have. When a set is observed, a
  stricter rule is a new revision, never a silent change. A wrong disc that passes is a disc error
  to the game, never a crash.
- **Not in v1.8:** the multitap (6Player; Guardian Heroes' 6 players), the light gun, the mouse,
  the keyboard, the Mission Stick's second stick, a backup RAM cartridge (`card_*`), the BIOS's CD
  player and memory manager (no dump, HLE-BIOS.md), PAL timing, the MPEG card, rumble, rewind
  beyond the apps' own ring.

### Tests

`peach-ffi/tests/abi.rs` on Windows and Linux (CI), our MIT discs only (`tests/roms/bin`): the v1.0
list through `create_disc` and a read callback (NULL safety; 120 frames; the audio pace; the state
round trip; the backup RAM's size, refusals and dirty flag; garbage disc -> `FB_ERR_ROM`, garbage
state -> `FB_ERR_STATE`; `FB_ERR_IO` from `create_disc` and `probe` for a failing `read`, a missing
CUE file and basket's read-error fixtures `testdata/disc-probe/error-truncated.chd` and
`error-hunk-cap.chd` (the hunk cap checked before any allocation); `create` -> `FB_ERR_ROM`), plus `set_disc` with two of our discs (rule (g): another maker ID or set size refused), a short
read at EOF accepted and one inside the file `FB_ERR_IO`, `set_axes` with count 4 (Z at 0),
`sram_write`'s two refusals (`FB_ERR_ARG`, `FB_ERR_SAVE`), the unrestored backup RAM as at power-on,
**the backup RAM's round trip** (on a fresh core with one of our discs, a file written through the
backup table's +10h entry by a synthetic call, `sram_read`, a second fresh core given those bytes
by `sram_write`, and the same file read back through +14h; plus a layout-0 image committed as a
fixture, so a later layout's migration is tested against real old bytes),
`disc_id`'s alphabet and length, a `title` with a non-ASCII byte,
`set_region`, `set_rtc` read back through SMPC's RTC, the analog device's report (Table 3.11) through the SMPC, and
`game_id`, `title`, `disc_id` and `probe` on our discs. `aarch64-apple-ios(-sim)` builds and the
`aarch64-linux-android` check, as CI already runs.

The golden: **spritetest**, Peach's MIT `tests/roms/bin/spritetest.cue` (76 bytes) and
`spritetest.bin` (47040 bytes), shipped with every release as `peach-spritetest.cue` (82 bytes: its
FILE line names `peach-spritetest.bin`) and `peach-spritetest.bin` (47040 bytes, the same bytes),
each with a `.sha256`. Through `create_disc` with `files` = [the cue, the bin], then **60
`run_frame` calls with no input: 320 x 224**, VDP1's sprites composited by VDP2.
**Two hashes, not to be mixed:** `b9e9957e0375b84a` is the **desktop's** screen golden
(`peach_test::frame_hash`, xxh3 over the picture's RGBA; approved 2026-10-18; release.yml
reproduces it on every row) and is **not** the apps' value. **The apps' golden is the FNV-1a 64
of `fb_peach_framebuffer`'s 320 x 224 x 4 bytes: `92ee146e7650e925`**, pinned at implementation
(2026-10-21, `peach-ffi/tests/abi.rs` `APPS_GOLDEN`, the same picture the desktop's xxh3 checks),
with `game_id` `peach-test` and `disc_id` `peach-test-1-v1000`, and this doc is its one source for fbcore's `golden.rs` and
`CoreTests.swift`. (Not hello: its picture is the blank one many programs share, which proves too
little; 2026-10-21.)
When Peach is pinned, fbcore adds it in `rust/fbcore/tests/golden.rs`, mirrored in
`CoreTests.swift`.

### Open questions for the review

1. **`create` refuses everything.** Fig and Kumquat take a bare executable; the Saturn has none.
   The apps' v1.0 test 2 goes through `create_disc` instead.
2. **The face buttons follow Plum's six-face layout** (Z on the right bumper, X on the left, L/R on
   the triggers). The alternative, L/R on the bumpers and X/Z on the triggers, matches the Saturn
   pad's shoulder buttons but splits the top row.
3. **The analog device's Z on axis 5, the right trigger** (v1.7's numbering, which v1.8 follows), not a new axis, as
   Peach's desktop (settled 2026-10-21; Android agreed).
4. **The multitap waits** (2 ports in v1.8). Guardian Heroes' versus mode takes 6; adding it later is
   `FbInfo.ports` 12 and a `set_multitap` call, a new revision.
5. **The backup RAM is one per console**, as Mango's SRAM. The apps say if a second "one per
   console" file costs more than a per-game one.
