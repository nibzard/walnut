set -eu
rev=${1:?Supply the revision to package}
out=${2:-}
root=$(realpath "$(git rev-parse --show-toplevel)")
test -z "$(git status --porcelain)"
test "$(git rev-parse --short "$rev")" = "$rev"
name="walnut-$rev-x86_64-unknown-linux-gnu"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/src" "$work/stage" "$work/unpack"
git archive "$rev" | tar -x -C "$work/src"
(cd "$work/src" && RUSTFLAGS="--remap-path-prefix=$work/src=/walnut" cargo build --release --locked)
cp "$work/src/target/release/walnut" "$work/src/LICENSE" "$work/src/README.md" "$work/stage/"
chmod 755 "$work/stage/walnut"
chmod 644 "$work/stage/LICENSE" "$work/stage/README.md"
commit=$(git log -1 --format=%cI "$rev")
(cd "$work/stage" && tar --numeric-owner --owner=0 --group=0 --mtime="$commit" --sort=name -cf - walnut LICENSE README.md | gzip -9n) > "$work/$name.tar.gz"
(cd "$work/unpack" && tar -xzf "../$name.tar.gz")
(cd "$work/unpack" && sha256sum walnut LICENSE README.md) > "$work/inside.sha256"
(cd "$work/stage" && sha256sum --quiet -c "$work/inside.sha256")
if test -n "$out"; then
  test ! -e "$out"
  mkdir -p "$out/unpack"
  cp "$work/$name.tar.gz" "$work/inside.sha256" "$out/"
  cp "$work/unpack/walnut" "$work/unpack/LICENSE" "$work/unpack/README.md" "$out/unpack/"
fi
sha256sum "$work/$name.tar.gz" | sed "s|$work/||"
cat "$work/inside.sha256"
