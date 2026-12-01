#!/usr/bin/env bash
# The check-mode comparison must ignore volatile indexes, but detect data changes.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
fixture=$(mktemp -d)
trap 'rm -r -- "$fixture"' EXIT
mkdir "$fixture/database"
printf 'database' > "$fixture/database/rpmdb.sqlite"
printf 'wal' > "$fixture/database/rpmdb.sqlite-wal"
printf 'shared index' > "$fixture/database/rpmdb.sqlite-shm"
printf 'berkeley region' > "$fixture/database/__db.001"
printf 'cache' > "$fixture/database/cache"
sh "$script_dir/snapshot.sh" "$fixture/database" > "$fixture/before"
printf 'changed index' > "$fixture/database/rpmdb.sqlite-shm"
printf 'changed region' > "$fixture/database/__db.001"
sh "$script_dir/snapshot.sh" "$fixture/database" > "$fixture/volatile"
cmp "$fixture/before" "$fixture/volatile"
for path in rpmdb.sqlite rpmdb.sqlite-wal cache; do
    cp "$fixture/database/$path" "$fixture/original"
    printf 'changed' > "$fixture/database/$path"
    sh "$script_dir/snapshot.sh" "$fixture/database" > "$fixture/changed"
    if cmp -s "$fixture/before" "$fixture/changed"; then
        printf 'Snapshot failed to detect a change to %s\n' "$path" >&2
        exit 1
    fi
    cp "$fixture/original" "$fixture/database/$path"
done
mkdir "$fixture/bin"
printf '#!/bin/sh\nexit 7\n' > "$fixture/bin/sha256sum"
chmod +x "$fixture/bin/sha256sum"
if PATH="$fixture/bin:$PATH" sh "$script_dir/snapshot.sh" "$fixture/database" >/dev/null; then
    echo 'Snapshot hid a checksum failure' >&2
    exit 1
fi
printf 'Package snapshot regression passed\n'
