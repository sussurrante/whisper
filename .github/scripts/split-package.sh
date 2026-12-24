#!/usr/bin/env bash
# Computes the commit that a read-only split repo gets for a directory of the monorepo (#69). It never pushes.
#
#   split-package.sh <prefix> [rev]                 prints the split commit of <prefix> at <rev> (default HEAD)
#   split-package.sh --release-check <prefix> [rev] exit 0 if that tree can be tagged, 3 (with the reason on
#                                                   stderr) if not
#
# `git subtree split` gives one commit per monorepo commit, the same every time, so a push without --force is
# a fast-forward. The packages below need their tree changed too. The change is made commit by commit on
# the split history, from that commit's own tree and with its original author and committer (names, e-mails,
# dates) and message, so the result is still a pure function of history: a commit that needs no change keeps
# its subtree-split id, and a later monorepo commit only adds to the history. Never read a setting (a variable,
# the date, a version of a tool) into the change: it would rewrite old commits and the next push would be
# refused.
#
#   go            drop conformance-driver/ (the unpublished driver module; it has its own go.mod with a
#                 replace to the parent). resources/ stays: the pin file the maintainer commits there
#                 (docs/releasing.md, "Committing the pin file") is part of the module.
#   laravel-go    drop the `replace github.com/sussurrante/whisper-go => ../go` line and the comment above it.
#   laravel-rust  drop `path = "../rust"` from the language package dependency, which must name a version
#                 as well (cargo publish refuses a path-only dependency).
#   others        no change (php, laravel).
set -euo pipefail

mode=split
if [ "${1:-}" = "--release-check" ]; then mode=check; shift; fi
prefix=${1:?usage: split-package.sh [--release-check] <prefix> [rev]}
rev=${2:-HEAD}

case "$prefix" in
  go | laravel-go | laravel-rust | php | laravel) ;;
  *) echo "split-package.sh: unknown prefix '$prefix'" >&2; exit 2 ;;
esac

# --- the tree changes ---------------------------------------------------------------------------------------
# Each works on the index named by GIT_INDEX_FILE.

replace_blob() { # path, new content on stdin
  local mode_old sha
  mode_old=$(git ls-files -s -- "$1" | cut -d' ' -f1)
  [ -n "$mode_old" ] || return 0
  sha=$(git hash-object -w --stdin)
  git update-index --cacheinfo "$mode_old,$sha,$1"
}

drop_replace() {
  git ls-files --error-unmatch go.mod >/dev/null 2>&1 || return 0
  git cat-file blob :go.mod | awk '
    /^\/\// { buf = buf $0 "\n"; next }
    /^replace github\.com\/sussurrante\/whisper-go[ \t]*=>[ \t]*\.\.\/go[ \t]*$/ { buf = ""; next }
    { printf "%s", buf; buf = ""; print }
    END { printf "%s", buf }' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}' | replace_blob go.mod
}

drop_rust_path() {
  git ls-files --error-unmatch Cargo.toml >/dev/null 2>&1 || return 0
  git cat-file blob :Cargo.toml |
    sed -E '/^sussurrante-whisper[[:space:]]*=.*version[[:space:]]*=/{s/path[[:space:]]*=[[:space:]]*"\.\.\/rust",[[:space:]]*//;s/,[[:space:]]*path[[:space:]]*=[[:space:]]*"\.\.\/rust"//}' |
    replace_blob Cargo.toml
}

transform_index() {
  case "$prefix" in
    go) git rm -r -q --cached --ignore-unmatch -- conformance-driver ;;
    laravel-go) drop_replace ;;
    laravel-rust) drop_rust_path ;;
  esac
}

# --- the release check ----------------------------------------------------------------------------------------

release_check() {
  local why=""
  case "$prefix" in
    go)
      git cat-file -e "$rev:$prefix/resources/core-pin.json" 2>/dev/null ||
        why="$prefix/resources/core-pin.json is not committed at $rev: the module would report the core as unpinned (docs/releasing.md, 'Committing the pin file')"
      if [ -z "$why" ] && ! git show "$rev:$prefix/resources/core-pin.json" | python3 -I -c '
import json, sys
p = json.load(sys.stdin)
sys.exit(0 if str(p.get("tag", "")).startswith("core-v") and "dryrun" not in p.get("tag", "") else 1)'; then
        why="$prefix/resources/core-pin.json does not name a core-v* release tag (a dry-run pin is refused by the module)"
      fi ;;
    laravel-go)
      if git show "$rev:$prefix/go.mod" 2>/dev/null | grep -Eq '^[[:space:]]*(require[[:space:]]+)?github\.com/sussurrante/whisper-go[[:space:]]+v0\.0\.0([[:space:]]|$)'; then
        why="$prefix/go.mod requires whisper-go v0.0.0: tag whisper-go first, then change the requirement to that version"
      fi ;;
    laravel-rust)
      if ! git show "$rev:$prefix/Cargo.toml" 2>/dev/null | grep -Eq '^sussurrante-whisper[[:space:]]*=.*version[[:space:]]*='; then
        why="$prefix/Cargo.toml: the dependency on sussurrante-whisper has a path and no version (cargo publish refuses it)"
      fi ;;
  esac
  if [ -n "$why" ]; then echo "split-package.sh: not ready to tag: $why" >&2; exit 3; fi
}

if [ "$mode" = check ]; then release_check; exit 0; fi

# --- the split ----------------------------------------------------------------------------------------------

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# git subtree prints its progress on stderr: keep it only when it fails.
tip=$(git subtree split --prefix="$prefix" "$rev" 2>"$work/subtree.log") || { cat "$work/subtree.log" >&2; exit 1; }
case "$prefix" in php | laravel) echo "$tip"; exit 0 ;; esac
export GIT_INDEX_FILE="$work/index"
declare -A map

while read -r c; do
  rm -f "$GIT_INDEX_FILE"
  git read-tree "$c"
  transform_index
  tree=$(git write-tree)
  parents=()
  for p in $(git rev-list --parents -n1 "$c" | cut -s -d' ' -f2-); do parents+=(-p "${map[$p]}"); done
  raw=$(git cat-file commit "$c" | sed '/^$/q')
  [[ $(grep -m1 '^author ' <<<"$raw") =~ ^author\ (.*)\ \<(.*)\>\ ([0-9]+\ [+-][0-9]{4})$ ]] || { echo "unreadable author of $c" >&2; exit 1; }
  an=${BASH_REMATCH[1]}; ae=${BASH_REMATCH[2]}; ad=${BASH_REMATCH[3]}
  [[ $(grep -m1 '^committer ' <<<"$raw") =~ ^committer\ (.*)\ \<(.*)\>\ ([0-9]+\ [+-][0-9]{4})$ ]] || { echo "unreadable committer of $c" >&2; exit 1; }
  cn=${BASH_REMATCH[1]}; ce=${BASH_REMATCH[2]}; cd=${BASH_REMATCH[3]}
  git cat-file commit "$c" | sed '1,/^$/d' >"$work/message"
  map[$c]=$(GIT_AUTHOR_NAME=$an GIT_AUTHOR_EMAIL=$ae GIT_AUTHOR_DATE=$ad \
            GIT_COMMITTER_NAME=$cn GIT_COMMITTER_EMAIL=$ce GIT_COMMITTER_DATE=$cd \
            git commit-tree "$tree" "${parents[@]}" <"$work/message")
done < <(git rev-list --reverse --topo-order "$tip")

echo "${map[$tip]}"
