b="$1"
mkdir empty
cd empty || exit 1
while read -r args; do
    out=$("$b" --db new.db $args 2>&1 < /dev/null)
    echo "$args: exit $? $(echo "$out" | grep -m1 . | sed 's/^[[:space:]]*//')"
done << END
--help
-h
wasm --help
wasm help
wasm exec --help
wasm branch --help
wasm install-cpython --help
wasm install-pkg --help
fs --help
fs ls --help
mcp --help
mcp help
mcp add --help
mcp add files --policy ask --help
mcp call --help
provider --help
provider add --help
team --help
team help
team send --help
run --help
schedule --help
schedule list --help
worker --help
config --help
config model --help
sql --help
sessions --help
show --help
log --help
usage --help
undo --help
secret --help
resume --help
deliver --help
info --help
backup --help
backups --help
restore --help
--fresh --help
import --help
artifacts --help
hatch --help
inspect --help
export --help
skill --help
chat --help
--new --help
-c --help
END
echo "files: $(ls -A)"
"$b" --db new.db mcp call server -- --help 2>&1
exit 0
