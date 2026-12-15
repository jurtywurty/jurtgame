#!/bin/sh
# Builds the browser version into the folder given (default: web-build/): index.html, the
# game (jurtgame.wasm), miniquad's loader (gl.js, from the patched copy so the versions
# match), the storage plugin and the sound plugin (audio.js, from the patched quad-snd).
# Upload the folder's contents to any static web host.
# Needs: rustup target add wasm32-unknown-unknown
set -eu
cd "$(dirname "$0")/.."
out="${1:-web-build}"
cargo build --release --target wasm32-unknown-unknown --bin jurtgame
target="${CARGO_TARGET_DIR:-target}"
mkdir -p "$out"
cp "$target/wasm32-unknown-unknown/release/jurtgame.wasm" "$out/"
stamp=$(date +%s)
sed "s/?v=BUILD/?v=$stamp/g" web/index.html > "$out/index.html"
cp web/storage.js web/net.js "$out/"
cp patches/miniquad/js/gl.js "$out/"
cp patches/quad-snd/js/audio.js "$out/"
echo "web build in $out"
