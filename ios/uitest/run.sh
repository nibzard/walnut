#!/bin/bash
set -euo pipefail

app=${1:?usage: ios/uitest/run.sh <Walnut.app> [runtime]}
runtime=${2:-com.apple.CoreSimulator.SimRuntime.iOS-27-0}
bundle=fyi.aor.walnut
here=$(cd "$(dirname "$0")" && pwd)
out=$here/.out
log=$out/run.log
mkdir -p "$out"
: > "$log"

command cp -f "$here/project.yml" "$out/project.yml"
ln -sfn "$here/Tests" "$out/Tests"
(cd "$out" && xcodegen generate --quiet)
xcodebuild build-for-testing -project "$out/WalnutUX.xcodeproj" -scheme WalnutUX \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath "$out/dd" >> "$log" 2>&1
plan=$(ls "$out"/dd/Build/Products/*.xctestrun | head -1)

udid=$(xcrun simctl create Walnut-UITest com.apple.CoreSimulator.SimDeviceType.iPhone-17 "$runtime")
python3 "$here/stub.py" &
stub=$!
trap 'kill "$stub" || true; xcrun simctl shutdown "$udid"; xcrun simctl delete "$udid"' EXIT
xcrun simctl bootstatus "$udid" -b >> "$log" 2>&1
xcrun simctl install "$udid" "$app"

failed=0
check() {
    local name=$1 args=() test
    shift
    for test in "$@"; do args+=(-only-testing:"WalnutUX/$test"); done
    xcodebuild test-without-building -xctestrun "$plan" -destination "id=$udid" \
        -derivedDataPath "$out/dd" -resultBundlePath "$out/$name.xcresult" \
        "${args[@]}" > "$out/$name.log" 2>&1 || failed=1
    grep -E "error:|Test Case .*(passed|failed)" "$out/$name.log" | sed 's/.*Tests\///' | cut -c1-240
}

support() {
    echo "$(xcrun simctl get_app_container "$udid" "$bundle" data)/Library/Application Support/Walnut"
}

key() {
    printf 'sk-test-not-a-real-key-0000' > "$(support)/.host-openai-key"
}

reset() {
    xcrun simctl uninstall "$udid" "$bundle"
    xcrun simctl install "$udid" "$app"
    for _ in 1 2 3 4; do
        xcrun simctl launch "$udid" "$bundle" >> "$log" 2>&1 && break
        sleep 3
    done
    for _ in $(seq 40); do
        [ -f "$(support)/Nuts/Gizmo.nut" ] && break
        sleep 0.5
    done
    sleep 2
    xcrun simctl terminate "$udid" "$bundle"
}

fresh() {
    reset
    key
}

rm -rf "$out"/*.xcresult
check demos Demos
reset
check no-key Trust/testRejectedKeyIsNotSaved Trust/testHatchKeepsTheKind Trust/testHatchButtonStaysAboveKeyboard
fresh
check bad-key Trust/testRejectedKeyOffersFix
fresh
connect() {
    sqlite3 "$(support)/Nuts/Gizmo.nut" "INSERT INTO _providers(name,url) VALUES('','http://127.0.0.1:38720'); INSERT OR REPLACE INTO _config(k,v) VALUES('model','/gpt-6.2-sol'),('luna','/gpt-6-luna'),('route','0'),('luna_review','0');"
}

connect
check chat Chat Swipe Trust/testExportResultIsVisible
xcrun simctl privacy "$udid" grant microphone "$bundle"
xcrun --sdk iphonesimulator clang -dynamiclib -fobjc-arc -target arm64-apple-ios26.0-simulator \
    -framework Foundation -framework AVFAudio "$here/speech.m" -o "$out/speech.dylib"
say -o "$out/speech.wav" --data-format=LEF32@48000 "Remember that I sort bakery receipts under groceries."
export TEST_RUNNER_WALNUT_SPEECH=$out/speech.wav TEST_RUNNER_WALNUT_SPEECH_LIBRARY=$out/speech.dylib
check voice Voice VoiceDrop
for group in Scroll Manage RetryHistory OpenFile; do
    fresh
    connect
    sqlite3 "$(support)/Nuts/Gizmo.nut" < "$here/seed.sql"
    check "$group" "$group"
done
fresh
connect
sqlite3 "$(support)/Nuts/Gizmo.nut" < "$here/recipes.sql"
check reply Reply Views
exit "$failed"
