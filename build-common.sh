# Shared bits for the build scripts and install-deps.sh. Sourced, not run directly.

say()  { printf '\033[1;35m==>\033[0m %s\n' "$*"; }
fail() { printf '\033[1;31mError:\033[0m %s\n' "$*" >&2; exit 1; }

VERSION=$(grep -m1 '^version' src-tauri/Cargo.toml | sed -E 's/.*"([0-9][^"]*)".*/\1/')

# Which family of distro this is: arch, debian (incl. Ubuntu, Mint…), fedora,
# or unknown. Uses ID and ID_LIKE from /etc/os-release, so derivatives such as
# CachyOS (ID_LIKE=arch) or Pop!_OS (ID_LIKE="ubuntu debian") are covered.
distro_family() {
  local ids=""
  [[ -r /etc/os-release ]] && ids=$(. /etc/os-release; echo "${ID:-} ${ID_LIKE:-}")
  case " $ids " in
    *" arch "*)                echo arch ;;
    *" debian "*|*" ubuntu "*) echo debian ;;
    *" fedora "*|*" rhel "*)   echo fedora ;;
    *)                         echo unknown ;;
  esac
}
