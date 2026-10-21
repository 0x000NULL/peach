# peach-ffi: CORE-ABI mapping and v1.8

**Status: DRAFT 2026-10-21; reviewed (2026-10-21); Android agreed to all five questions (2026-10-21) and to FB_ERR_IO (confirmed at 255c003; its glue already reads statuses as u32);
queued for iOS, offline until the Mac is back.**
Nothing in `peach-ffi` is written until this is agreed. Any change after it freezes is a new
CORE-ABI revision.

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
| `create_disc` | `files[0]` is a **CUE** (its FILE lines name the other files, matched against `files[1..]` by name, ASCII case-insensitive, no directories), a **CHD** or a **2048-byte ISO**, told by content, never by extension. **v1.3's disc rules**: the array and names live only for the call; `ctx` and `read` stay valid until `destroy` or a `set_disc` that replaces the disc returns; reads only inside `fb_peach_` calls on their thread; the disc is streamed, never loaded whole; a read error is a disc error to the game. NULL and `FB_ERR_ROM` for anything whose sector 0 does not start `SEGA SEGASATURN ` (DISC-PROBE's Saturn row): a readable image that is not a Saturn disc. NULL and **`FB_ERR_IO`** (v1.8) when the disc cannot be read: the app's `read` fails or comes back short, a file the CUE names is not among `files`, or a container cannot be opened (a damaged CHD, or one past DISC-PROBE's caps). **The core's own CHD reader applies DISC-PROBE's caps** (a hunk map of at most 16 MB, at most 4.5 M hunks, a hunk of at most 1 MB) from the header, before decoding anything, and returns `FB_ERR_IO` past them, so `create_disc` can never be made to allocate gigabytes |
| `set_disc` | v1.3's swap (the lid held open 60 fields, then closed on the new disc). `count` 0 opens the lid. A disc of another game (`game_id`) is `FB_ERR_ROM`, one that cannot be read `FB_ERR_IO` (as `create_disc`); either changes nothing |
| `disc_id` | `<game_id>-<disc number>-<version>` from IP.BIN, e.g. "<product>-1-v1000" for a first disc at version 1.000 (exact spelling pinned at implementation). Apps keep states per `disc_id` |
| `FbInfo` | **320 x 224**, NTSC; `fps_num`/`fps_den` = one 263-line field at the CPU clock: **6718525 / 112301 (59.8260 Hz, 16.715 ms)** in the 320 mode the boot sets (26 874 100 Hz from the SMPC manual, over 427 x 4 x 263 cycles, VDP2's line length); the 352 mode (28 636 400 Hz over 455 x 4 x 263 = 110140 / 1841) differs by 3 ppm, so `FbInfo` reports the 320 pair, constant; 48000 Hz; **2 ports**. PAL timing is not modelled (COMPAT records it): a disc runs NTSC whatever its area |
| `FbDisplay` | base 320 x 224, max **704 x 480**, `tv_par` 1/1, flags `FB_DISPLAY_VARIABLE_SIZE \| FB_DISPLAY_ASPECT_4_3`: every frame fills 4:3 |
| `frame_size` | VDP2's picture as the game programs it: 320, 352, 640 or 704 wide; 224 or 240 high, doubled to 448/480 interlaced |
| `framebuffer` | RGBA8888 of `frame_size`, A = 255, the field just run (Peach's VDP2 worker is drained inside `run_frame`). The pointer never moves (allocated at max) |
| input mask | ports 0 and 1, **by position on a six-face pad, Plum's layout** (UI-SPEC §19) so the two Sega fruits agree: the bottom row **A B C** = the ABI's west, south, east (**Y bit 11, B bit 1, A bit 0**); the top row **X Y Z** = left bumper, north, right bumper (**L bit 9, X bit 10, R bit 8**); **Saturn L, R = L2, R2 (bits 12, 13)**, the triggers; Start; the D-pad. Select and bits 14-20 are ignored (the Saturn pad has no Select) |
| `set_pad` | `FB_PAD_NONE` unplugs; `FB_PAD_DIGITAL` the standard pad; `FB_PAD_DUALSHOCK` (2, "the system's analog pad") the **analog device** as the SMPC manual's Table 3.11 reports it (ID 15h), which Peach's SMPC already models. Default: port 0 standard pad, port 1 none. A host input |
| `set_axes` | on an analog device: LX, LY = its **X, Y** (-32768..32767, Y positive down, mapped to 0..255 with 128 at rest; no dead zone, the app's), and axis 5 (v1.7's numbering: the right trigger) = its **Z** (0 released .. 32767 fully down, mapped to 0..255; Table 3.11's Z, 0 at the bottom). RX, RY and axis 4 are ignored. On a standard pad: ignored. **The right trigger feeds both** (v1.7 rule (d)'s shape): its travel is Z, and the app's bit 13 past its threshold near the end of travel is the device's R TRG; a set bit 13 also reads Z fully down (a trigger with no analog). **The left trigger is a plain L** (bit 12 = L TRG). This is Peach's desktop's mapping (2026-10-21, superseding the left-trigger draft; Android agreed). Which analog device: the SMPC User's Manual (ST-169-R1) documents one analog format, peripheral type 1, ID 15h, 5 bytes, X, Y, Z (Tables 3.11 and 3.19: "the analog joystick, analog steering wheel, and tablet"). The 3D Control Pad's format is in no allowed document, so Peach does not model it; it is a later revision if an allowed source (a bulletin, or a title's runtime trace) gives it |
| `pad_analog` | true for a port with the analog device plugged in |
| `audio_read` | 48 kHz stereo, resampled from the SCSP's 44.1 kHz mix (CD-DA included), paced by emulated time |
| `sram_*` | the console's **internal backup RAM**: exactly **32768 bytes** (the window's odd bytes, the desktop's `internal.bup`). **One per console, not per game: the apps store it per core, not per game**, one Peach backup file restored before every first frame. This is the same app behaviour as Mango's `sram_*` (v1.7 part 1: "One per console, not per game: the apps keep a single Mango SRAM file ... and restore it before every first frame"). `sram_write` takes exactly 32768 bytes before the first frame (`FB_ERR_SAVE` otherwise). `sram_dirty` after the game writes it |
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
size_t   fb_peach_title(const FbCore* core, char* out, size_t cap);   // IP.BIN's game name, trimmed

// Core-less, for the library: reads only IP.BIN (sector 0 of the first data track; through a
// CUE that is the first FILE, so files[0..count] as create_disc takes them) and writes game_id,
// title and the disc's areas (a bit set: 1 U, 2 J, 4 T, 8 E). FB_OK; FB_ERR_ROM for a readable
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
  (a product number "AB-12345" -> "ab-12345"). **One id for every disc of a game** where
  IP.BIN gives them one product number, so saves and settings follow it; states are kept per
  `disc_id`. An empty or unusable product number: `ss-<FNV-1a 64 of IP.BIN's 256-byte header, 16
  hex>` (19 bytes). Our test discs carry our own product numbers.
- **(b) One renderer, on the CPU** (2026-10-18): VDP1 and VDP2 in software on every platform.
  **Threads:** Peach's VDP2 worker is a thread the core owns (as v1.7 rule (b) allows a renderer's);
  it never calls into the app and never touches the core's state outside the core's own calls;
  the core stays single-threaded to the app, and may move between threads between calls, never
  used from two at once. `destroy` joins it.
- **(c) No JIT on mobile**, v1.5/v1.6 rule (e): the interpreter and the cached interpreter (which
  predecodes into data) are the engines on both apps. Phone rows that miss full speed are
  documented "runs slow" (2026-10-18).
- **(d) Host inputs** (the masks, the axes, pad kinds) and the region survive `reset` and
  `state_load`, as v1.2 rule (d). A loaded state runs in the region it was made in until the next
  reset.
- **(e) The backup RAM** takes exactly 32768 bytes, before the first frame only (it is the
  console's: no mid-game swap). A state never carries it.
- **(f) The Extended RAM cartridge** is chosen by the disc (IP.BIN's "W"), as on the desktop; the
  apps see nothing of it except a larger state.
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
`error-hunk-cap.chd` (the hunk cap checked before any allocation); `create` -> `FB_ERR_ROM`), plus `set_disc` with two of our discs,
`set_region`, `set_rtc` read back through SMPC's RTC, the analog device's report (Table 3.11) through the SMPC, and
`game_id`, `title`, `disc_id` and `probe` on our discs. `aarch64-apple-ios(-sim)` builds and the
`aarch64-linux-android` check, as CI already runs.

The golden: **`hello.cue` (Peach's MIT `tests/roms/bin`) through `create_disc`, after 60 frames
with no input: 320 x 224, FNV-1a 64 pinned at implementation**, with its `game_id` and `disc_id`.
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
