# M4 (pulled forward): the frontend, pads, backup RAM, save states, launcher flags

M4 is being done ahead of the CD block, which waited on the CD documents (2026-10-18).
Everything here runs on our own discs; titles join when the CD block reads them.

The templates are Starfruit's frontend and Mango's port of it, on basket v0.6.0
(`basket-app`, `basket-ui`, `basket-build`), never edited from here. Art follows the approved
Peach set (`docs/branding/README.txt`): red only for the seeds, the mark only where no game is
(app icon, empty library), and `-small` below 32 px.

## The order

1. **Save states in the core: DONE** (1e90fc9). `Saturn::save_state()` / `load_state()`, using
   Mango's framework.
   - Tagged, length-checked sections: both SH-2s with their caches and on-chip modules, the
     memories, the SMPC, the SCU with its DSP, VDP1, VDP2, the sound side (SCSP and 68000), the
     scheduler, and the pictures.
   - The render worker's field drawn so far is peeked, and its mirror is reset on load.
   - Refused whole: another game or disc, another version, or a damaged state.
   - The gate is `tests/state.rs`: identical continuation under both schedules and with or
     without the worker, down to identical state bytes afterwards.
   - Raw size is about 5 MB: work RAM 2 MB, VDP1 VRAM + framebuffers 1 MB, VDP2 VRAM 512 KB,
     sound RAM 512 KB, pictures.
2. **Slots in the frontend.**
   - `basket_app::slots::SlotFormat` with magic `PECH`, a 256x192 thumbnail of the shown
     field, and slot 9 as the resume state, as in every fruit.
   - The body is compressed with lz4_flex in the frontend's glue, Mango's precedent; the body's
     header names the compression. peach-core stays dependency-free.
   - Files go beside the disc as the contract says: `<stem>.s<N>.state` and `.png`. For an
     `.m3u`, the stem is the playlist's.
3. **The pads (SMPC, ST-169).** INTBACK already returns a standard pad on ports 1 and 2.
   - **The analog device: DONE.** ST-169's analog device standard format (Table 3.11,
     pp.76-77): ID 15h, the two button bytes, then X, Y and Z (0-255). `Smpc::analog[port]`
     makes a port an analog device, and the frontend's per-port pad type sets it.
   - **The 3D pad's own two-trigger layout is not in ST-169**, which predates it, nor in any
     document we're allowed. Until a title shows what it reads, the "3D pad" setting is the
     documented analog device: the stick is X/Y, and Z is the right analog trigger, with the
     digital L/R bits set at the triggers' click points. This is listed in COMPAT. A title
     that needs the later layout is observed under Mango's rule (what it reads and how it
     parses it), never taken from another emulator.
   - **Frontend mapping (proposed defaults):**
     - Saturn A/B/C on the gamepad's south/east/right shoulder; X/Y/Z on west/north/left
       shoulder; L/R on the triggers; Start on Start; D-pad on the D-pad.
     - The 3D pad's stick is the left stick and its analog L/R the analog triggers, read from
       a second gilrs handle as Mango and Starfruit's PadWatch do. basket v0.6.0's
       `Gamepads::axes` gives the sticks only.
     - Keyboard defaults in Starfruit's style. Every key and button can be remapped in
       Settings.
