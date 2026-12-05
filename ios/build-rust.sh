#!/bin/bash
# Builds libzima_link_ios.a (crates/zima-link-ios) for iPhones and for the simulator (Apple silicon and Intel Macs).
set -euo pipefail
cd "$(dirname "$0")"
crate=../crates/zima-link-ios
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
export IPHONEOS_DEPLOYMENT_TARGET=13.0
for t in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios; do
  cargo build --manifest-path "$crate/Cargo.toml" --release --target "$t"
done
out=build/rust
mkdir -p "$out/iphoneos" "$out/iphonesimulator"
cp "$crate/target/aarch64-apple-ios/release/libzima_link_ios.a" "$out/iphoneos/"
lipo -create -output "$out/iphonesimulator/libzima_link_ios.a" \
  "$crate/target/aarch64-apple-ios-sim/release/libzima_link_ios.a" \
  "$crate/target/x86_64-apple-ios/release/libzima_link_ios.a"
echo "Built $out"
