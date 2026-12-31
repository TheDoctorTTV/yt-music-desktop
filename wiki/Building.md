Releases are built by GitHub Actions (see [Releases](Releases)). To build one yourself,
install Rust from [rustup](https://rustup.rs), then the Tauri CLI:

```sh
cargo install tauri-cli --version "^2" --locked
```

and the system packages:

| Distro | Packages |
|---|---|
| Arch | `base-devel webkit2gtk-4.1 librsvg xdotool gst-plugins-base gst-plugins-good gst-plugins-bad gst-libav` |
| Debian, Ubuntu | `build-essential pkg-config libssl-dev libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav` |
| Fedora | `gcc gcc-c++ make pkgconf-pkg-config openssl-devel webkit2gtk4.1-devel librsvg2-devel libxdo-devel gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugin-libav` |

Then, in `src-tauri/`:

```sh
cargo check                       # look for errors, build nothing
cargo tauri build --no-bundle     # release build -> target/release/youtube-music-desktop
```

Use `cargo tauri build`, not `cargo build --release`: Tauri's CLI also turns
on its production setting (`tauri/custom-protocol`). `--no-bundle` makes just
the program. The app uses the system's WebKitGTK, GTK and GStreamer (which
plays the music); nothing is bundled.

There was an AppImage up to 2.0.0 beta 3. It bundled those libraries, which
made it about 185 MB against 4 MB for the Arch package.

## Arch package

The `arch` job in `release.yml` builds it in an Arch container with
`packaging/arch/PKGBUILD`, linked against Arch's own WebKitGTK.
The `-` in a version is dropped for pacman (`2.0.0-beta3` → `2.0.0beta3`),
which sorts before `2.0.0`. The first two betas used `2.0.0_beta1`, which
pacman sorts *after* `2.0.0`, so they need one update by hand.

The package is named `yt-music-desktop` because `youtube-music-desktop` is an
unrelated AUR package. The executable is still `youtube-music-desktop`. The
app isn't on the AUR: it has its own pacman repository (see
[Releases](Releases#package-repositories)).

## .deb and .rpm

The `deb-rpm` job in `release.yml` builds the program once, on Ubuntu 24.04,
and [nfpm](https://nfpm.goreleaser.com) packs it twice from
`packaging/nfpm.yaml`:

```
cargo build ─► youtube-music-desktop ─► nfpm ─┬─► .deb
                                              └─► .rpm
```

- **Why Ubuntu 24.04:** a program needs the glibc it was built with or newer.
  Its 2.39 covers Ubuntu 24.04, Debian 13, Fedora 40 and newer; Debian 12 and
  Ubuntu 22.04 are too old.
- **Dependencies** are listed per format, because the names differ. apt and
  dnf install the missing ones. `dpkg -i` and `rpm -i` don't: use
  `apt install ./file.deb` and `dnf install ./file.rpm`.
- **Versions:** `2.0.0-beta3` becomes `2.0.0~beta3` inside the packages. `~`
  sorts before `2.0.0`; with `-`, apt would think the beta is newer than the
  final version. File names keep the `-`.
- **Test:** `test-pkgs` installs them on clean Ubuntu, Debian and Fedora
  containers and checks every library is found. It doesn't start the app.

To make them yourself, install nfpm, build the app, then in the project folder:

```sh
export PKG_VERSION='2.0.0~beta3'
mkdir -p dist
nfpm package -f packaging/nfpm.yaml -p deb -t dist/
nfpm package -f packaging/nfpm.yaml -p rpm -t dist/
```

They then need your system's glibc or newer, whatever the package says.

## Windows

Cross-built from Linux with cargo-xwin: one portable `.exe`, no installer.
Install `clang`, `lld` and `llvm`, then once:

```sh
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin
```

and in `src-tauri/`:

```sh
# Accepts Microsoft's license for the C runtime and SDK it downloads.
export XWIN_ACCEPT_LICENSE=1
cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle
# -> target/x86_64-pc-windows-msvc/release/youtube-music-desktop.exe
```

It uses the WebView2 runtime that comes with Windows 10 and 11. Media
controls are `smtc.rs` (see [Features](Features#media-controls-on-windows)). Every window starts WebView2 with the
same flags (`desktop::WEBVIEW2_ARGS`): wry's defaults, plus
`HardwareMediaKeyHandling` and `MediaSessionService` switched off so WebView2
doesn't add a media controls entry of its own for the hidden engine, plus
`--autoplay-policy=no-user-gesture-required`, because the hidden engine never
gets a click and would otherwise refuse to start a song.
