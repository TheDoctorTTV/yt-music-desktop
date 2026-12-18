# YouTube Music Desktop

An unofficial YouTube Music desktop app for Linux, built with Qt 6 WebEngine.
Adds media controls (MPRIS), synced lyrics, and optional Discord Rich Presence.

## Install

Grab the AppImage or Arch package from the
[Releases](https://github.com/TheDoctorTTV/yt-music-desktop/releases) page.

## Build it yourself

```sh
./install-deps.sh   # pacman, dnf, or apt
./build.sh          # Arch package on Arch, AppImage everywhere else
```

The build uses whatever system it runs on. For an AppImage that works on older
distros, run both scripts inside an older distrobox (e.g. Ubuntu 22.04).

See [Docs.md](Docs.md) for build options, features, and development notes.

# Disclaimer
This project was made with the assistance of AI.
