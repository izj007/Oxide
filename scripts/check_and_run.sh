#!/usr/bin/env bash
set -euo pipefail

echo "[1/3] Running workspace unit tests..."
cargo test --workspace

echo "[2/3] Checking clippy & build..."
cargo check --workspace

echo "[3/3] Launching Oxide (GPUI + GPUI-Kit)..."
cargo run -p oxide-desktop
