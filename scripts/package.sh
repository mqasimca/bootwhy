#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == 'Linux x86_64' ]]
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
cargo build --locked --release
binary=target/release/bootwhy
if grep -aFq -e "$HOME/" -e "$PWD/" -e '/home/' "$binary"; then
    echo 'Local paths found in release binary' >&2
    exit 1
fi
dest=target/dist
mkdir -p "$dest"
stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
mkdir "$stage/man" "$stage/completions" "$stage/docs"
python3 scripts/notices.py > "$stage/THIRD-PARTY-NOTICES.txt"
install -m644 docs/*.png "$stage/docs/"
install -m755 "$binary" "$stage/bootwhy"
install -m644 README.md "$stage/"
"$binary" --man > "$stage/man/bootwhy.1"
for shell in bash zsh fish elvish powershell; do
    case "$shell" in
        zsh) file=_bootwhy ;;
        powershell) file=_bootwhy.ps1 ;;
        *) file=bootwhy.$shell ;;
    esac
    "$binary" --completions "$shell" > "$stage/completions/$file"
    test -s "$stage/completions/$file"
done
bash -n "$stage/completions/bootwhy.bash"
test -s "$stage/man/bootwhy.1"
"$stage/bootwhy" --version
tar --sort=name --numeric-owner --owner=0 --group=0 --mtime=@0 -czf "$dest/bootwhy-linux-x86_64.tar.gz" -C "$stage" bootwhy README.md man completions docs THIRD-PARTY-NOTICES.txt
cd "$dest"
sha256sum bootwhy-linux-x86_64.tar.gz > checksums.txt
sha256sum -c checksums.txt
