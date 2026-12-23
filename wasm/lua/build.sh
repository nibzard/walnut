#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
LUA_VER="5.4.7"
LUA_SHA256="9fbf5e28ef86c69858f6d3d34eccc32e911c1a28b4120ff3e84aaa70cfbf1e30"
BUILD_DIR="${TMPDIR:-/tmp}/walnut-lua-build"
TARBALL="$BUILD_DIR/lua-$LUA_VER.tar.gz"
SRC="$BUILD_DIR/lua-$LUA_VER/src"

mkdir -p "$BUILD_DIR"
if [ ! -f "$TARBALL" ]; then
    curl -sSL "https://www.lua.org/ftp/lua-$LUA_VER.tar.gz" -o "$TARBALL"
fi
echo "$LUA_SHA256  $TARBALL" | sha256sum -c - >/dev/null
rm -rf "$BUILD_DIR/lua-$LUA_VER"
tar xzf "$TARBALL" -C "$BUILD_DIR"

LUA_CORE_SRCS=(
    lapi.c lcode.c lctype.c ldebug.c ldo.c ldump.c lfunc.c lgc.c llex.c
    lmem.c lobject.c lopcodes.c lparser.c lstate.c lstring.c ltable.c ltm.c
    lundump.c lvm.c lzio.c
    lauxlib.c lbaselib.c lmathlib.c lstrlib.c ltablib.c lutf8lib.c
)

SRCS=("$DIR/guest.c")
for f in "${LUA_CORE_SRCS[@]}"; do
    SRCS+=("$SRC/$f")
done

zig cc \
    --target=wasm32-wasi \
    -mexec-model=reactor \
    -Oz \
    -flto \
    -I"$DIR/compat" \
    -I"$SRC" \
    -D_WASI_EMULATED_SIGNAL \
    -DLUAI_THROW'(L,c)'='walnut_lua_throw_exn((int32_t)(uintptr_t)(c))' \
    -DLUAI_TRY'(L,c,a)'='walnut_lua_try((int32_t)(uintptr_t)(L),(int32_t)(uintptr_t)(c),(int32_t)(uintptr_t)(f),(int32_t)(uintptr_t)(ud))' \
    -Dluai_jmpbuf=int \
    -D'luai_makeseed(L)'=0x57414c4eu \
    -Wl,--strip-all \
    -Wl,-z,stack-size=65536 \
    -o "$DIR/lua.wasm" \
    "${SRCS[@]}"

ls -lh "$DIR/lua.wasm"
