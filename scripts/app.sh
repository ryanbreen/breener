#!/bin/bash
# Make Breener.app: scripts/app.sh [FOLDER]. It is signed for this Mac alone.
set -e
cd "$(dirname "$0")/.."
python3 scripts/deps.py
cargo build --release --manifest-path deps/breengel/Cargo.toml -p breengel-bundle --target-dir target/bundle
target/bundle/release/breengel-bundle breener --name Breener --id com.ryanbreen.breener --icon crates/app/icon.png --opens --to "${1:-target/apps}"
