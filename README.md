# Peach

[![Download the Fruit Basket launcher](https://img.shields.io/badge/download-Fruit%20Basket%20launcher-c0392b)](https://projects.ethanaldrich.net/fruit-basket/launcher/) [![Latest release](https://img.shields.io/github/v/release/0x000NULL/peach?label=release)](https://github.com/0x000NULL/peach/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/peach/total?label=GitHub%20downloads)](https://github.com/0x000NULL/peach/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/peach)](LICENSE)

Or download Peach alone: https://projects.ethanaldrich.net/fruit-basket/peach/ · Compatibility list: https://projects.ethanaldrich.net/fruit-basket/peach/compat.txt.html

Peach is Fruit Basket No. 13. It's a from-scratch Sega Saturn emulator in Rust. It only plays disc images
(`.cue`/`.bin`, `.chd`, `.iso`, `.m3u`), and it never uses a BIOS, CD block or SMPC ROM. Peach boots the disc's own
IP.BIN through its own high-level BIOS. VDP1 and VDP2 are drawn in software.

It's a work in progress. `CHANGELOG.md` has what changed, and `QUICKSTART.md` has the keys, the files it opens and
how to run it. Compatibility is in `docs/COMPAT.md`, the sources Peach is written from are in `docs/CLEAN-ROOM.md`,
and building, testing and the project's rules are in `CONTRIBUTING.md`.

```
cargo run --release -p peach-frontend -- --headless --frames 60 --dump out.png <game.cue>
```

MIT licensed (see `LICENSE`). The Fruit Basket and Peach names, marks and icons are not covered
by the MIT License; see `NOTICE`.
