b="$1"
unset WALNUT_DB WALNUT_CPYTHON_WASM WALNUT_CPYTHON_DAEMON
export WALNUT_CPYTHON_SOCK="$PWD/d.sock"
"$b" --db d.db wasm daemon start 2>&1 | sed "s#$PWD#WORK#g"
"$b" --db d.db wasm daemon stop 2>&1
if test -e "$HOME/.walnut.db"; then echo "the daemon opened the home workspace"; else echo "the daemon used the workspace of --db"; fi
