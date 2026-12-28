#!/usr/bin/env sh
# Test, then build the app and its Windows installer. Run from anywhere: sh tools/build.sh
# Needs Rust, the Microsoft C++ build tools, Node (for the Tauri CLI) and:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock> --locked
# "sh tools/build.sh ui" builds only the interface, "sh tools/build.sh extension" the VS Code .vsix.
set -e
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.cargo/bin"

cargo build -p csv-lite-ui --target wasm32-unknown-unknown --release
wasm-bindgen --target web --no-typescript --out-dir target/ui-dist --out-name app \
    target/wasm32-unknown-unknown/release/csv-lite-ui.wasm

# The VS Code extension ships the same interface.
mkdir -p dist
cp target/ui-dist/app.js target/ui-dist/app_bg.wasm crates/ui/assets/viewer.css crates/ui/assets/shell.css dist/
[ "$1" = ui ] && exit 0
if [ "$1" = extension ]; then
    cargo test
    npx -y @vscode/vsce package
    exit 0
fi

cargo test
(cd src-tauri && npx -y @tauri-apps/cli@2 build)
echo "Installer: $PWD/target/release/bundle/nsis/"
