#!/bin/sh
set -eu
REELUME_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REELUME_APP="$REELUME_ROOT/release/mac/Reelume.app"
if [ -x "$REELUME_APP/Contents/MacOS/reelume-native" ]; then
  exec open "$REELUME_APP"
fi
exec "$REELUME_ROOT/scripts/native-rust.sh" run --release --locked
