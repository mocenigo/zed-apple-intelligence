#!/bin/sh
# Builds the extension and language server and installs both into Zed's extension directory.
set -e
cd "$(dirname "$0")"
ZED="$HOME/Library/Application Support/Zed/extensions"
cargo build --release --target wasm32-wasip2
(cd server && cargo build --release)
mkdir -p "$ZED/installed/apple-intelligence" "$ZED/work/apple-intelligence"
cp target/wasm32-wasip2/release/zed_apple_intelligence.wasm "$ZED/installed/apple-intelligence/extension.wasm"
{ cat extension.toml; printf '\n[lib]\nkind = "Rust"\nversion = "0.7.0"\n'; } > "$ZED/installed/apple-intelligence/extension.toml"
cp server/target/release/apple-intelligence-lsp "$ZED/work/apple-intelligence/"
echo "Installed. Restart Zed."
