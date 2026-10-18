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

for dir in "$ROMS"/*/; do
    name="$(basename "$dir")"
    case "$name" in common|bin|build) continue ;; esac
    srcs="$(find "$dir" -maxdepth 1 \( -name '*.c' -o -name '*.S' \) | LC_ALL=C sort)"
    [ -n "$srcs" ] || continue
    # shellcheck disable=SC2086
    sh-elf-gcc $CFLAGS -T "$COMMON/peach.ld" -Wl,--build-id=none -Wl,--no-warn-rwx-segments -o "$OUT/$name.elf" \
        "$COMMON/crt0.S" "$COMMON/mrt.c" $srcs
    sh-elf-objcopy -O binary "$OUT/$name.elf" "$OUT/$name.bin"
done
# our IP code (placed after the system ID by peach-mkdisc)
sh-elf-gcc -m2 -mb -c -o "$OUT/ip.o" "$COMMON/ip.S"
sh-elf-objcopy -O binary "$OUT/ip.o" "$OUT/ip.code"
sh-elf-gcc --version | head -1 > "$OUT/compiler.txt"
