#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -I -c 'import gi; gi.require_version("Atspi","2.0")'
cargo test --locked
python3 -m unittest test_controls
cargo build --release --locked
exec ./target/release/codex-anywhere-assistant-linux --probe --sidebar
