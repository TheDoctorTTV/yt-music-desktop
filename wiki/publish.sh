#!/usr/bin/env bash
# Publish the pages in this folder to the GitHub wiki
#
#   wiki/publish.sh [commit message]
#
#   wiki/ ──copy──► ../yt-music-desktop.wiki ──commit, push──► live pages
#
# The wiki becomes an exact copy of this folder (without this script), so a
# page deleted here is deleted there. It shows what changes and asks before
# publishing. The wiki's own repository is cloned next to the project the
# first time.
set -euo pipefail
pages=$(dirname "$(readlink -f "$0")")
wiki=$(dirname "$(dirname "$pages")")/yt-music-desktop.wiki
url=${WIKI_URL:-https://github.com/TheDoctorTTV/yt-music-desktop.wiki.git}
message=${1:-Updated wiki pages}

fail() { echo "Error: $*" >&2; exit 1; }
ask() { read -rp "$1 [y/N] " answer && [[ "$answer" == [yY]* ]]; }
in_wiki() { git -C "$wiki" "$@"; }

[[ -f "$pages/Home.md" ]] || fail "$pages has no Home.md, the wiki's front page."
[[ -e "$wiki" ]] || git clone "$url" "$wiki"
[[ $(in_wiki remote get-url origin 2>/dev/null) == "$url" ]] || fail "$wiki isn't a clone of $url."
[[ -z $(in_wiki status --porcelain) ]] || fail "$wiki has changes that aren't committed. Commit or discard them first."

# Someone edited the wiki on GitHub: this folder doesn't have those edits.
in_wiki fetch --quiet
if [[ -n $(in_wiki log --oneline 'HEAD..@{upstream}') ]]; then
  echo "The wiki was edited on GitHub since you last published:"
  in_wiki --no-pager log --format='  %h %an: %s' 'HEAD..@{upstream}'
  in_wiki --no-pager diff 'HEAD...@{upstream}'
  ask "Publishing replaces those edits with this folder. Go on?" || { echo "Nothing published. Copy the edits into $pages first."; exit 0; }
  in_wiki merge --quiet --ff-only '@{upstream}' || fail "$wiki and GitHub both have new commits. Sort that out there with git first."
fi

# Until it's committed, stopping (also with Ctrl+C) puts the clone back.
trap 'in_wiki reset --quiet --hard' EXIT
in_wiki rm -r --quiet --ignore-unmatch .
cp -r "$pages/." "$wiki/"
rm "$wiki/$(basename "$0")"
in_wiki add --all

if in_wiki diff --cached --quiet; then
  # Also publishes a commit whose push failed last time.
  [[ -n $(in_wiki log --oneline '@{upstream}..HEAD') ]] || { echo "Nothing to publish: the wiki is up to date."; exit 0; }
else
  in_wiki --no-pager diff --cached --stat
  ask "Publish as \"$message\"?" || { echo "Nothing published."; exit 0; }
  in_wiki commit --quiet -m "$message"
fi
in_wiki push --quiet
echo "Published: ${url%.wiki.git}/wiki"
