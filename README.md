# YouTube Music Desktop

An unofficial YouTube Music desktop app for Linux and Windows, built with
Rust and Tauri. Adds media controls, synced lyrics, and optional Discord Rich
Presence.

## Install

Get the file for your system from the
[Releases](https://github.com/TheDoctorTTV/yt-music-desktop/releases) page:

| System | File | Install |
|---|---|---|
| Ubuntu 24.04+, Debian 13+ | `.deb` | `sudo apt install ./yt-music-desktop-*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./yt-music-desktop-*.rpm` |
| Arch | `.pkg.tar.zst` | use the repository below |
| Windows 10, 11 | `.exe` | none, just run it |

### Arch: install and update with pacman

Add the repository once, then the app updates with the rest of your system:

```sh
curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash
sudo pacman -Syu yt-music-desktop
```

For pre-releases, end the first line with `sudo bash -s beta` instead. What
the script does, and how to undo it: [Docs.md](Docs.md#pacman-repository).

## Build it yourself

```sh
cd src-tauri
cargo tauri build --no-bundle   # -> target/release/youtube-music-desktop
```

See [Docs.md](Docs.md#building) for what to install first, other builds, features, and development notes.

## License

[GPL-3.0](LICENSE). You may use, change and share it. If you share it, keep the
copyright notices, say what you changed, and offer the source under the same
license.

# Disclaimer
This project was made with the assistance of AI.
