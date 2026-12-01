#!/bin/sh
# Hash persistent package data while ignoring database coordination regions.
set -eu
walk() {
    for path in "$1"/* "$1"/.[!.]*; do
        [ -e "$path" ] || continue
        # Berkeley DB regions and SQLite's WAL index can change on reads.
        # Keep rpmdb.sqlite, rpmdb.sqlite-wal, caches and payloads in the check.
        case "$path" in */__db.*|*/rpmdb.sqlite-shm) continue;; esac
        if [ -d "$path" ]; then
            walk "$path" || return
        elif [ -f "$path" ]; then
            sha256sum "$path" || return
        fi
    done
}
for dir in "$@"; do
    if [ -d "$dir" ]; then walk "$dir" || exit; fi
done
