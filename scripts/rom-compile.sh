#!/bin/sh
# Runs inside the toolchain container (scripts/build-test-roms.sh): compiles each program under
# tests/roms/<name>/ (C and .S files) with tests/roms/common into tests/roms/build/<name>.elf and
# a flat <name>.bin loaded at 06004000h, and records the compiler in build/compiler.txt.
set -eu

ROMS=/src/tests/roms
OUT="$ROMS/build"
COMMON="$ROMS/common"
mkdir -p "$OUT"

CFLAGS="-m2 -mb -O2 -ffreestanding -fno-builtin -fno-tree-loop-distribute-patterns -nostdlib -nostartfiles -fno-pic -Wall -Wextra -Werror -I$COMMON"

# A program's snd/ directory is its 68000 sound program (Debian's m68k cross gcc, freestanding):
# a flat image from sound RAM 0 in build/snd/<name>-snd.bin, which the SH-2 side .incbin's.
M68K_CFLAGS="-m68000 -O2 -ffreestanding -fno-builtin -nostdlib -nostartfiles -fno-pic -fno-pie -Wall -Wextra -Werror"
mkdir -p "$OUT/snd"

for dir in "$ROMS"/*/; do
    name="$(basename "$dir")"
    case "$name" in common|bin|build) continue ;; esac
    srcs="$(find "$dir" -maxdepth 1 \( -name '*.c' -o -name '*.S' \) | LC_ALL=C sort)"
    [ -n "$srcs" ] || continue
    if [ -d "$dir/snd" ]; then
        snd="$(find "$dir/snd" -maxdepth 1 \( -name '*.c' -o -name '*.S' \) | LC_ALL=C sort)"
        # shellcheck disable=SC2086
        m68k-linux-gnu-gcc $M68K_CFLAGS -T "$dir/snd/snd.ld" -Wl,--build-id=none -Wl,--no-warn-rwx-segments -Wl,-z,noexecstack \
            -o "$OUT/snd/$name-snd.elf" $snd
        m68k-linux-gnu-objcopy -O binary "$OUT/snd/$name-snd.elf" "$OUT/snd/$name-snd.bin"
    fi
    # shellcheck disable=SC2086
    sh-elf-gcc $CFLAGS -Wa,-I"$OUT/snd" -T "$COMMON/peach.ld" -Wl,--build-id=none -Wl,--no-warn-rwx-segments -o "$OUT/$name.elf" \
        "$COMMON/crt0.S" "$COMMON/mrt.c" $srcs
    sh-elf-objcopy -O binary "$OUT/$name.elf" "$OUT/$name.bin"
done
# our IP code (placed after the system ID by peach-mkdisc)
sh-elf-gcc -m2 -mb -c -o "$OUT/ip.o" "$COMMON/ip.S"
sh-elf-objcopy -O binary "$OUT/ip.o" "$OUT/ip.code"
echo "$(sh-elf-gcc --version | head -1); sound: $(m68k-linux-gnu-gcc --version | head -1)" > "$OUT/compiler.txt"
