#!/bin/bash
set -euo pipefail
out=$1
mkdir -p "$out"
base=https://huggingface.co/ecogpt/preemptive-prompter
while read -r hash path; do
    file="$out/${path##*/}"
    if ! echo "$hash  $file" | shasum -a 256 -c - >/dev/null 2>&1; then
        curl --retry 3 -fsSL "$base/$path" -o "$file.part"
        echo "$hash  $file.part" | shasum -a 256 -c -
        command mv -f "$file.part" "$file"
    fi
done <<'FILES'
96070b496eef22b4ffaedc3fd7061ee21b1c2754b2e7a259468b0cca5ca62be4 raw/main/source/swift/PreemptivePrompter.swift
cc3e17058d151dacd3b6e8a458cbe1be78ff49ff49a0b5b986d9500b741d6cbc raw/main/source/swift/TypingModel.swift
588f4b2b4006140184d20036ff9af92c4f2ff464cb4b8b129c4390ac1ed60d75 raw/main/source/swift/TypingMoment.swift
ad5a78554ee98dd71531af3a1ac5aca7e0f367c3e9f8aa1fd3de373c7617fddc resolve/main/params.json
6e2c543ad13904bae194c27171baf195bef68de9c0678e32d46a22fa3bca3b39 raw/main/LICENSE
6ef1123d7cfee89f8eede18c5e023278129b7be1cbd9883b926c3293a635670c raw/main/NOTICE
FILES
