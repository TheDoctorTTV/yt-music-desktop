# YouTube Music Desktop

An unofficial YouTube Music desktop app for Linux and Windows, built with
Rust and Tauri. Adds media controls, synced lyrics, and optional Discord Rich
Presence.

## Install

### Linux: install and update with your package manager

For Arch, Ubuntu 24.04+, Debian 13+, Fedora and distros based on them. Add the
repository once, then the app updates with the rest of your system.

**Releases** (Ubuntu, Debian and Fedora: from 2.0.0 on)

```sh
curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash
```

**Pre-releases**

```sh
curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash -s beta
```

Then install the app:

| System | Command |
|---|---|
| Arch | `sudo pacman -Syu yt-music-desktop` |
| Ubuntu, Debian | `sudo apt update && sudo apt install yt-music-desktop` |
| Fedora | `sudo dnf install --refresh yt-music-desktop`<br>To update: `sudo dnf upgrade --refresh yt-music-desktop` |

What the script does, and how to undo it:
[Installing and updating](https://github.com/TheDoctorTTV/yt-music-desktop/wiki/Installing-and-updating).

### Windows

Download the `.exe` from the
[Releases](https://github.com/TheDoctorTTV/yt-music-desktop/releases) page and
run it. The Linux packages are there too.

## Build it yourself

```sh
cd src-tauri
cargo tauri build --no-bundle   # -> target/release/youtube-music-desktop
```

See [Building](https://github.com/TheDoctorTTV/yt-music-desktop/wiki/Building) for what to install first and other
builds. Features, plugins and development notes are in the
[wiki](https://github.com/TheDoctorTTV/yt-music-desktop/wiki) too.

## License

[GPL-3.0](LICENSE). You may use, change and share it. If you share it, keep the
copyright notices, say what you changed, and offer the source under the same
license.

# Disclaimer
This project was made with the assistance of AI.
