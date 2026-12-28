#!/bin/sh
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
prefix=${1:-"$HOME/.local"}

cargo install --path "$repo" --root "$prefix" --locked --force

if [ -e "$prefix/bin/hsh" ] || [ -L "$prefix/bin/hsh" ]; then
    if [ -L "$prefix/bin/hsh" ] && [ "$(readlink "$prefix/bin/hsh")" = hellosh ]; then
        exit 0
    fi
    echo "hsh already exists at $prefix/bin/hsh" >&2
    exit 1
fi
ln -s hellosh "$prefix/bin/hsh"
echo "Installed hellosh and hsh in $prefix/bin"