4. **Backup RAM.** The Saturn's internal 32 KB backup memory is the odd bytes of the
   180000h window.
   - It is kept as a raw 32 KB `.bup` (question 2 covers where).
   - Writes are flushed through `basket_app::saves` (`write_atomic`) a second after the last
     one, on quit and on reset, as Starfruit does.
   - Loading a state never rolls the backup back.
   - The BIOS's backup library (BUP) is HLE'd per ST-079B's interface. That is a core item that
     comes with the titles that call it, and the file path waits for it.
   - The 4 MB RAM cart (TB#47) and the backup cart are cart items, recorded separately.
5. **The window: Starfruit's structure.**
   - Modules: `app`, `runner` (an emulation thread up to two fields ahead), `window` (minifb),
     `input`, `sound`, `glue` (the core as `Snapshot` and `SaveRam`), `config`, `settings`,
     `screens/{game,library,settings,states}`.
   - Frames are the core's `picture()` into `basket_ui::Canvas`. The native field is 320/352
     wide (640/704 in hi-res) by 224/240 (448/480 interlaced). It is scaled to fit at a 4:3
     display aspect, nearest-neighbour (question 3).
   - Audio: `drain_audio()` (44.1 kHz stereo) into Starfruit's `sound` output, and pacing
     follows the audio buffer as Starfruit does. With audio off, the 59.94 Hz field clock paces.
6. **Settings.** Starfruit's set: picture size, volume, keys, pads, resume mode, the frame
   queue. Plus:
   - the pad type per port (Saturn pad / 3D pad, none);
   - the region (from the disc's area codes by default, or forced J/U/E);
   - the render worker on/off (debug, on by default);
   - the schedule's slice length (debug, hidden unless debug UI is on).
7. **The library and the launcher contract.**
   - `basket_app::library` with a Saturn `Platform`: `.cue .chd .iso .m3u`, identified by
     IP.BIN (`SEGA SEGASATURN ` at the start of sector 0, the launcher's sega-probe
     38f1463). The title and product number come from the header.
   - Flags: `--slot N`, `--no-resume`, `--fullscreen`, `--exit-on-quit`, plus our own
     (`--headless ...` as now, `--region`).
   - A `LAUNCHER` file drafted with these settings:
     - `no 13`, `system Saturn`, `ext .cue .chd .iso .m3u`, `status growing`, `bin peach`;
     - `dump_db Redump`, `bios built in` (the HLE BIOS);
     - `launch {rom}`, `load_slot {rom} --slot {slot}`, `fresh {rom} --no-resume`;
     - `couch --fullscreen --exit-on-quit`, `slots 1 8`.

     It is published only at release.
8. **Tests.**
   - The state round trips (done).
   - The slot file round trip through `SlotFormat`, and a pad test extended to the 3D pad
     (`smpctest` reads its block).
   - The frontend's `render_tests.rs` as Starfruit's: the library, pause and settings screens
     rendered headless and checked against goldens after a contact sheet.
   - A backup-RAM flush and restart test with our own program writing the window.

## The answers (2026-10-18)

The order is approved.

1. **Pad defaults:** as written, everything remappable. The pause menu's controls page shows
   the Saturn button letters, so the bottom/top-row split is discoverable.
2. **Backup RAM:** one shared `internal.bup` in the data folder; some series read each other's
   saves on hardware (Shining Force III's scenarios carry over between discs).
   - A rolling `internal.bup.bak` is written before each flush, and both go through
     `write_atomic`.
   - An unreadable file loads the `.bak` and says so on screen. Never silently format.
   - Loading a state never touches either file. The per-game export can wait.
3. **Display:** render at native resolution and scale only for display: nearest-neighbour, at a
   fixed 4:3 output rectangle. A change between 320/352 and 640/704, or into interlace, never
   makes the window or the rectangle jump. Starfruit's picture-size setting stays.
4. **Multi-disc:** an `.m3u` opens disc 1, and "Change disc" arrives with the CD block. The slot
   stem is the playlist's. A state's game id is per disc, so a disc-2 state is refused on
   disc 1.

The LAUNCHER draft stays in the repo. Its fields are checked against the contract
at release (`dump_db` may be stripped). `system Saturn` relies on the launcher's sega-probe,
which ships before Peach's feed entry.

## Open questions (answered above)

1. **The pad defaults** above (A/B/C on the bottom face row and right shoulder, X/Y/Z on the
   top row and left shoulder): fine as the defaults?
2. **Backup RAM file.** The internal memory is one console-wide store, which every game shares
   on hardware. Should Peach keep **one shared `internal.bup`** in the data folder (faithful:
   games see each other's saves, and the BIOS memory manager would show them all), or **one
   per game**, `<stem>.bup` beside the disc as cartridge fruits do? I propose shared, with a
   per-game export later if wanted.
3. **Display scaling.** Native resolution is the rule. I take that to mean the picture is
   rendered at native size and only scaled for display (nearest-neighbour, 4:3 aspect, integer
   steps where they fit), never re-rendered higher. Right?
4. **Multi-disc (`.m3u`).** Disc changes go in the pause menu ("Change disc") once the CD block
   exists. Until then, the `.m3u` opens its first disc. OK to leave the swap UI for after the
   CD block?
