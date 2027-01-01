#!/bin/bash
set -euo pipefail

udid=${1:?usage: ios/probe.sh <booted simulator UDID>}
simctl=(xcrun simctl)
if [ -n "${SIMCTL:-}" ]; then
    read -ra simctl <<< "$SIMCTL"
fi
ios=$(cd "$(dirname "$0")" && pwd)
bundle=fyi.aor.walnut.probe
target=aarch64-apple-ios-sim
app=$ios/probe/.out/Probe.app
library=${CARGO_TARGET_DIR:-$ios/../target}/$target/release/libwalnut_probe.a
marker_name=Documents/probe.result

if ! rustup target list --installed | grep -qx "$target"; then
    echo "probe: run 'rustup target add $target' first" >&2
    exit 1
fi
cargo build --manifest-path "$ios/probe/Cargo.toml" --release --locked --target "$target"
mkdir -p "$app"
xcrun --sdk iphonesimulator clang -target arm64-apple-ios17.0-simulator -fobjc-arc -dead_strip \
    -framework CoreGraphics -framework Security -framework CoreFoundation -framework SystemConfiguration -framework Foundation -framework UIKit "$ios/probe/app/main.m" "$library" -o "$app/Probe"
command cp -f "$ios/probe/app/Info.plist" "$app/Info.plist"
codesign --force --sign - "$app"

stamp=$(mktemp)
trap 'rm -f "$stamp"' EXIT
if container=$("${simctl[@]}" get_app_container "$udid" "$bundle" data 2>/dev/null); then
    rm -f "$container/$marker_name"
fi
"${simctl[@]}" install "$udid" "$app"
touch "$stamp"
"${simctl[@]}" launch --terminate-running-process "$udid" "$bundle" >&2
container=$("${simctl[@]}" get_app_container "$udid" "$bundle" data)
marker=$container/$marker_name
for _ in $(seq 60); do
    [ -f "$marker" ] && break
    sleep 1
done
if [ ! -f "$marker" ]; then
    echo "probe: no marker after 60 seconds" >&2
    exit 1
fi
find "$container/Documents" -name diagnostic.txt -newer "$stamp" -exec cat {} +
command cat "$marker"
grep -qx 'code 42' "$marker"
