#!/usr/bin/env bash
# Cross-compile the Windows binaries from Linux (x86_64-pc-windows-gnu, MinGW-w64) and
# package a portable zip. The installer itself is built on Windows with Inno Setup:
#   iscc installer\cosmos.iss
set -euo pipefail
cd "$(dirname "$0")/.."
TARGET=x86_64-pc-windows-gnu
rustup target add "$TARGET" >/dev/null
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo build --release --target "$TARGET" -p cosmos-app -p cosmos-cli
BIN="target/$TARGET/release"
OUT=out/Cosmos-7.1-portable
rm -rf "$OUT" && mkdir -p "$OUT/docs/results" "$OUT/licenses"
cp "$BIN/cosmos.exe" "$BIN/cosmos-cli.exe" README.md LICENSE-MIT LICENSE-APACHE "$OUT/"
cp docs/*.md "$OUT/docs/"
mkdir -p "$OUT/scripts/kit"
cp scripts/make-kit.ps1 "$OUT/scripts/"
cp scripts/kit/* "$OUT/scripts/kit/"
cp docs/results/*.md "$OUT/docs/results/" 2>/dev/null || true
cp third_party/libmysofa/LICENSE "$OUT/licenses/libmysofa-LICENSE.txt"
cp assets/hrtf/README.md "$OUT/licenses/MIT-KEMAR-HRTF.md"
(cd out && rm -f Cosmos-7.1-portable.zip && zip -qr Cosmos-7.1-portable.zip Cosmos-7.1-portable)
ls -l "$BIN"/cosmos*.exe out/Cosmos-7.1-portable.zip
