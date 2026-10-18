# Compatibility

Every test program and title, with its result. Goldens are pinned only after a reviewer
reviews a contact sheet; PNGs from commercial discs are never committed.

## Our own test programs (`tests/roms`, MIT)

| Program | Disc | Result | Gate |
|---|---|---|---|
| hello | hello.cue (our IP.BIN, `HELLO.BIN` as the first-read file at 06004000h) | Builds; its header and area codes read back, also through a CHD and an `.m3u`. Runs from M1 | `peach-test/tests/own_roms.rs` (M0) |

## Exit titles (`PEACH_ROMS`, RomM platform `saturn`)

| Title | Product | Areas | Tracks | Role | Result |
|---|---|---|---|---|---|
| Guardian Heroes (USA) | MK-81035 | UT | 1 data + 23 audio | VDP2-heavy 2D | header reads (M0) |
| Panzer Dragoon II Zwei (USA) | MK-81022 | JTU | 1 + 3 | VDP1 3D over a rotation floor | header reads (M0) |
| Virtua Fighter 2 (USA) (RE) | MK-81014 | U | 1 + 33 | both SH-2s, 704-wide hi-res | header reads (M0) |
| X-Men vs. Street Fighter (Japan) (3M) | T-1226G | J | 1 + 40 | the 4 MB RAM cart | header reads (M0) |
| Daytona USA (USA) | MK-81200 | BKUT | 1 + 21 | CD-DA music, 3D pad | header reads (M0) |
| Panzer Dragoon Saga (USA) (Disc 1) | MK-81307 | U | 1 + 2 | RPG, FMV, disc 1 of 4 | header reads (M0) |

## Not possible without a BIOS

Documented per title as found, never worked around with a dump: titles that read or checksum the
BIOS ROM or call it at undocumented addresses, the MPEG/Video CD card, the BIOS's own CD player
and memory manager screens, exact BIOS boot timing.
