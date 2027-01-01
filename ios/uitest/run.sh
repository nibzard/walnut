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
trap 'kill "$stub"; xcrun simctl shutdown "$udid"; xcrun simctl delete "$udid"' EXIT
xcrun simctl bootstatus "$udid" -b >> "$log" 2>&1
xcrun simctl install "$udid" "$app"

failed=0
check() {
    if xcodebuild test-without-building -xctestrun "$plan" -destination "id=$udid" \
        -derivedDataPath "$out/dd" -resultBundlePath "$out/$1.xcresult" \
        -only-testing:"WalnutUX/Trust/$1" > "$out/$1.log" 2>&1; then
        echo "ok   $1"
    else
        echo "FAIL $1"
        grep -E "error:" "$out/$1.log" | head -3 || true
        failed=1
    fi
}

rm -rf "$out"/*.xcresult
check testRejectedKeyIsNotSaved
check testHatchButtonStaysAboveKeyboard

data=$(xcrun simctl get_app_container "$udid" "$bundle" data)
home="$data/Library/Application Support/Walnut"
xcrun simctl terminate "$udid" "$bundle" >> "$log" 2>&1 || true
rm -f "$home/Nuts/Hazel.nut"
printf 'sk-test-not-a-real-key-0000' > "$home/.host-openai-key"
check testRejectedKeyOffersFix

xcrun simctl uninstall "$udid" "$bundle"
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" "$bundle" >> "$log"
data=$(xcrun simctl get_app_container "$udid" "$bundle" data)
home="$data/Library/Application Support/Walnut"
for _ in $(seq 40); do
    [ -f "$home/Nuts/Gizmo.nut" ] && break
    sleep 0.5
done
sleep 2
xcrun simctl terminate "$udid" "$bundle"
printf 'sk-test-not-a-real-key-0000' > "$home/.host-openai-key"
sqlite3 "$home/Nuts/Gizmo.nut" "INSERT INTO _providers(name,url) VALUES('','http://127.0.0.1:38720'); INSERT OR REPLACE INTO _config(k,v) VALUES('model','/gpt-6.2-sol'),('route','0'),('luna_review','0');"
check testExportResultIsVisible
exit "$failed"
