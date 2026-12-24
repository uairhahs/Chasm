#!/usr/bin/env bash
# Fuzz every target at once for $1 seconds (60). Run it in `nix develop .#fuzz`.
# What a target finds is left in fuzz/artifacts/<target>, its corpus in
# fuzz/corpus/<target>.
set -uo pipefail
cd "$(dirname "$0")/.."
seconds=${1:-60}
logs=$(mktemp -d)
cargo fuzz build || exit 1
declare -A jobs
for target in $(cargo fuzz list); do
  mkdir -p "fuzz/corpus/$target"
  seeds=(chasm-core/tests/fixtures)
  [[ $target == png ]] && seeds+=(chasm-core/builtin/png)
  # A theme image may be big; a single allocation past 1 GiB is a bug.
  cargo fuzz run "$target" "fuzz/corpus/$target" "${seeds[@]}" -- \
    -max_total_time="$seconds" -timeout=10 -malloc_limit_mb=1024 -rss_limit_mb=4096 \
    -max_len=65536 -print_final_stats=1 >"$logs/$target" 2>&1 &
  jobs[$target]=$!
done
failed=0
for target in "${!jobs[@]}"; do
  if wait "${jobs[$target]}"; then
    echo "$target: ok, $(sed -n 's/^stat::number_of_executed_units: *//p' "$logs/$target") runs"
  else
    failed=1
    echo "$target: FAILED"
    grep -aE 'panicked at|SUMMARY|ERROR|^\s+(left|right):|Test unit written' -A3 "$logs/$target" | head -40
  fi
done
exit $failed
