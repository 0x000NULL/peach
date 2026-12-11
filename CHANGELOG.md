# Changelog

## v0.1.0 — 2026-12-11

The first public build, an early preview. Several titles reach their menus, but no game has been
finished on Peach yet, and CD music is silent. docs/COMPAT.md has each title's state. The changes
below are those since the preview builds.

- Titles that draw their sprites at 30 or 20 frames a second in VDP1's manual mode no longer lose them
  on every other field: logos, intros and menus that showed black now show (Virtua Fighter Remix's player
  select shows the fighter's profile).

- A title that sets the Saturn's clock now reads back the time it set (SMPC SETTIME).

- Battle Arena Toshinden Remix no longer asks for one more block of free backup memory.

- Titles see the Saturn's internal backup memory: Daytona USA saves and goes straight to its title
  instead of warning that its data can't be saved.

- A disc made for Europe only (area E) runs on a PAL Saturn: 50 Hz fields of 313 lines, the PAL
  clocks and the 256-line display modes. (peach-test and the core; the apps stay NTSC for now.)

- Titles that use the CPUs' compare-match or watchdog timer interrupts without setting their
  vector numbers no longer stop with an exception (Corpse Killer, Daytona USA C.C.E., Quarterback
  Attack, Custom Web Browser, PGA Tour 97 and Olympic Soccer).

- A title that saves an interrupt's handler and sets it back while none was set no longer
  crashes on that interrupt (Olympic Soccer reaches its menus).

- An exception with no handler is logged with its vector number (an illegal instruction, an
  address error, a TRAPA, ...) before the CPU halts.

- peach-ffi implements CORE-ABI v1.8 (docs/ffi-v1.8.md) for the Fruit Basket apps: discs
  through the apps' file callbacks (CUE, CHD or ISO), a disc swap within one set, the six-button
  pad and the analog device, the backup RAM, the clock, the region, the identity calls and the
  core-less probe, with `FB_ERR_IO` for a disc that cannot be read. A CHD past DISC-PROBE's caps
  is refused before it is decoded, on the desktop too.

- The default controls follow Plum's layout, so the two Sega fruits and the Fruit Basket apps
  agree: on a gamepad A B C are West, South, East and X Y Z the left bumper, North and the right
  bumper, L and R the triggers; on the keyboard Z X C are A B C and A S D are X Y Z. In the menus
  B confirms and C backs out (South and the X key, as on the other fruits). Bindings saved in
  Settings are kept.
- Settings › Controls calls the SMPC's analog device "Analog device" (it was "3D pad"): the name
  the SMPC manual gives it.
- Titles that poll the BIOS's simple semaphores (Madden NFL 98, Soviet Strike, Quarterback Attack,
  Corpse Killer disc 2) get past them now. Save states from earlier builds (state version 11 and
  before) don't load: the semaphores are part of the state (version 12).
- Sonic 3D Blast plays its intro: the BIOS service that reports an interrupt's routine now answers
  the routine the game installed, where it answered 0 and the game jumped to address 0.
- Games that install a DMA-end routine and then reset the CPU vector (Madden NFL 98, Soviet Strike and more) keep
  their routine: Blazing Dragons, D, NFL Quarterback Club 97, P.T.O. II, Shining Wisdom and Street Fighter Collection
  disc 2 now run on, and Soviet Strike plays its intro video.
- Panzer Dragoon II Zwei reaches its title screen and story intro. Save states from earlier builds (state version 12 and before) don't load (version 13).
