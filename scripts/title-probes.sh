#!/usr/bin/env bash
# Title probes (the nightly; .github/workflows/nightly.yml). Each title in scripts/title-probes.txt
# runs headless from a temporary copy of its disc folder for its frames; the run's exit code, its
# counts and the hashes of the pictures it drew go to <out>/<name>.log (never a frame or the
# disc), and the probe's floors are checked. A probe below a floor is red; nothing is pinned or
# raised automatically (floors move by hand, in a commit).
#
# usage: scripts/title-probes.sh <peach-test binary> <out dir> [name...]
# env:   PEACH_ROMS (required: the read-only disc folder, with its MANIFEST of sha1s),
#        PROBE_TMP (default /tmp), PROBE_JOBS (probes at once, default 1, at most 3),
#        PROBE_BASELINE=1 (print the measured values, check nothing),
#        HEAVY_LOCK_OWNER (when set, each probe holds a title slot from ~/work/heavy-lock.sh),
#        PROBE_SLOTS (when set, a file each slot's path is appended to as it is taken, so the
#        caller can release exactly those after a cancelled run).
# A probe starts only with MemAvailable >= 8 GB (HEAVY-BUILD-LOCK's title slot) and room in
# PROBE_TMP for its disc folder plus 1 GB; until then it waits. Each copy is checked against
# MANIFEST: a missing or mismatched file is red. Nothing is ever written in PEACH_ROMS.
# exit:  0 every probe green, 1 some probe red, 2 a usage or setup error.
set -u
bin=${1:?usage: title-probes.sh <peach-test> <out dir> [name...]}
out=${2:?usage: title-probes.sh <peach-test> <out dir> [name...]}
shift 2
: "${PEACH_ROMS:?PEACH_ROMS must name the disc folder}"
here=$(cd "$(dirname "$0")" && pwd)
table=$here/title-probes.txt
jobs=${PROBE_JOBS:-1}
[ "$jobs" -ge 1 ] && [ "$jobs" -le 3 ] || { echo "PROBE_JOBS is 1-3" >&2; exit 2; }
mkdir -p "$out" || exit 2
[ -f "$PEACH_ROMS/MANIFEST" ] || { echo "no MANIFEST in $PEACH_ROMS" >&2; exit 2; }
if [ -n "${HEAVY_LOCK_OWNER:-}" ]; then
  . "${HEAVY_LOCK_SH:-$HOME/work/heavy-lock.sh}" || exit 2
fi

# MemAvailable (MemFree where the kernel has no MemAvailable, e.g. Git Bash), in GB
mem_gb() { awk '/^MemAvailable:/{a=$2} /^MemFree:/{f=$2} END{v=a?a:f; if (v) print int(v/1048576)}' /proc/meminfo 2>/dev/null; }
free_kb() { df -Pk "$1" | awk 'NR==2 {print $4}'; }
# what the room check reads must be readable, or every probe would wait forever
[[ $(mem_gb) =~ ^[0-9]+$ ]] || { echo "cannot read free memory from /proc/meminfo" >&2; exit 2; }
[[ $(free_kb "${PROBE_TMP:-/tmp}") =~ ^[0-9]+$ ]] || { echo "cannot read free space in ${PROBE_TMP:-/tmp}" >&2; exit 2; }

# Waits until the box has room for one more probe of disc folder `dir`.
wait_room() {
  local need_kb
  need_kb=$(( $(du -sk "$PEACH_ROMS/$1" | cut -f1) + 1048576 ))
  until [ "$(mem_gb)" -ge 8 ] && [ "$(free_kb "${PROBE_TMP:-/tmp}")" -ge "$need_kb" ]; do sleep 30; done
}

