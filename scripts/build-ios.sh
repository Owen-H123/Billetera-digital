#!/bin/sh
# Compila wallet-ffi para iOS y genera ios/Frameworks/WalletFFI.xcframework + bindings Swift.
set -eu
cd "$(dirname "$0")/.."
. "$HOME/.cargo/env" 2>/dev/null || true

OUT=ios/Frameworks
GEN=target/uniffi-gen
rm -rf "$OUT" "$GEN" && mkdir -p "$OUT" "$GEN/headers"

export IPHONEOS_DEPLOYMENT_TARGET=18.0
# Solo staticlib: en iOS no hace falta el cdylib.
cargo rustc -p wallet-ffi --lib --crate-type staticlib --release --target aarch64-apple-ios
cargo rustc -p wallet-ffi --lib --crate-type staticlib --release --target aarch64-apple-ios-sim

# Bindings Swift a partir de la librería compilada.
cargo run -q -p wallet-ffi --bin uniffi-bindgen -- generate \
  --library target/aarch64-apple-ios/release/libwallet_ffi.a \
  --language swift --out-dir "$GEN"

mv "$GEN/wallet_ffiFFI.h" "$GEN/headers/"
mv "$GEN/wallet_ffiFFI.modulemap" "$GEN/headers/module.modulemap"
cp "$GEN/wallet_ffi.swift" ios/Billetera/WalletFFI.swift

xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libwallet_ffi.a -headers "$GEN/headers" \
  -library target/aarch64-apple-ios-sim/release/libwallet_ffi.a -headers "$GEN/headers" \
  -output "$OUT/WalletFFI.xcframework"
echo "Listo: $OUT/WalletFFI.xcframework"
