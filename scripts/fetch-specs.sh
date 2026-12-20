#!/bin/sh
# Fetch the upstream EYG spec fixtures into the ignored workspace cache.
set -eu
cd "$(dirname "$0")/.."

revision=70c5ed804fcf36d6bbfd67e9b5a19a40e08573b5
repo=https://github.com/crowdhailer/eyg-lang.git
dest=tmp/eyg-lang

if [ -e "$dest" ]; then
    if [ -d "$dest/.git" ] && [ "$(git -C "$dest" rev-parse HEAD)" = "$revision" ] &&
        [ -f "$dest/spec/ir_suite.json" ] && [ -d "$dest/spec/evaluation" ] &&
        [ -z "$(git -C "$dest" status --porcelain -- spec)" ]; then
        echo "Using $dest/spec at $revision"
        exit 0
    fi
    echo "Existing $dest does not match the pinned specs. Move it aside and retry." >&2
    exit 1
fi

mkdir -p tmp
work=$(mktemp -d tmp/eyg-lang.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
git init -q "$work"
git -C "$work" remote add origin "$repo"
git -C "$work" sparse-checkout set spec
git -C "$work" fetch --depth=1 --filter=blob:none origin "$revision"
git -C "$work" checkout -q --detach "$revision"
mv "$work" "$dest"
echo "Fetched $dest/spec at $revision"
