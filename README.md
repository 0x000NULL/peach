# Peach

Fruit Basket No. 13: a from-scratch Sega Saturn emulator in Rust. Disc images only (`.cue`/`.bin`,
`.chd`, `.iso`, `.m3u`), with no BIOS, CD block or SMPC ROM, ever: Peach boots the disc's own
IP.BIN through its own high-level BIOS. VDP1 and VDP2 are drawn in software.

Work in progress; see `PROGRESS.md`. Compatibility is in `docs/COMPAT.md`, and the sources Peach
is written from are in `docs/CLEAN-ROOM.md`.

```
cargo run --release -p peach-frontend -- --headless --frames 60 --dump out.png <game.cue>
```

MIT licensed.
