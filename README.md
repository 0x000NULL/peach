# Peach

[![Download the Fruit Basket launcher](https://img.shields.io/badge/download-Fruit%20Basket%20launcher-c0392b)](https://projects.ethanaldrich.net/fruit-basket/launcher/) [![Latest release](https://img.shields.io/github/v/release/0x000NULL/peach?label=release)](https://github.com/0x000NULL/peach/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/peach/total?label=GitHub%20downloads)](https://github.com/0x000NULL/peach/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/peach)](LICENSE)

Or download Peach alone: https://projects.ethanaldrich.net/fruit-basket/peach/ · Compatibility list: https://projects.ethanaldrich.net/fruit-basket/peach/compat.txt.html

Peach is Fruit Basket No. 13. It's a Sega Saturn emulator written from scratch in Rust. It only plays disc
images (`.cue`/`.bin`, `.chd`, `.iso`, `.m3u`). It never uses a BIOS, CD block or SMPC ROM. Peach boots the
disc's own IP.BIN through its own high-level BIOS. VDP1 and VDP2 are drawn in software.

It's a work in progress. `CHANGELOG.md` has what changed. `QUICKSTART.md` has the keys, the files it opens and
how to run it. Compatibility is in `docs/COMPAT.md`, and the sources Peach is written from are in
`docs/SOURCES.md`. Building, testing and the project's rules are in `CONTRIBUTING.md`.

```
cargo run --release -p peach-frontend -- --headless --frames 60 --dump out.png <game.cue>
```

## How it's built

Most of this code is written by an AI coding agent. I set the rules it works under and the
documents it can use. I write some of the code myself and review the rest. I test the builds by
hand and decide what ships. `docs/SOURCES.md` lists what it's written from, and
`docs/COMPAT.md` lists what was tested.

## Licence

MIT licensed (see `LICENSE`). The Fruit Basket and Peach names, marks and icons are not covered
by the MIT License. See `NOTICE`.
