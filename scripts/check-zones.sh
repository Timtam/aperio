#!/usr/bin/env bash
# Aperio reads time zones from one place: cal-zone, with the tzdata release bundled in
# jiff-tzdb. Holds the workspace in the current folder to it. The core's asks for itself, and
# each app for its own: what an app brings in besides is in its lock file alone.
#
#   scripts/check-zones.sh <the crates that may read jiff-tzdb>…
set -euo pipefail

# chrono-tz (unmaintained, tzdata 2025b) left the build on 2026-11-21: every zone is
# cal-zone's. The lockfile is the whole graph, every target and dev-dependency included;
# `cargo tree` is the control that the question is asked of a real graph.
if grep -n -x 'name = "chrono-tz"' Cargo.lock; then
  echo "chrono-tz is back in Cargo.lock"
  exit 1
fi
out=$(cargo tree --workspace --target all -e all -i chrono-tz 2>&1 || true)
grep -q "did not match any packages" <<<"$out" || { echo "$out"; exit 1; }

# jiff reads zones only from the bytes cal-zone hands it. Its default features would make it
# look for the operating system's zone database (tz-system, tzdb-zoneinfo, tzdb-concatenated)
# or bundle its own copy; a crate that turned one on would bring that into the binary although
# cal-zone never asks it. The `std` line is the control.
features=$(cargo tree --workspace --target all -e features -i jiff --prefix none)
grep -q 'jiff feature "std"' <<<"$features" || { echo "$features"; exit 1; }
for f in tz-system tzdb-zoneinfo tzdb-concatenated tzdb-bundle-platform tzdb-bundle-always static static-tz; do
  if grep -q "jiff feature \"$f\"" <<<"$features"; then
    echo "jiff feature $f is on:"
    echo "$features"
    exit 1
  fi
done

# Only cal-zone reads zone data: it is the one crate that depends on jiff, and the core's
# xtask the only other one that reads jiff-tzdb (its names and release, for tz-list).
# Everything else asks cal_core::Zone, so the rules stay in one place and clippy.toml's
# database ban cannot be walked around through a direct dependency.
direct() {
  cargo tree --workspace --target all -e normal,build,dev -i "$1" --depth 1 --prefix none |
    tail -n +2 | sed -E 's/ v[0-9].*//' | sort -u | tr '\n' ' '
}
jiff=$(direct jiff)
tzdb=$(direct jiff-tzdb)
echo "jiff: $jiff"
echo "jiff-tzdb: $tzdb"
[ "$jiff" = "cal-zone " ] || { echo "only cal-zone may depend on jiff"; exit 1; }
[ "$tzdb" = "$* " ] || { echo "only $* may depend on jiff-tzdb"; exit 1; }
