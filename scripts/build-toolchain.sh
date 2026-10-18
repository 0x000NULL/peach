#!/usr/bin/env bash
# Builds Peach's test-program toolchain image (scripts/toolchain/Dockerfile) and prints its tag.
# The GNU tarballs are downloaded into tools/dl (gitignored) and must match the sha256 in
# scripts/rom-toolchain-pin.txt. The tag is derived from the pin and the Dockerfile, so a changed
# pin builds a new image; an existing image with the tag is reused.
#
# Heavy (it builds gcc): run it on a machine with room for a gcc build.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PIN="$ROOT/scripts/rom-toolchain-pin.txt"
DF="$ROOT/scripts/toolchain/Dockerfile"
DL="$ROOT/tools/dl"
pin() { awk -v k="$1" '$1 == k { print $'"$2"' }' "$PIN"; }

TAG="peach-roms:$(cat "$PIN" "$DF" | sha256sum | cut -c1-12)"
if docker image inspect "$TAG" >/dev/null 2>&1; then
    echo "$TAG"
    exit 0
fi

mkdir -p "$DL"
for k in binutils gcc; do
    name="$(pin "$k" 2)"; url="$(pin "$k" 3)"; sum="$(pin "$k" 4)"
    f="$DL/$name.tar.xz"
    [ -f "$f" ] || curl -sfL -o "$f" "$url"
    echo "$sum  $f" | sha256sum -c --quiet - >&2
done

docker build -q -t "$TAG" -f "$DF" \
    --build-arg BASE="$(pin image 2)" --build-arg SNAPSHOT="$(pin snapshot 2)" \
    --build-arg BINUTILS="$(pin binutils 2)" --build-arg GCC="$(pin gcc 2)" "$DL" >&2
echo "$TAG"
