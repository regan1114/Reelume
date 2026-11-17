#!/bin/sh
set -eu
REELUME_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ -x "$REELUME_ROOT/.build-tools/rust/cargo/bin/cargo" ]; then
  export CARGO_HOME="$REELUME_ROOT/.build-tools/rust/cargo"
  export RUSTUP_HOME="$REELUME_ROOT/.build-tools/rust/rustup"
  REELUME_CARGO="$CARGO_HOME/bin/cargo"
else
  REELUME_CARGO=cargo
fi
export CARGO_TARGET_DIR="$REELUME_ROOT/native/target"
export CARGO="$REELUME_CARGO"
REELUME_COMMAND=${1:-run}
if [ "$#" -gt 0 ]; then shift; fi
exec "$REELUME_CARGO" "$REELUME_COMMAND" --manifest-path "$REELUME_ROOT/Cargo.toml" "$@"
