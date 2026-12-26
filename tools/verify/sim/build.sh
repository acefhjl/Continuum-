#!/usr/bin/env bash
# Builds the real app for the iOS Simulator with this project's own cores, and runs AppChecks.swift
# inside it. macOS with Xcode, XcodeGen and CMake. What differs from the shipped app: the target
# (the simulator, not a phone) and the cores that are not this project's, which are left out.
# Usage: build.sh FIXTURES OUT.json
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
fixtures="$(cd "$1" && pwd)"
out="$2"
ios="$root/native/ios"
lib="$ios/build/lib"
target=aarch64-apple-ios-sim
features=native-core,uniffi-bindings
export IPHONEOS_DEPLOYMENT_TARGET=16.0
mkdir -p "$lib" "$ios/build/Generated" "$ios/build/support"
rustup target add "$target"

echo "==> engine"
(cd "$root" && scripts/fetch-libretro-headers.sh)
(cd "$root" && cargo build --profile ios --target "$target" --features "$features")
cp "$root/target/$target/ios/libemulator_bridge.a" "$lib/"

echo "==> Swift bindings"
(cd "$root" && cargo build --release -p continuum-uniffi-bindgen)
"$root/target/release/uniffi-bindgen" generate --library "$root/target/$target/ios/libemulator_bridge.dylib" \
    --language swift --out-dir "$ios/build/Generated" --no-format
map="$(find "$ios/build/Generated" -name '*.modulemap' | head -1)"
[ "$(basename "$map")" = module.modulemap ] || mv "$map" "$ios/build/Generated/module.modulemap"

echo "==> cores"
for core in gb arcade sms atari mini gc; do
    (cd "$root/cores/continuum-$core" && cargo build --release --target "$target")
    cp "$root/cores/continuum-$core/target/$target/release/libcontinuum_$core.dylib" \
        "$lib/continuum_${core}_libretro_ios.dylib"
done

echo "==> libsmb2"
sed 's/iphoneos/iphonesimulator/g' "$root/scripts/fetch-libsmb2.sh" >"$root/scripts/verify-libsmb2.sh"
bash "$root/scripts/verify-libsmb2.sh"
rm "$root/scripts/verify-libsmb2.sh"

echo "==> project"
ruby "$here/project.rb" "$ios/project.yml" "$ios/verify.yml" "$here/AppChecks.swift"
(cd "$ios" && xcodegen generate --spec verify.yml --project .)

echo "==> tests"
udid="$(xcrun simctl list devices available -j | ruby -rjson -e '
    all = JSON.parse(STDIN.read)["devices"].select { |r, _| r.include? "iOS" }
    phones = all.flat_map { |r, d| d.map { |x| [r, x["name"], x["udid"]] } }.select { |p| p[1].start_with? "iPhone" }
    pick = phones.max_by { |r, n, _| [r[/iOS-(.*)/, 1].split("-").map(&:to_i), n.include?("Pro Max") ? 1 : 0, n] }
    warn "#{pick[1]}, #{pick[0]}"
    puts pick[2]')"
xcrun simctl boot "$udid" || true
xcrun simctl bootstatus "$udid" -b
rm -rf "$ios/build/checks.xcresult"
TEST_RUNNER_FIXTURES="$fixtures" TEST_RUNNER_OUT="$out" xcodebuild test \
    -project "$ios/Continuum.xcodeproj" -scheme Continuum -configuration Release \
    -destination "platform=iOS Simulator,id=$udid" -derivedDataPath "$ios/build/DerivedChecks" \
    -resultBundlePath "$ios/build/checks.xcresult" -parallel-testing-enabled NO \
    -test-timeouts-enabled YES -default-test-execution-time-allowance 240 -maximum-test-execution-time-allowance 240
