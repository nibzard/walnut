set -eu
root=$(pwd)
base=$(realpath "${1:?Supply the baseline directory containing walnut}")
focus=$(realpath "${2:?Supply the candidate directory containing walnut}")
tools=""
if [ -n "${3:-}" ]; then tools=$(realpath "$3"); fi
runtime=$(uv run python3 -c 'import sys; print(sys.executable)')
mkdir -p benchmark/.runs
out=$(mktemp -d "$root/benchmark/.runs/everyday.XXXXXXXX")
echo "$out"
mkdir -p "$out/source/walnut"
cp "$base"/walnut/{local,db,workspace,team,outbox,cli,agent}.py "$out/source/walnut"
cp examples/expenses.csv "$out/expenses.csv"
cd "$out"
sha256sum source/walnut/* expenses.csv "$base"/walnut/{*.py,PROMPT.md} "$focus"/walnut/{*.py,PROMPT.md} > hashes
if [ -n "$tools" ]; then sha256sum "$tools"/walnut/{*.py,PROMPT.md} >> hashes; fi
cd source
export PYTHONSAFEPATH=1
walnut_trial() {
    "$runtime" -m walnut.cli "$@"
}
for round in 1 2 3; do
    for task in research expenses review files recall; do
        case "$task" in
            research) prompt='In this Walnut source snapshot, which helper opens local paths for reading? Give its file and symbol, the path names it rejects and how it treats symlinks in intermediate and final components.' ;;
            expenses) prompt='Use the imported expenses table. Give the row count, total cents, and the highest spending project with its total cents. Include every row.' ;;
            review) prompt='Review walnut/outbox.py. Can overlapping deliver calls send a webhook twice? Cite the order of selection, sending and status update, the fallback key format and one limitation of that mitigation.' ;;
            files) prompt='Check the Walnut source files. Give the default team agent cap, default SQL output character limit, spreadsheet row and column limits, and default webhook attempt limit. Cite file paths and symbols.' ;;
            recall) prompt='Continue our report. Apply the adjustment from my previous message to the approved amount. Give the report code and new amount in the agreed units.' ;;
        esac
        arms='base focus'
        if [ "$round" = 2 ]; then arms='focus base'; fi
        if [ "$task" = files ]; then arms="$arms team"; fi
        if [ -n "$tools" ]; then
            case "$round" in
                1) arms='base focus tools' ;;
                2) arms='focus tools base' ;;
                3) arms='tools base focus' ;;
            esac
        fi
        for arm in $arms; do
            export PYTHONPATH="$focus"
            if [ "$arm" = base ]; then export PYTHONPATH="$base"; fi
            if [ "$arm" = tools ]; then export PYTHONPATH="$tools"; fi
            id="$round-$task-$arm"
            export WALNUT_DB="$out/$id.db"
            session=$(cat /proc/sys/kernel/random/uuid)
            prefix=''
            if [ "$arm" = team ]; then prefix='Use exactly two delegated agents to split the work. '; fi
            if [ "$task" = expenses ]; then walnut_trial import "$out/expenses.csv" > "$out/$id.import"; fi
            if [ "$task" = recall ]; then
                walnut_trial run --allow-local --session "$session" 'Report KESTREL-42 has 16400 approved cents. Deduct 725 cents in the next message. Use cents only. Just acknowledge.' > "$out/$id.setup"
            fi
            walnut_trial run --allow-local --session "$session" "$prefix$prompt" > "$out/$id.json"
            echo "$id"
        done
    done
done
printf 'trial,seconds,calls,uncached,tokens,errors,characters,advice,delegates\n' > "$out/metrics.csv"
for db in "$out"/*.db; do
    trial=${db##*/}
    metrics=$(sqlite3 -readonly -csv "$db" < "$root/benchmark/everyday.sql")
    [ -n "$metrics" ]
    printf '%s,%s\n' "${trial%.db}" "$metrics" >> "$out/metrics.csv"
done
(cd "$out" && sha256sum --quiet -c hashes)
