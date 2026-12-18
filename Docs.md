# Docs

## Building

```sh
./install-deps.sh     # install build dependencies (pacman, dnf, or apt/nala)
./build.sh arch       # Arch package  -> dist/arch/yt-music-desktop-*.pkg.tar.zst
./build.sh appimage   # AppImage      -> dist/qt/youtube-music-desktop.AppImage
./build.sh all        # both
```

`./build.sh` with no argument builds the Arch package if `makepkg` exists,
otherwise the AppImage. `BUILD_JOBS=8 ./build.sh` changes parallelism.

### Where the AppImage gets its libraries

The AppImage is built against the system the script runs on. It will run on
systems with the same or a newer glibc, and the build prints that minimum at the
end. So:

- Built on Arch: only runs on very recent distros.
- Built in an Ubuntu 22.04 distrobox: runs on 22.04 and newer.

To build in a distrobox:

```sh
distrobox create -n ytmd-build -i ubuntu:22.04
distrobox enter ytmd-build
./install-deps.sh
./build.sh appimage
```

If the distro's Qt is older than 6.8, `install-deps.sh` downloads Qt 6.8.3 into
`.tools/qt/` (x86_64 only) and the build picks it up. linuxdeploy is downloaded
into `.tools/` on first build.

### Arch package

`./build.sh arch` packages the current checkout (including uncommitted edits)
using `packaging/arch/PKGBUILD` and system Qt. Install with:

```sh
sudo pacman -U dist/arch/yt-music-desktop-*.pkg.tar.zst
```

The package is named `yt-music-desktop` because `youtube-music-desktop` is an
unrelated AUR package. The executable is still `youtube-music-desktop`.

### Plain CMake

Needs C++17, CMake 3.24+, Qt 6.8+ (Widgets, WebEngineWidgets, Network, D-Bus).

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --parallel 4
cmake --install build --prefix "$HOME/.local"   # optional
```

## Development

`./run-local.sh` rebuilds changed files and launches with `--debug`. Output also
goes to `/tmp/ytmd-local.log`. `./run-local.sh --no-build` skips the build.
Close any installed copy first; they share a profile.

### Flags

- `--debug`: log page loads and lyric lookups (not lyric text).
- `--menubar`: show the App menu. App → Graphics diagnostics opens `chrome://gpu`.
- `QT_QPA_PLATFORM=wayland` or `xcb` forces a platform.

### Tests

```sh
cmake -S . -B build -DBUILD_TESTING=ON
ctest --test-dir build --output-on-failure
dbus-run-session -- python3 tests/integration.py build/youtube-music-desktop
```

The integration test needs Python 3, gdbus, a Wayland display, and network
access. It uses a temporary profile and private D-Bus session.

## Features

### Media controls (MPRIS)

Registers `org.mpris.MediaPlayer2.ytmusicdesktop`: metadata, play/pause,
next/previous, seek, volume. Artwork prefers album art at 1200px, falling back
to the video thumbnail. It's cached locally (latest 128 files). The page bridge
is `src/player.js`; it may break when YouTube changes its page.

### Lyrics

In the Lyrics tab, pick a source: Auto (default), LRCLIB, SimpMusic, KuGou,
Lyrics.ovh, Genius, or YouTube Music. Timestamps come from LRCLIB, SimpMusic,
or KuGou and are only used if at least 60% of lines match. Click a timed line to
seek. The sync animation can be turned off in the panel.

Lookups send track info to the chosen services; no account cookies are sent.
Code: `src/lyrics.js` (panel) and `src/lyrics.cpp` (providers).

### Discord Rich Presence

Off by default. Turn it on in YouTube Music's Settings → General. Needs the
Discord desktop client running; talks over local IPC.

For the play/pause badges, upload `icons/yt-music-playing.png` and
`icons/yt-music-paused.png` to your Discord app's Rich Presence → Art Assets with
keys `yt-music-playing` and `yt-music-paused`. Fallback art uses key
`yt-music-discord-rpc`. Icons are from [Tabler Icons](https://tabler.io/icons) (MIT).

## Profile

Stored in `~/.local/share/thedoctorttv/net.thedoctorttv.ytmusicdesktop/chromium/`,
cache under `~/.cache/`. Only one instance can use it at a time. The AppImage,
Arch package, and dev build all share it.
