#!/usr/bin/env bash
# Build the signed pacman, apt and dnf repositories served by GitHub Pages
#
#   packaging/repos/build-repo.sh <output folder>
#
#                 normal releases           pre-releases too
#   pacman        ytmdesktop/x86_64/        ytmdesktop-beta/x86_64/
#   apt           deb/dists/stable/         deb/dists/beta/
#   dnf           rpm/stable/               rpm/beta/
#
#   key.asc       public signing key
#   add-repo.sh   what users run to add the repository for their system
#
# Each holds only the newest package. Packages come from the GitHub releases,
# so the site can be rebuilt at any time. Run by .github/workflows/pages.yml
# in an Arch container. Needs pacman, apt, createrepo_c, rpm-tools, gh and gpg,
# and the private key (armored, no passphrase) in PACMAN_SIGNING_KEY. The name
# is from when there was only pacman; it signs all three.
set -euo pipefail
here=$(dirname "$(readlink -f "$0")")
repo=${GITHUB_REPOSITORY:-TheDoctorTTV/yt-music-desktop}
url=${PAGES_URL:-https://thedoctorttv.github.io/yt-music-desktop}
url=${url%/}

fail() { echo "Error: $*" >&2; exit 1; }

[[ $# == 1 ]] || fail "Usage: $0 <output folder>"
[[ -n "${PACMAN_SIGNING_KEY:-}" ]] || fail "PACMAN_SIGNING_KEY is empty. Add it as a repository secret (wiki/Releases.md, \"Package repositories\")."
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
sign() { gpg --batch --yes --local-user "$fingerprint" "$@"; }

# One line per file in the releases: prerelease flag, file name, download address.
gh api --paginate "repos/$repo/releases?per_page=100" --jq '
  .[] | select(.draft | not) | .prerelease as $pre | .assets[]
  | [$pre, .name, .browser_download_url] | @tsv' > "$work/files"

# newest <file name ending> <include pre-releases: true|false>
#   ->  "<name> <address>" of the newest yt-music-desktop-<version><ending>, or nothing
newest() {
  local best='' line='' pre name address version
  while IFS=$'\t' read -r pre name address; do
    [[ "$name" == yt-music-desktop-*"$1" ]] || continue
    [[ "$pre" == true && "$2" == false ]] && continue
    version=${name#yt-music-desktop-}
    version=${version%"$1"}
    # Arch, 2.0.0_beta1 and _beta2: pacman sorts them after 2.0.0, so whoever
    # installed one from here would get no further updates.
    [[ "$version" == *_* ]] && continue
    version=${version//-/} # 2.0.0-beta3 -> 2.0.0beta3, which vercmp sorts before 2.0.0
    if [[ -z "$best" ]] || (( $(vercmp "$version" "$best") > 0 )); then
      best=$version
      line="$name $address"
    fi
  done < "$work/files"
  echo "$line"
}

# fetch <file name ending> <include pre-releases> <folder>  ->  sets $file ("" if there is none)
fetch() {
  local address
  read -r file address <<<"$(newest "$1" "$2")"
  mkdir -p "$3"
  [[ -n "$file" ]] || return 0
  curl --fail --silent --show-error --location --retry 3 -o "$3/$file" "$address"
}

# pacman_repo <repository name> <include pre-releases>
pacman_repo() {
  local dir="$out/$1/x86_64" file kind
  fetch -1-x86_64.pkg.tar.zst "$2" "$dir"
  [[ -n "$file" ]] || fail "No release has an Arch package for $1."
  echo "pacman $1: $file"
  sign --detach-sign --no-armor "$dir/$file"
  repo-add --quiet --sign --key "$fingerprint" "$dir/$1.db.tar.gz" "$dir/$file"
  # repo-add makes <name>.db a link to <name>.db.tar.gz; serve plain files.
  for kind in db files; do
    mv -f "$dir/$1.$kind.tar.gz" "$dir/$1.$kind"
    mv -f "$dir/$1.$kind.tar.gz.sig" "$dir/$1.$kind.sig"
  done
}

# The apt and dnf repositories are left empty when there's no package yet: the
# first normal release with a .deb and .rpm is 2.0.0. An empty one works, and
# the package appears in it later; a missing one is an error on every update.

# apt_repo <stable|beta> <include pre-releases>
# The packages are found through signed lists: InRelease has the checksum of
# Packages, which has the checksum of the .deb.
apt_repo() {
  local dists="dists/$1" file
  fetch -amd64.deb "$2" "$out/deb/pool/$1"
  echo "apt $1: ${file:-nothing yet}"
  mkdir -p "$out/deb/$dists/main/binary-amd64"
  (
    cd "$out/deb" # file names in the lists are relative to this folder
    apt-ftparchive packages "pool/$1" > "$dists/main/binary-amd64/Packages"
    gzip -9kn "$dists/main/binary-amd64/Packages"
    apt-ftparchive \
      -o APT::FTPArchive::Release::Origin="YouTube Music Desktop" \
      -o APT::FTPArchive::Release::Label="YouTube Music Desktop" \
      -o APT::FTPArchive::Release::Suite="$1" \
      -o APT::FTPArchive::Release::Codename="$1" \
      -o APT::FTPArchive::Release::Architectures=amd64 \
      -o APT::FTPArchive::Release::Components=main \
      release "$dists" > "$work/Release"
    mv "$work/Release" "$dists/Release"
    sign --clearsign -o "$dists/InRelease" "$dists/Release"
    sign --armor --detach-sign -o "$dists/Release.gpg" "$dists/Release"
  )
}

# dnf_repo <stable|beta> <include pre-releases>
dnf_repo() {
  local dir="$out/rpm/$1" file
  fetch -x86_64.rpm "$2" "$dir"
  echo "dnf $1: ${file:-nothing yet}"
  if [[ -n "$file" ]]; then
    rpmsign --define "_openpgp_sign_id $fingerprint" --addsign "$dir/$file" >/dev/null
    rpm -qp --qf '%{RSAHEADER:pgpsig}%{DSAHEADER:pgpsig}%{OPENPGP:pgpsig}\n' "$dir/$file" 2>/dev/null \
      | grep -qi "${fingerprint: -16}" || fail "$file was not signed."
  fi
  createrepo_c --quiet "$dir"
  sign --armor --detach-sign "$dir/repodata/repomd.xml"
}

pacman_repo ytmdesktop false
pacman_repo ytmdesktop-beta true
apt_repo stable false
apt_repo beta true
dnf_repo stable false
dnf_repo beta true

gpg --batch --armor --export "$fingerprint" > "$out/key.asc"
sed -e "s|@URL@|$url|g" -e "s|@FINGERPRINT@|$fingerprint|g" "$here/add-repo.sh.in" > "$out/add-repo.sh"
echo "Signed with $fingerprint"
