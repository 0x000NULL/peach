#!/usr/bin/env bash
# Builds Peach's own test programs (tests/roms, MIT) into tests/roms/bin and writes its MANIFEST.
# Run it after any change under tests/roms and commit the result (CI does not build them).
#
# 1. scripts/rom-compile.sh in the pinned toolchain image (scripts/build-toolchain.sh) -> ELF and
#    flat binaries;
# 2. peach-mkdisc (ours) packs each program as a disc: <name>.cue + <name>.bin, with our own
#    IP.BIN (never Sega's security code). It runs with the host's cargo, or in the rust image
#    named by RUST_IMAGE when cargo is missing.
# Same sources + same pin = byte-identical outputs.
#
# Needs Docker.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAG="$(bash "$ROOT/scripts/build-toolchain.sh")"
ROMS="$ROOT/tests/roms"
BIN="$ROMS/bin"

MOUNT="$ROOT"
USER_ARGS=()
if command -v cygpath >/dev/null 2>&1; then
    MOUNT="$(cygpath -w "$ROOT")"
else
    USER_ARGS=(--user "$(id -u):$(id -g)")
fi
rm -rf "$ROMS/build"
MSYS_NO_PATHCONV=1 docker run --rm "${USER_ARGS[@]}" -v "$MOUNT:/src" "$TAG" sh /src/scripts/rom-compile.sh

mkdir -p "$BIN"
mkdisc() {
    if command -v cargo >/dev/null 2>&1; then
        (cd "$ROOT" && cargo run --quiet --release -p peach-test --bin peach-mkdisc -- "$@")
    else
        MSYS_NO_PATHCONV=1 docker run --rm "${USER_ARGS[@]}" -e CARGO_HOME=/src/target/cargo-home -v "$MOUNT:/src" -w /src \
            -e RUSTUP_TOOLCHAIN=1.99.0 "${RUST_IMAGE:-rust:1.99.0}" cargo run --quiet --release -p peach-test --bin peach-mkdisc -- "$@"
    fi
}
for b in "$ROMS"/build/*.bin; do
    name="$(basename "$b" .bin)"
    upper="$(echo "$name" | tr '[:lower:]' '[:upper:]')"
    # a program's areas file gives its IP.BIN area symbols (paltest: "E", a PAL machine), else
    # mkdisc's default
    areas=()
    [ -f "$ROMS/$name/areas" ] && areas=(--areas "$(tr -d '[:space:]' < "$ROMS/$name/areas")")
    mkdisc --first "tests/roms/build/$name.bin" --ip-code tests/roms/build/ip.code --name "$upper.BIN" --title "PEACH $upper" \
        --product "PEACH-TEST" "${areas[@]}" --out "tests/roms/bin/$name"
done
compiler="$(cat "$ROMS/build/compiler.txt")"
rm -rf "$ROMS/build"

# MANIFEST: the toolchain, then the SHA-1 of every source that builds the programs, then of each
# output. own_programs_are_current (peach-test) fails when a source changes without a rebuild.
(
    cd "$ROOT"
    echo "# tests/roms: sources, then outputs (scripts/build-test-roms.sh)"
    echo "# image $TAG"
    echo "# compiler $compiler"
    find tests/roms -type f ! -path 'tests/roms/bin/*' | LC_ALL=C sort | xargs sha1sum
    find scripts/rom-compile.sh scripts/rom-toolchain-pin.txt scripts/toolchain/Dockerfile peach-test/src/bin/mkdisc.rs \
        peach-core/src/disc/testdisc.rs peach-core/src/disc/ip.rs -type f | LC_ALL=C sort | xargs sha1sum
    find tests/roms/bin \( -name '*.cue' -o -name '*.bin' \) | LC_ALL=C sort | xargs sha1sum
) > "$BIN/MANIFEST"
echo "tests/roms/bin:"
cat "$BIN/MANIFEST"
