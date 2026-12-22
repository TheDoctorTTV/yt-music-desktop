# YouTube Music Desktop

An unofficial YouTube Music desktop app for Linux and Windows, built with
Rust and Tauri. Adds media controls, synced lyrics, and optional Discord Rich
Presence.

## Install

Grab the AppImage, Arch package or Windows `.exe` from the
[Releases](https://github.com/TheDoctorTTV/yt-music-desktop/releases) page.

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
./install-deps.sh   # pacman, dnf, or apt
./build-linux.sh    # AppImage (./build-arch.sh for the Arch package)
```

See [Docs.md](Docs.md) for build options, features, and development notes.

# Disclaimer
This project was made with the assistance of AI.
