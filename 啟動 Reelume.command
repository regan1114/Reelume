#!/bin/zsh
set -e
cd -- "${0:A:h}"
app_arch="$(uname -m)"
# Pick the most recently packaged build, including unversioned local builds.
latest_app=""
for release_dir in release/<->.<->.<->(/NnOn) release; do
  candidate=""
  if [[ "$app_arch" == "arm64" && -d "$release_dir/mac-arm64/Reelume.app" ]]; then
    candidate="$release_dir/mac-arm64/Reelume.app"
  elif [[ -d "$release_dir/mac/Reelume.app" ]]; then
    candidate="$release_dir/mac/Reelume.app"
  fi
  if [[ -n "$candidate" && ( -z "$latest_app" || "$candidate/Contents/Resources/app.asar" -nt "$latest_app/Contents/Resources/app.asar" ) ]]; then
    latest_app="$candidate"
  fi
done
if [[ -n "$latest_app" ]]; then
  exec open "$latest_app"
fi
if ! command -v node >/dev/null 2>&1 && [[ -f "$HOME/.nvm/nvm.sh" ]]; then
  source "$HOME/.nvm/nvm.sh"
fi
npm run desktop
