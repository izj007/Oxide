$ErrorActionPreference = "Stop"

Write-Host "[1/3] Running workspace unit tests..."
cargo test --workspace

Write-Host "[2/3] Checking workspace compilation..."
cargo check --workspace

Write-Host "[3/3] Launching Oxide (GPUI + GPUI-Kit)..."
cargo run -p oxide-desktop
