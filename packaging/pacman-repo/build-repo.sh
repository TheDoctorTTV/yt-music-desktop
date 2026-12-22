#!/usr/bin/env bash
# Build the signed pacman repositories served by GitHub Pages  ->  <output folder>
#
#   packaging/pacman-repo/build-repo.sh <output folder>
#
#   <out>/ytmdesktop/x86_64/       newest normal release
#   <out>/ytmdesktop-beta/x86_64/  newest release of either kind
#   <out>/key.asc                  public signing key
#   <out>/add-repo.sh              what users run to add a repository
#
# Packages come from the GitHub releases, so the site can be rebuilt at any
# time. Run by .github/workflows/pages.yml in an Arch container. Needs pacman,
# gh and gpg, and the private key (armored, no passphrase) in PACMAN_SIGNING_KEY.
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
repo=${GITHUB_REPOSITORY:-TheDoctorTTV/yt-music-desktop}
url=${PAGES_URL:-https://thedoctorttv.github.io/yt-music-desktop}
url=${url%/}

fail() { echo "Error: $*" >&2; exit 1; }

[[ $# == 1 ]] || fail "Usage: $0 <output folder>"
[[ -n "${PACMAN_SIGNING_KEY:-}" ]] || fail "PACMAN_SIGNING_KEY is empty. Add it as a repository secret (Docs.md, \"Pacman repository\")."
mkdir -p "$1"
out=$(readlink -f "$1")
work=$(mktemp -d)
trap 'gpgconf --kill all 2>/dev/null || true; rm -rf "$work"' EXIT

# A keyring of its own, deleted on exit.
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --quiet --import <<<"$PACMAN_SIGNING_KEY"
unset PACMAN_SIGNING_KEY
fingerprint=$(gpg --batch --list-secret-keys --with-colons | awk -F: '$1 == "fpr" { print $10; exit }')
[[ -n "$fingerprint" ]] || fail "PACMAN_SIGNING_KEY holds no private key."

# One line per Arch package: prerelease flag, file name, download address.
gh api --paginate "repos/$repo/releases?per_page=100" --jq '
  .[] | select(.draft | not) | .prerelease as $pre | .assets[]
  | select(.name | test("^yt-music-desktop-[^-]+-[0-9]+-x86_64\\.pkg\\.tar\\.zst$"))
  | [$pre, .name, .browser_download_url] | @tsv' > "$work/packages"

# newest <include pre-releases: true|false>  ->  "<name> <address>", or nothing
newest() {
  local best='' line='' pre name address version
  while IFS=$'\t' read -r pre name address; do
    [[ "$pre" == true && "$1" == false ]] && continue
    version=${name#yt-music-desktop-}
    version=${version%-x86_64.pkg.tar.zst}
    # 2.0.0_beta1 and _beta2: pacman sorts them after 2.0.0, so whoever
    # installed one from here would get no further updates.
    [[ "$version" == *_* ]] && continue
    if [[ -z "$best" ]] || (( $(vercmp "$version" "$best") > 0 )); then
      best=$version
      line="$name $address"
    fi
  done < "$work/packages"
  echo "$line"
}

# add_repo <repository name> <include pre-releases: true|false>
add_repo() {
  local dir="$out/$1/x86_64" name address kind
  read -r name address <<<"$(newest "$2")"
  [[ -n "$name" ]] || fail "No release has an Arch package for $1."
  echo "$1: $name"
  mkdir -p "$dir"
  curl --fail --silent --show-error --location --retry 3 -o "$dir/$name" "$address"
  gpg --batch --yes --local-user "$fingerprint" --detach-sign --no-armor "$dir/$name"
  repo-add --quiet --sign --key "$fingerprint" "$dir/$1.db.tar.gz" "$dir/$name"
  # repo-add makes <name>.db a link to <name>.db.tar.gz; serve plain files.
  for kind in db files; do
    mv -f "$dir/$1.$kind.tar.gz" "$dir/$1.$kind"
    mv -f "$dir/$1.$kind.tar.gz.sig" "$dir/$1.$kind.sig"
  done
}

add_repo ytmdesktop false
add_repo ytmdesktop-beta true

gpg --batch --armor --export "$fingerprint" > "$out/key.asc"
sed -e "s|@URL@|$url|g" -e "s|@FINGERPRINT@|$fingerprint|g" "$here/add-repo.sh.in" > "$out/add-repo.sh"
echo "Signed with $fingerprint"