# One probe: name|disc|frames|checks|env|input. Writes <out>/<name>.log and <out>/<name>.verdict.
probe() {
  local name=$1 disc=$2 frames=$3 checks=$4 vars=$5 input=$6 tmp lock="" log=$out/$name.log
  local dir=${disc%%/*} v presses=()
  red() { echo "$1" >>"$log"; echo red >>"$log"; echo red >"$out/$name.verdict"; }
  : >"$log"
  [ -e "$PEACH_ROMS/$disc" ] || { red "missing disc: $disc"; return; }
  for v in $vars; do
    [[ $v =~ ^[A-Z][A-Z0-9_]*=[^[:space:]]*$ ]] || { red "bad env field: $v"; return; }
  done
  for v in $input; do
    [[ $v =~ ^[0-9]+(\+[0-9]+)?:[A-Za-z]+(\+[A-Za-z]+)*$ ]] || { red "bad input field: $v"; return; }
    presses+=(--press "$v")
  done
  wait_room "$dir"
  if [ -n "${HEAVY_LOCK_OWNER:-}" ]; then
    lock=$(wait_slot title "peach: nightly probe $name")
    [ -n "${PROBE_SLOTS:-}" ] && echo "$lock" >>"$PROBE_SLOTS"
  fi
  tmp=$(mktemp -d "${PROBE_TMP:-/tmp}/peach-probe.XXXXXX")
  cp -r "$PEACH_ROMS/$dir" "$tmp/"
  # the copy against MANIFEST: every file it lists for this folder, and nothing it doesn't
  local listed bad
  # sha1sum's lines: "<sha1>  <path>", or "<sha1> *<path>" in binary mode
  listed=$(awk -v d="$dir/" '!/^#/ && index(substr($0, 43), d) == 1' "$PEACH_ROMS/MANIFEST")
  bad=$( { [ -n "$listed" ] || echo "no MANIFEST entries for $dir"
           [ -n "$listed" ] && (cd "$tmp" && sha1sum -c --quiet <<<"$listed" 2>&1)
           [ -n "$listed" ] && [ "$(find "$tmp/$dir" -type f | wc -l)" != "$(grep -c . <<<"$listed")" ] &&
             echo "file count differs from MANIFEST"; } )
  if [ -n "$bad" ]; then
    chmod -R u+w "$tmp" && rm -rf "$tmp"
    [ -n "$lock" ] && release_slot "$lock"
    red "disc copy does not match MANIFEST: $bad"
    return
  fi
  # shellcheck disable=SC2086 # the env field is KEY=VAL words, checked above
  env $vars "$bin" "$tmp/$disc" --frames "$frames" --hash-every 30 --cpu "${presses[@]}" >"$tmp/run.txt" 2>&1
  local code=$?
  {
    echo "probe $name: $disc, $frames frames${vars:+, env $vars}${input:+, input $input}, exit $code"
    grep -m1 '^frame ' "$tmp/run.txt"
    echo "unhandled $(grep -c 'unhandled exception' "$tmp/run.txt")"
    echo "screens $(grep '^frames ' "$tmp/run.txt" | awk '{print $3}' | sort -u | wc -l)"
    echo "services $(grep -c 'unknown BIOS service' "$tmp/run.txt")"
    echo "bup $(grep -c 'BUP entry' "$tmp/run.txt")"
    grep '^default traps ' "$tmp/run.txt"
    grep '^frames ' "$tmp/run.txt"
  } >"$log"
  chmod -R u+w "$tmp" && rm -rf "$tmp"
  [ -n "$lock" ] && release_slot "$lock"
  # the measured values
  local unhandled screens defaulttraps
  unhandled=$(awk '$1=="unhandled" {print $2}' "$log")
  screens=$(awk '$1=="screens" {print $2}' "$log")
  # interrupts taken with no handler, both CPUs (a storm shows as a large number)
  defaulttraps=$(awk '$1=="default" && $2=="traps" {s+=$6} END {print s+0}' "$log")
  local values="exit=$code unhandled=${unhandled:-?} screens=${screens:-0} defaulttraps=$defaulttraps"
  echo "values $values" >>"$log"
  if [ -n "${PROBE_BASELINE:-}" ]; then
    echo baseline >"$out/$name.verdict"
    return
  fi
  local verdict=green c key op want got
  [ "$code" = 0 ] || { verdict=red; echo "red: exit $code" >>"$log"; }
  for c in $checks; do
    key=${c%%[<>=]*}; op=${c#"$key"}; want=${op#>=}; want=${want#=}; op=${op%"$want"}
    got=$(echo "$values" | tr ' ' '\n' | awk -F= -v k="$key" '$1==k {print $2}')
    case $op in
      ">=") [ "${got:-0}" -ge "$want" ] 2>/dev/null || { verdict=red; echo "red: $key $got < $want" >>"$log"; } ;;
      "=") [ "${got:-x}" = "$want" ] || { verdict=red; echo "red: $key $got != $want" >>"$log"; } ;;
      *) verdict=red; echo "red: bad check $c" >>"$log" ;;
    esac
  done
  echo "$verdict" >>"$log"
  echo "$verdict" >"$out/$name.verdict"
}

running=0
while IFS='|' read -r name disc frames checks vars input; do
  trim() { sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' <<<"$1"; }
  name=$(trim "$name"); disc=$(trim "$disc"); frames=$(trim "$frames"); checks=$(trim "$checks"); vars=$(trim "${vars:-}"); input=$(trim "${input:-}")
  case $name in ''|'#'*) continue ;; esac
  if [ $# -gt 0 ]; then
    case " $* " in *" $name "*) ;; *) continue ;; esac
  fi
  probe "$name" "$disc" "$frames" "$checks" "$vars" "$input" &
  running=$((running + 1))
  if [ $running -ge "$jobs" ]; then wait -n; running=$((running - 1)); fi
done <"$table"
wait

status=0
for v in "$out"/*.verdict; do
  [ -e "$v" ] || { echo "no probes ran" >&2; exit 2; }
  n=$(basename "$v" .verdict)
  printf '%-8s %-8s %s\n' "$n" "$(cat "$v")" "$(grep '^values ' "$out/$n.log" | cut -d' ' -f2-)"
  [ "$(cat "$v")" = red ] && status=1
done
exit $status
