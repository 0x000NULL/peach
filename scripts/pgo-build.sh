#!/usr/bin/env bash
# Builds the desktop binaries (peach, peach-test) with profile-guided optimisation, training on
# our own test programs only (tests/roms/bin, MIT, committed), so any machine with the repo, CI
# included, regenerates the same profile: no disc, no title, nothing committed. The profile lives
# in target/pgo/ (never committed); the optimised binaries land in target/pgo-use/dist/.
#
#   scripts/pgo-build.sh [STEP...]      steps: instrument train merge use (default: all four)
#
# instrument: `--profile dist` with -Cprofile-generate into target/pgo-train (the build scripts'
#             own counters are dropped);
# train:      every program in tests/roms/bin headless for PGO_FRAMES frames (default 600),
#             except pgomix, the workload written for this (tests/roms/pgomix), for
#             PGO_MIX_FRAMES (default 3600: the best worst window of the variants measured, PROGRESS);
# PGO_JOBS:   cargo jobs (default 4);
# merge:      the counters into target/pgo/peach.profdata with the toolchain's llvm-profdata
#             (`rustup component add llvm-tools`), the LLVM version beside it;
# use:        `--profile dist` with -Cprofile-use into target/pgo-use.
#
# Results never depend on
# the profile (the core is deterministic): a stale one only loses gain.
set -euo pipefail
cd "$(dirname "$0")/.."
steps=("$@")
[ ${#steps[@]} -eq 0 ] && steps=(instrument train merge use)
frames=${PGO_FRAMES:-600}
mix_frames=${PGO_MIX_FRAMES:-3600}
jobs=${PGO_JOBS:-4}

llvm=$(rustc -vV | sed -n 's/^LLVM version: //p' | tr -d '\r')
host=$(rustc -vV | sed -n 's/^host: //p' | tr -d '\r')
profdata="$(rustc --print sysroot | tr -d '\r')/lib/rustlib/$host/bin/llvm-profdata"
[ -x "$profdata" ] || profdata="$profdata.exe"

win() { if command -v cygpath > /dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
raw=$(win "$PWD/target/pgo-train/raw")
prof=$(win "$PWD/target/pgo/peach.profdata")
bin=target/pgo-train/dist/peach-test
[ -x "$bin" ] || bin="$bin.exe"

for step in "${steps[@]}"; do
  case "$step" in
    instrument)
      rm -rf target/pgo-train/raw
      mkdir -p target/pgo-train/raw
      RUSTFLAGS="-Cprofile-generate=$raw" cargo build -j "$jobs" --profile dist -p peach-test \
        --bin peach-test --target-dir target/pgo-train
      # the build scripts ran instrumented too: only the training runs count
      rm -f target/pgo-train/raw/*.profraw
      bin=target/pgo-train/dist/peach-test
      [ -x "$bin" ] || bin="$bin.exe"
      ;;
    train)
      for cue in tests/roms/bin/*.cue; do
        n=$frames
        [ "$(basename "$cue" .cue)" = pgomix ] && n=$mix_frames
        echo "train: $(basename "$cue" .cue): $("$bin" "$cue" --frames "$n" 2>&1 | tail -1)"
      done
      ;;
    merge)
      if [ ! -x "$profdata" ]; then
        echo "no llvm-profdata in the toolchain: rustup component add llvm-tools" >&2
        exit 2
      fi
      if ! "$profdata" --version | grep -q "LLVM version $llvm"; then
        echo "llvm-profdata is not the toolchain's LLVM $llvm" >&2
        exit 2
      fi
      mkdir -p target/pgo
      "$profdata" merge -o "$prof" target/pgo-train/raw/*.profraw
      echo "$llvm" > target/pgo/LLVM
      echo "merge: target/pgo/peach.profdata ($(wc -c < target/pgo/peach.profdata) bytes, LLVM $llvm)"
      ;;
    use)
      RUSTFLAGS="-Cprofile-use=$prof" cargo build -j "$jobs" --profile dist -p peach-test \
        -p peach-frontend --target-dir target/pgo-use
      echo "use: target/pgo-use/dist/"
      ;;
    *)
      echo "unknown step $step (instrument train merge use)" >&2
      exit 2
      ;;
  esac
done
