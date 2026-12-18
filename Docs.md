# Docs

## How it works

```
 YouTube Music page (WebKitGTK on Linux, WebView2 on Windows)
   │  injected: js/lyrics.js, js/discord-settings.js, js/shortcuts.js
   │
   │  every 500 ms app.rs runs js/player.js and gets the player state back
   ▼
 Hub (app.rs) ─┬─► mpris.rs    Linux media controls + artwork cache
               ├─► lyrics.rs   provider lookups → window.__ytmdLyrics.receive()
               └─► discord.rs  Discord IPC on its own thread
```

The page never calls into Rust: the app only runs scripts in it and reads
their results. So the website gets no access to Tauri commands. Media
control commands (play, seek, volume…) are small scripts run in the page.

Code lives in `src-tauri/`: Rust in `src/`, the injected scripts in `js/`.

## Building

```sh
./install-deps.sh           # Linux build dependencies (pacman, dnf or apt)
./install-deps.sh windows   # plus clang/lld, the Windows target and cargo-xwin
./build-linux.sh            # AppImage  -> dist/YouTube-Music-Desktop-<version>-x86_64.AppImage
./build-arch.sh             # Arch pkg  -> dist/yt-music-desktop-<version>-1-x86_64.pkg.tar.zst
./build-windows.sh          # Windows   -> dist/YouTube-Music-Desktop-<version>.exe
./build-all.sh              # all of them (skips Arch where makepkg is missing)
```

Rust comes from [rustup](https://rustup.rs). `install-deps.sh` installs the
Tauri CLI with cargo if it's missing.

### Where the AppImage gets its libraries

The AppImage bundles WebKitGTK, GTK and GStreamer from the system the build
runs on, and only runs on systems with the same or a newer glibc. Releases
are built in a Debian 13 container (glibc 2.41). To do the same locally:

```sh
distrobox create -n ytmd-build -i debian:13
distrobox enter ytmd-build
./install-deps.sh
./build-linux.sh
```

`bundleMediaFramework` in `tauri.conf.json` bundles GStreamer, which plays
the music. `build-linux.sh` also bundles the build system's
`libgpg-error.so.0`, which linuxdeploy skips but the bundled libgcrypt needs.

### Arch package

`./build-arch.sh` packages the current checkout (including uncommitted
edits) with `packaging/arch/PKGBUILD`, linked against Arch's own WebKitGTK.
Versions with a `-` become `_` for pacman (`2.0.0-beta1` → `2.0.0_beta1`).

The package is named `yt-music-desktop` because `youtube-music-desktop` is an
unrelated AUR package. The executable is still `youtube-music-desktop`.
`./prepare-aur.sh` makes the AUR recipe from a published tag; see RELEASING.md.

### Windows

Cross-built from Linux with cargo-xwin: one portable `.exe`, no installer.
It uses the WebView2 runtime that comes with Windows 10 and 11. Windows
media controls come from WebView2 itself, so `mpris.rs` is Linux only.

## Development

`./run-local.sh` builds what changed and starts the app with `--debug`. The
output also goes to `/tmp/ytmd-local.log`. Extra arguments go to the app.
Close any installed copy first; only one copy runs at a time.

### Flags

- `--debug`: log page loads, Discord and lyric lookups (not lyric text).
  On Windows there's no console, so it only shows when started from one.
- `--menubar`: show the App menu. App → Graphics diagnostics opens
  `webkit://gpu` (Linux) or `edge://gpu` (Windows).

Shortcuts: F5 reloads, Alt+Left goes back, Ctrl+Q quits.

### Tests

```sh
cd src-tauri && cargo test                      # Discord IPC, lyric matching
node tests/player.test.cjs                      # js/player.js
dbus-run-session -- python3 tests/integration.py src-tauri/target/debug/youtube-music-desktop
```

The integration test needs Python 3, gdbus, a display and network access. It
uses a temporary profile and private D-Bus session, and also checks that
WebKit doesn't register a second media player next to ours.

## Linux display and GPU rendering

`main.rs` sets these before GTK starts (a value you set yourself is kept):

- `GDK_BACKEND`: Wayland on a Wayland session, X11 otherwise. The AppImage's
  GTK hook would force X11.
- `WEBKIT_DISABLE_DMABUF_RENDERER=0`: keeps GPU rendering on.
- `WEBKIT_FORCE_DMABUF_RENDERER=1`: Debian's WebKitGTK (in the AppImage)
  switches NVIDIA to slow shared-memory rendering; this opts out.

Links opened from the app go through `xdg-open` with the AppImage's own
variables removed, or the browser can fail to start.

## Features

### Media controls (MPRIS, Linux)

Registers `org.mpris.MediaPlayer2.ytmusicdesktop`: metadata, play/pause,
stop, next/previous, seek, volume, raise and quit. Artwork prefers album art
at 1200px, then the video thumbnail, and is cached as PNG (newest 128 files)
in `~/.cache/net.thedoctorttv.ytmusicdesktop/artwork/`. The page bridge is
`js/player.js`; it may break when YouTube changes its page.

### Lyrics

In the Lyrics tab, pick a source: Auto (default), LRCLIB, SimpMusic, KuGou,
Lyrics.ovh, Genius, or YouTube Music. Timestamps come from LRCLIB, SimpMusic,
or KuGou and are only used if at least 60% of lines match. Click a timed line
to seek. The sync animation can be turned off in the panel.

Lookups send track info to the chosen services; no account cookies are sent.
Code: `js/lyrics.js` (panel) and `src/lyrics.rs` (providers).

### Discord Rich Presence

Off by default. Turn it on in YouTube Music's Settings → General. Needs the
Discord desktop client running (also the Flatpak or Snap one on Linux);
talks over local IPC.

For the play/pause badges, upload `icons/yt-music-playing.png` and
`icons/yt-music-paused.png` to your Discord app's Rich Presence → Art Assets with
keys `yt-music-playing` and `yt-music-paused`. Fallback art uses key
`yt-music-discord-rpc`. Icons are from [Tabler Icons](https://tabler.io/icons) (MIT).

## Profile

Linux: `~/.local/share/net.thedoctorttv.ytmusicdesktop/`. Windows:
`%LOCALAPPDATA%\net.thedoctorttv.ytmusicdesktop\`. The window size and
position are saved there too. The AppImage, Arch package and dev build share
it. The 1.x (Qt/Chromium) profile isn't carried over: sign in again.

## Releases

`.github/workflows/release.yml` builds the three files on GitHub and
publishes them:

```
checks ─┬─► appimage (debian:13 container, build-linux.sh)   ─┐
        ├─► arch     (archlinux container, build-arch.sh)     ├─► publish (tags only)
        └─► windows  (debian:13 container, build-windows.sh) ─┘
```

A tag push publishes the release; **Run workflow** stops after the builds and
leaves the files as the run's artifacts. Rust and cargo-xwin caches are saved
only on `main`, so run the workflow on `main` now and then to keep them warm.

**To release:**

1. Set `version` in `src-tauri/Cargo.toml`, and `prerelease` under
   `[package.metadata]` (`true` → pre-release, `false` → latest).
2. In `CHANGELOG.md`, rename `[Unreleased]` to `[<version>] - <date>` and add
   a new empty `[Unreleased]` above it.
3. Commit, then `git tag v<version>` and `git push origin v<version>`.

The `checks` job fails in seconds if the tag isn't `v` + the Cargo.toml
version, `prerelease` isn't a boolean, or CHANGELOG.md has no notes for that
version.
