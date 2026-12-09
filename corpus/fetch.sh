#!/usr/bin/env bash
# Fetches the third-party corpus files listed in manifest.tsv and checks every corpus file against its
# SHA-256 checksum. Third-party files are never committed; they land in ignored paths (see .gitignore).
#
# Usage: corpus/fetch.sh [--all] [--verify]
#   (no option)  fetch group `small` and check all files of that group
#   --all        include group `large` (GO, about 400 MB)
#   --verify     only check, never download or copy
#
# Manifest columns (tab-separated): path, format, expect, source, sha256, license, group.
# `source` is a URL, `local` (committed file) or `copy:<path>` (copy of another corpus file).
# Idempotent: files with a matching checksum are left alone. A download with a wrong checksum is discarded
# and the run aborts; a modified committed file aborts the run as well.

set -euo pipefail

corpus_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$corpus_dir"

groups=" small "
verify_only=false
for arg in "$@"; do
    case "$arg" in
        --all) groups=" small large " ;;
        --verify) verify_only=true ;;
        -h | --help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "fetch.sh: unknown option '$arg' (try --help)" >&2
            exit 2
            ;;
    esac
done

if command -v sha256sum > /dev/null 2>&1; then
    sha256() { sha256sum -b "$1" | cut -d ' ' -f 1; }
elif command -v shasum > /dev/null 2>&1; then
    sha256() { shasum -a 256 -b "$1" | cut -d ' ' -f 1; }
else
    echo "fetch.sh: neither sha256sum nor shasum found" >&2
    exit 1
fi

fail() {
    echo "fetch.sh: $*" >&2
    exit 1
}

# Checks `file` (reported as `name`) against `want`; on mismatch the file is deleted when `discard` is true.
check() {
    local file="$1" name="$2" want="$3" discard="$4" got
    got="$(sha256 "$file")"
    if [[ "$got" != "$want" ]]; then
        if [[ "$discard" == true ]]; then
            rm -f "$file"
            fail "$name: checksum mismatch (expected $want, got $got); download discarded"
        fi
        fail "$name: checksum mismatch (expected $want, got $got)"
    fi
}

fetched=0
copied=0
checked=0

# `|| [[ -n … ]]`: a last row without a line break is read too.
while IFS=$'\t' read -r path format expect source sum license group rest || [[ -n "${path:-}" ]]; do
    [[ -z "$path" || "$path" == \#* || "$path" == "path" ]] && continue
    [[ -n "${rest:-}" || -z "${group:-}" ]] && fail "manifest.tsv: malformed row for '$path' (expected 7 columns)"
    case "$format" in rdfxml | turtle | manchester | functional | owlxml | catalog | text) ;;
        *) fail "manifest.tsv: unknown format '$format' for '$path'" ;; esac
    case "$expect" in ok | parse-error) ;;
        *) fail "manifest.tsv: unknown expectation '$expect' for '$path'" ;; esac
    case "$group" in small | large) ;;
        *) fail "manifest.tsv: unknown group '$group' for '$path'" ;; esac
    [[ "$sum" =~ ^[0-9a-f]{64}$ ]] || fail "manifest.tsv: invalid SHA-256 for '$path'"
    [[ -n "$license" ]] || fail "manifest.tsv: missing license for '$path'"
    [[ "$groups" == *" $group "* ]] || continue

    if [[ -f "$path" && "$(sha256 "$path")" == "$sum" ]]; then
        checked=$((checked + 1))
        continue
    fi

    case "$source" in
        local)
            [[ -f "$path" ]] || fail "$path: committed file is missing"
            check "$path" "$path" "$sum" false
            ;;
        copy:*)
            origin="${source#copy:}"
            [[ "$verify_only" == true ]] && fail "$path: missing or modified (copy of $origin; run corpus/fetch.sh)"
            [[ -f "$origin" ]] || fail "$path: origin $origin is missing (list it before its copies)"
            mkdir -p "$(dirname "$path")"
            cp "$origin" "$path.part"
            check "$path.part" "$path" "$sum" true
            mv "$path.part" "$path"
            copied=$((copied + 1))
            ;;
        http://* | https://*)
            [[ "$verify_only" == true ]] && fail "$path: missing or modified (run corpus/fetch.sh)"
            echo "fetching $path"
            mkdir -p "$(dirname "$path")"
            if ! curl -fL --retry 3 --retry-delay 2 --silent --show-error -o "$path.part" "$source"; then
                rm -f "$path.part"
                fail "$path: download failed from $source"
            fi
            check "$path.part" "$path" "$sum" true
            mv "$path.part" "$path"
            fetched=$((fetched + 1))
            ;;
        *)
            fail "manifest.tsv: unknown source '$source' for '$path'"
            ;;
    esac
done < manifest.tsv

groups="${groups# }"
echo "corpus ok (${groups% }): $checked unchanged, $fetched fetched, $copied copied"
