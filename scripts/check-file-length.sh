#!/usr/bin/env bash
# Warns (never fails) about medium source files over a line-count threshold.
# Run from the repo root, e.g. by the pre-commit hook in
# neuron/.pre-commit-config.yaml — this lives here since the check is
# medium-specific, not because medium owns the hook config.
set -uo pipefail

THRESHOLD=500
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

long_files="$(
  find "$ROOT/src" "$ROOT/src-tauri/src" -type f \
    \( -name '*.rs' -o -name '*.ts' -o -name '*.tsx' -o -name '*.js' \) \
    -not -path '*/target/*' \
    -print0 \
  | xargs -0 wc -l \
  | awk -v threshold="$THRESHOLD" '$1 > threshold && $2 != "total" { print $1, $2 }'
)"

if [ -n "$long_files" ]; then
  echo "⚠️  medium: files over $THRESHOLD lines (consider splitting up):"
  echo "$long_files" | while read -r count path; do
    echo "   $count  $path"
  done
fi

exit 0
