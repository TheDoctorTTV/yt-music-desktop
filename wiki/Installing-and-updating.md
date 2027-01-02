The commands to install the app are in the
[README](https://github.com/TheDoctorTTV/yt-music-desktop/blob/rust-rebuild/README.md#install). This page
is what they do, how to undo them, and how updates work.

## The Linux repository

`add-repo.sh` (made from `add-repo.sh.in`) looks at `/etc/os-release`, trusts the signing key and adds the repository:

| | Writes |
|---|---|
| pacman | `/etc/pacman.d/ytmdesktop.conf`, and an `Include` line for it in `/etc/pacman.conf` |
| apt | `/etc/apt/sources.list.d/ytmdesktop.sources`, `/etc/apt/keyrings/ytmdesktop.asc` |
| dnf | `/etc/yum.repos.d/ytmdesktop.repo`, `/etc/pki/rpm-gpg/RPM-GPG-KEY-ytmdesktop` |

If the normal repository is still empty, it says so and gives the `beta`
command. To switch later, use the
[app's settings](#switching-to-pre-releases-and-back) or run it again with or
without `beta`. Run it with `remove` to undo it:

```sh
curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash -s remove
```

On Fedora, `dnf install` doesn't update an app that's already installed, so
the script also shows `dnf upgrade`.

On Arch, `sudo pacman -Syu yt-music-desktop` names the package on purpose:
pacman then installs the repository's version even over a `_beta` one it
thinks is newer.

## Switching to pre-releases and back

In the app (`channel.rs`), Settings → General → Pre-release
updates changes which repository the package manager uses:

```
Switch ─► pkexec asks for the password ─► set-channel (root) edits the
          repository file, then ends ─► the next system update uses it
```

- **The repository file is the setting.** The app reads it, so the switch
  always shows what the system does, also after running `add-repo.sh`.
- **The helper** (`packaging/linux/set-channel`, installed in
  `/usr/lib/yt-music-desktop/`) is the only part that runs as root. It takes
  only `stable` or `beta` and installs nothing. Its `.policy` file has the
  prompt's text and asks for the password every time.
- **No downgrades:** going back to normal releases keeps the installed beta
  until a newer version is out. On Arch the app shows plain
  `sudo pacman -Syu` for this: `sudo pacman -Syu yt-music-desktop` would
  offer to install the repository's version even if it's older. Updating only
  the app isn't offered there, because Arch doesn't support partial upgrades.
- **Greyed out** when there's no repository (the app then shows the
  `add-repo.sh` command), or when the app wasn't installed from a package.

## Updates in the app

**How it works** (`updates.rs`, as in the SmartHome app). About shows
the update status (Up to date / Update available / Newer than all
releases), the platform and how it was installed, and when it last checked.

- **Channel:** Settings → General → Pre-release updates. Off lists only
  normal releases, on lists both kinds. The highest version wins, so both
  channels get every new normal release, and only the pre-release one gets
  a beta that's higher. It defaults to the running
  version's kind, so a beta checks pre-releases. On Linux it switches the
  package manager's repository instead ([above](#switching-to-pre-releases-and-back)),
  which works the same way. The switch's tooltip says how
  to leave pre-releases: turn it off and wait for the next normal release, or
  install an older version from GitHub.
- **When:** at startup and every 24 hours (looked at hourly, so a computer
  that slept catches up). A newer version that can be installed here opens
  the update dialog with its notes: Update, or Skip (that version isn't
  offered again; the next one is).
- **About's one button:** Check for updates; Update when the channel's newest
  is newer, which opens the same dialog as confirmation. It only ever targets
  the channel's newest version and never downgrades: for an older version,
  download it from GitHub.
- **Installing (Windows only):** downloads the portable exe from the
  release, checks it is an exe, and swaps it in: the running exe is renamed
  to `<exe>.old` (deleted on the next start). Then the app restarts. The
  download address is looked up again in Rust, never taken from the page,
  and must be under this repo's releases. Not possible on Linux (the package
  manager owns the app) or in debug builds: About says so when there's a new
  version, on Linux with the command that updates it.
- **Release notes:** the dialog (the SmartHome app's, with its
  grow-from-the-button animation) shows what Update would install, else the
  running version's, else the newest. The Markdown is drawn by `renderNotes`
  in `app.js`, escaped first so it can't become HTML. Links in it and View
  on GitHub open in the browser.

## Where the app keeps its files

Linux: `~/.local/share/net.thedoctorttv.ytmusicdesktop/`. Windows:
`%LOCALAPPDATA%\net.thedoctorttv.ytmusicdesktop\`. The window size and
position are saved there too (the engine and sign-in windows are left out
of that). Settings are in `~/.config/net.thedoctorttv.ytmusicdesktop/settings.json`
(Windows: `%APPDATA%\net.thedoctorttv.ytmusicdesktop\`), with the `plugins` folder beside it. The installed app and the dev build share
it. The 1.x (Qt/Chromium) profile isn't carried over: sign in again.
