#!/bin/bash
set -euo pipefail

udid=${1:?usage: ios/pocket.sh <booted simulator UDID> [--verify]}
mode=${2:-}
if [ -n "$mode" ] && [ "$mode" != "--verify" ]; then
    echo "usage: ios/pocket.sh <booted simulator UDID> [--verify]" >&2
    exit 2
fi

simctl=(xcrun simctl)
if [ -n "${SIMCTL:-}" ]; then
    read -ra simctl <<< "$SIMCTL"
fi

ios=$(cd "$(dirname "$0")" && pwd)
bundle=fyi.aor.walnut
target=aarch64-apple-ios-sim
app=$ios/app/.out/Walnut.app
library=${CARGO_TARGET_DIR:-$ios/../target}/$target/release/libwalnut_probe.a

if ! rustup target list --installed | grep -qx "$target"; then
    echo "pocket: run 'rustup target add $target' first" >&2
    exit 1
fi

cargo build --manifest-path "$ios/probe/Cargo.toml" --release --locked --target "$target"
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
mkdir -p "$app"
predictor=(-swift-version 5 -O -whole-module-optimization)
resources="$app/PreemptivePrompter"
if [ "${WALNUT_ECOGPT:-0}" = 1 ]; then
    model="$ios/app/.out/prompter"
    bash "$ios/prompter.sh" "$model"
    mkdir -p "$resources"
    command cp -f "$model"/{params.json,LICENSE,NOTICE} "$resources/"
    predictor+=(-D ECOGPT "$model"/{PreemptivePrompter,TypingModel,TypingMoment}.swift -framework Accelerate)
else
    rm -f "$resources"/{params.json,LICENSE,NOTICE}
fi
xcrun --sdk iphonesimulator swiftc \
    -sdk "$sdk" \
    -target arm64-apple-ios26.0-simulator \
    "${predictor[@]}" \
    -parse-as-library \
    -import-objc-header "$ios/app/WalnutBridge.h" \
    "$ios/app/"*.swift \
    "$library" \
    -Xlinker -dead_strip \
    -framework SwiftUI \
    -framework AVFoundation \
    -framework UIKit \
    -framework PhotosUI \
    -framework Foundation \
    -framework UniformTypeIdentifiers \
    -framework CoreGraphics \
    -framework Security \
    -framework CoreFoundation \
    -framework SystemConfiguration \
    -o "$app/Walnut"
command cp -f "$ios/app/Info.plist" "$app/Info.plist"
command cp -f "$ios/app/Nuts/"*.nut "$app/"
if [ -d "$ios/app/Assets.xcassets" ]; then
    partial=$ios/app/.out/assetcatalog_info.plist
    xcrun actool "$ios/app/Assets.xcassets" \
        --compile "$app" \
        --platform iphonesimulator \
        --minimum-deployment-target 26.0 \
        --app-icon AppIcon \
        --output-partial-info-plist "$partial" >/dev/null
    /usr/libexec/PlistBuddy -c "Merge $partial" "$app/Info.plist" >/dev/null 2>&1 || true
fi
codesign --force --sign - "$app"

if [ "$mode" = "--verify" ]; then
    marker_name=Documents/verify.result
    if container=$("${simctl[@]}" get_app_container "$udid" "$bundle" data 2>/dev/null); then
        rm -f "$container/$marker_name" "$container/Documents/verify-export-Gizmo.nut"
    fi
    "${simctl[@]}" install "$udid" "$app"
    SIMCTL_CHILD_WALNUT_VERIFY=1 "${simctl[@]}" launch --terminate-running-process "$udid" "$bundle" verify >&2
    container=$("${simctl[@]}" get_app_container "$udid" "$bundle" data)
    marker=$container/$marker_name
    for _ in $(seq 60); do
        [ -f "$marker" ] && break
        sleep 1
    done
    if [ ! -f "$marker" ]; then
        echo "pocket: no verification marker after 60 seconds" >&2
        exit 1
    fi
    command cat "$marker"
    grep -qx 'ok' "$marker"
    test -f "$container/Library/Application Support/Walnut/Nuts/Gizmo.nut"
    test -f "$container/Documents/verify-export-Gizmo.nut"
else
    "${simctl[@]}" install "$udid" "$app"
    "${simctl[@]}" launch --terminate-running-process "$udid" "$bundle" >&2
    container=$("${simctl[@]}" get_app_container "$udid" "$bundle" data)
    echo "container $container"
fi
