#!/usr/bin/env bash
# Native Linux CLI only. The source and user data never enter the staging tree.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Linux ]] || { echo "Packaging requires Linux" >&2; exit 1; }
if [[ -e .git ]]; then
  exec python3 -B scripts/package_source.py --native "$@"
fi
if [[ $# == 1 && $1 == --prepared ]]; then
  [[ -f BUILD.json && ! -L BUILD.json ]] || { echo "Missing build metadata" >&2; exit 1; }
elif [[ $# != 0 ]]; then
  echo "Expected an extracted source tree or Git checkout" >&2
  exit 1
fi
sep=$'\x1f'
if [[ -z ${CARGO_ENCODED_RUSTFLAGS:-} && -n ${RUSTFLAGS:-} ]]; then
  read -ra flags <<< "$RUSTFLAGS"
  CARGO_ENCODED_RUSTFLAGS=$(IFS="$sep"; echo "${flags[*]}")
fi
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$sep}--remap-path-prefix=$HOME=/builder${sep}--remap-path-prefix=$PWD=/turnraft"
target=${CARGO_TARGET_DIR:-"$PWD/target"}
cargo build --locked --release -p turnraft --target-dir "$target"
bin="$target/release/turnraft"
version=$("$bin" --version)
[[ "$version" =~ ^turnraft\ ([0-9]+\.[0-9]+\.[0-9]+)$ ]]
name="Turnraft-${BASH_REMATCH[1]}-linux-$(uname -m)-cli"
output="$target/dist"
mkdir -p "$output"
stage=$(mktemp -d "$output/.build.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/$name" "$stage/check" "$stage/home"
install -m 755 "$bin" "$stage/$name/turnraft"
install -m 644 LICENSE pricing.json "$stage/$name/"
if [[ ${1:-} == --prepared ]]; then
  install -m 644 BUILD.json "$stage/$name/"
  stamp="$PWD/BUILD.json"
fi
install -m 644 docs/linux.md "$stage/$name/README.md"
(
  cd "$stage"
  tar -czf "$name.tar.gz" "$name"
  tar -xzf "$name.tar.gz" -C check
  cli="check/$name/turnraft"
  if [[ ${1:-} == --prepared ]]; then
    cmp "$stamp" "check/$name/BUILD.json"
  fi
  if LC_ALL=C grep -aFq -- "$HOME/" "$cli"; then
    echo "Builder home directory in binary" >&2
    exit 1
  fi
  [[ $("$cli" --version) == "$version" ]]
  env -i HOME="$PWD/home" PATH=/usr/bin:/bin "$cli" doctor --json >/dev/null
  [[ -z $(ls -A home) ]]
  sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
  sha256sum -c "$name.tar.gz.sha256"
)
bash scripts/check_copy.sh "$stage/check/$name/turnraft"
mv "$stage/$name.tar.gz" "$stage/$name.tar.gz.sha256" "$output/"
printf '%s\n' "$output/$name.tar.gz"
