b="$1"
show() {
    name="$1"
    shift
    "$b" --db new.db "$@" > out 2>&1
    echo "$name: exit $? $(grep -m1 . out | sed 's/^[[:space:]]*//')"
}
show top --help
show wasm wasm --help
show branch wasm branch --help
show daemon wasm daemon --help
show install-cpython wasm install-cpython --help
show install-pkg wasm install-pkg --help
show fs fs --help
show mcp mcp --help
show team team --help
ls new.db 2>&1
exit 0
