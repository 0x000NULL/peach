# Peach: quick start

Peach is a Sega Saturn emulator, Fruit Basket No. 13. It has its own library, a pause panel, save-state
slots, fast-forward and resume where you left off. It plays disc images:
- `.cue` with its `.bin` files
- `.chd` and `.iso`
- `.m3u` playlists for games on several discs

You don't need a BIOS, CD block or SMPC ROM, because Peach boots the disc itself.

## Run it

- Windows: unzip, then double-click `peach.exe` or run it from a terminal.
- macOS (x64 and arm64): run `tar xzf peach-*.tar.gz`, then `./peach`.
  - The binary isn't notarised, so the first launch may need *System Settings › Privacy &
    Security › Open Anyway*.
- Linux: run `tar xzf peach-*.tar.gz`, then `./peach`. It needs ALSA (`libasound2`) and an X11 or
  XWayland display.

If you run it with no arguments, the library opens. Add your game folder in *Settings › System*,
or give it on the command line:

```
peach --library "D:\Games\Saturn"
peach "D:\Games\Saturn\Some Game (USA)\Some Game (USA).cue"   # play straight away
peach --slot 2 "Some Game (USA).cue"                          # start from save-state slot 2 (1-8)
peach --no-resume "Some Game (USA).cue"                       # start fresh, without the resume point
peach --fullscreen --exit-on-quit "Some Game (USA).cue"       # for launchers and the couch
peach --region j "Some Game (Japan).cue"                      # the console's region for this run
```

`--fullscreen` is for that run only (nothing is saved). `--exit-on-quit` makes Quit in the pause panel close
the program instead of opening the library. Otherwise, the region follows the disc. *Settings ›
System* can fix it.

## The picture

The picture is always 4:3. *Integer* scales by whole steps of 240 lines. *Fill* makes the picture as large as
the window allows. Games that switch to high resolution or interlace keep the same picture size.

## Controllers (defaults, rebindable in Settings)

The same layout as Plum and the Fruit Basket apps:

| Saturn | Keyboard | Gamepad |
|---|---|---|
| A / B / C | Z / X / C | West / South / East |
| X / Y / Z | A / S / D | left bumper / North / right bumper |
| L / R | Q / W | left / right trigger |
| Start | Enter | Start |
| D-pad | arrows | D-pad, or the left stick |

In the menus, X (South on a pad) chooses and C (East) goes back.

The keyboard and the first gamepad are player 1, and the second gamepad is player 2. *Settings › Controls*
chooses what each port holds: the Saturn pad (the default), the **analog device**, or nothing. On the analog
device, the left stick is the analog stick and the right trigger is its analog Z. On the keyboard, the arrows
push the stick and Left Shift makes it half way.

Other keys:
- Esc pause, Tab fast-forward, N field step (paused)
- F5 save state, F7 load state, F2 the states screen
- F6 write the backup RAM now, F4 reset
- F11 full screen, F12 screenshot

## Files

The console's backup RAM, where games save, is one file for every game:
`<data dir>/peach/internal.bup` (`%APPDATA%\peach\internal.bup` on Windows). A `.bak` sits beside it. Save
states go next to the disc as `<game>.s<N>.state`, each with a picture. Slot 9 is the
resume point. A save state never rolls the backup RAM back.

## What runs

`docs/COMPAT.md` lists every game and test program checked. Many games do not get far yet.
