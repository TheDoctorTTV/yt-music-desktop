# Changelog

Each `## [<version>]` section becomes the notes of the GitHub release tagged
`v<version>` (.github/workflows/release.yml). Collect changes under
`[Unreleased]`; at release time rename it to the version and date, and add a
new empty `[Unreleased]` above it.

## [2.0.0-rc4] - [2027-1-2]

### Added
- A ☰ button next to the logo collapses the sidebar to just its icons. It stays
  that way the next time you open the app.

### Changed
- Plugins, Settings, About and Debug moved from the sidebar to the menu on your
  profile picture. The menu is there when you're signed out too.
- Switch profile in that menu pops out your other accounts.
- The sidebar no longer shows the version: it's on About.
- Settings → YouTube Music: what a switch does is back, as a tooltip when you
  point at it.
- Settings → General: the switches are one above the other, as under YouTube
  Music.

### Fixed
- Settings → General: the switches and the Sidebar dropdown moved around or
  changed width when you resized the window.

## [2.0.0-rc3] - [2027-1-1]
### Added
- OLED theme: a true black background with red accents.

### Fixed
- Not allowing to use a brand account or switch brand accounts.

### Changed
- Username doesn't show byt default, clicking the profile picture will show username and account switch.

## [2.0.0-rc2] - 2027-1-1

### Changed
- Cleaned up settings page: the YouTube Music settings are only their names
  now, without a description under each.
- Debug page: removed the long text at the top.

### Fixed
- Debug page (Linux): the performance boxes appeared after a few seconds and
  pushed the console down. They're there from the start now, with a loading
  animation until the numbers come.
- The word "null" could show in the search suggestions, above Up next and at
  the top of some pages.

## [2.0.0-rc1] - 2026-12-31

### Added
- YouTube Music's own settings in Settings → YouTube Music, when signed in:
  audio quality, dynamic queue, continue listening on connected devices, liked
  music from YouTube, and pausing or clearing your watch and search history.
  They're saved on your YouTube account, so they change on your other devices
  too.
- A system tray icon. Click it to show or hide the window; its menu has the
  song, play/pause, previous, next, updates and Quit. On GNOME it needs the
  AppIndicator extension.
- Settings → General: Close to tray (the window's X hides the app and the music
  keeps playing), Start with the system and Start minimized. All off at first.
- A hidden Debug page for reporting problems: click the logo on About seven
  times. It shows how much CPU and memory the app uses (Linux) and the end of
  its log, and saves the log where you want. It stays on until you turn it off,
  so the next start is logged too.

### Changed
- The log no longer says which songs you play: songs and playlists are only
  numbered. It has your system's and packages' versions now.

## [2.0.0-beta7] - 2026-12-31

### Added
- Plugins, on their own page in the sidebar: CSS that changes how the app
  looks, and page scripts that run on YouTube Music's page. They're made by
  other people and aren't checked by the app, so only use ones you trust; it
  asks before it runs a page script. If one breaks the app, start it with
  `--safe-mode`. How to install and write them is in the
  [wiki](https://github.com/TheDoctorTTV/yt-music-desktop/wiki/Plugins).
- A Skip ad button in the player bar, while YouTube offers to skip the ad. It
  presses YouTube's own button.
- Plugins and Skip ad haven't been tested on Windows yet. If something doesn't
  work there, please
  [open an issue](https://github.com/TheDoctorTTV/yt-music-desktop/issues/new).

### Changed
- The volume slider gives quiet volumes more room, so a low volume is easier
  to set exactly.
- The app keeps the volume you chose in it. Changing its volume in the
  system's mixer is undone; use the app's slider or, on Linux, your desktop's
  media controls.
- The log in the terminal also shows ads, plugins, and songs that don't start
  playing.
- The documentation moved to the
  [wiki](https://github.com/TheDoctorTTV/yt-music-desktop/wiki).
- Settings: the note about leaving pre-releases is now a tooltip on the switch.

### Fixed
- The purple Amethyst theme could show for a moment when the app started,
  before changing to the theme you picked.
- With the sidebar set to the right, it could show on the left for a moment
  when the app started.
- The volume could change on its own during a song, mostly from below 5% up
  to 5%, and stay there.
- The Shuffle button did nothing on playlists made by YouTube, such as
  Christmas Hits.

## [2.0.0-beta6] - 2026-12-23

### Changed
- Linux: Settings → General → Pre-release updates now switches the repository
  your package manager updates the app from. It asks for your password each
  time. Before, it only changed what About listed.
- With pre-releases on, the app also updates to normal releases. Before, it
  only looked at pre-releases, so a beta was never offered the final version.
- Settings: a note under Pre-release updates on how to leave pre-releases.

### Removed
- Windows: the Downgrade button. For an older version, download it from
  GitHub.

### Fixed
- The play and pause icons could get stuck on top of each other after quick
  play/pause changes.
- Fedora: `add-repo.sh` gave a command that doesn't update an installed app.
  It now shows `dnf upgrade` for that.

## [2.0.0-beta5] - 2026-12-22

### Fixed
- Windows: Home could fail to load when the app started ("state not
  managed for field `api`").
- Fedora, Debian and Ubuntu: `add-repo.sh` now says so when there are only
  pre-releases, instead of giving an install command that fails.

## [2.0.0-beta4] - 2026-12-22

### Added
- A `.deb` for Ubuntu 24.04+ and Debian 13+, and an `.rpm` for Fedora. They
  use the system's libraries, so they're about 4 MB.
- apt and dnf repositories, next to the pacman one, so the app updates with
  the rest of the system there too. To add the one for your system, with
  pre-releases:
  `curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash -s beta`
- A license: GPL-3.0.

### Changed
- Linux: links open in the browser without the app's own display settings.

### Removed
- The AppImage. It bundled its own copy of the system's web view and media
  libraries, which made it about 185 MB. If you use it, switch to the
  package for your distro; it won't update any further.
- Updating from inside the app on Linux: your package manager does that.
  About still says when there's a new version.

## [2.0.0-beta3] - 2026-12-22

### Added
- Arch: a pacman repository, so the app updates with `pacman -Syu`. How to
  add it is in the README.

### Fixed
- Arch: pre-releases now update to the final version. Coming from 2.0.0
  beta 1 or 2, update once by hand: add the pre-release repository, then
  run `sudo pacman -Syu yt-music-desktop`.

## [2.0.0-beta2] - 2026-12-21

### Added
- A log of what the app does (start-up, the system, sign-in, songs,
  problems), printed live when it's started from a terminal (on Windows
  too: Command Prompt or PowerShell), with tokens, cookies and email
  addresses taken out: for troubleshooting. It isn't saved to a file.

### Fixed
- Windows: signing in showed a blank window and made the app stop
  responding (play/pause, links, starting songs). (#6)

## [2.0.0-beta1] - 2026-12-21

First pre-release of 2.0: a new interface of the app's own, with YouTube
Music running hidden behind it.

### Changed
- Home appears much sooner after starting the app: pages and the account
  now come straight from YouTube Music's API instead of through the hidden
  YouTube Music page, which is busy starting up for several seconds.
- Covers on Home and Explore are all square, as in YouTube Music.
- Home shows Speed dial (two rows of your most played), paged like
  YouTube Music's.
- Pages stay in a centred column on wide screens.
- The player bar's right side works like YouTube Music's: volume (opens on
  hover, the speaker mutes), repeat, shuffle, and ⌃ for the Now playing
  view. Like and dislike sit next to the song when signed in.
- Now playing view: the cover large, with Up next (the queue, its filter
  chips, click a song to play it) and Related music beside it.
- New custom interface instead of YouTube Music's own: sidebar (left or
  right), player bar, 10 themes (Amethyst by default), Settings and About.
  YouTube Music runs hidden in the background for sign-in and playback.
- Sign-in opens Google's sign-in page in its own small window. Signed in,
  the sidebar shows your profile photo and name, with Sign out in its menu.
- Discord Rich Presence is switched on in the app's Settings → General.
- Settings uses collapsible, animated cards (Theme, General); the sidebar
  side is a dropdown under General.
- Rewritten in Rust with Tauri. The app now uses the system web view:
  WebKitGTK on Linux, WebView2 on Windows, instead of bundled Chromium.
- The AppImage is built in a Debian 13 container (tested on Zorin OS 18.2).
- Builds use `./build-linux.sh`, `./build-arch.sh` and `./build-windows.sh`;
  `./install-deps.sh` installs dependencies with pacman, dnf or apt.
- The profile moved to `~/.local/share/net.thedoctorttv.ytmusicdesktop/`. Sign in again after updating.

### Added
- Search in a header at the top of every page, with suggestions while you
  type, filters (Songs, Albums…) and a top result.
- Lyrics and Comments tabs in the Now playing view. Lyrics come from LRCLIB
  and LastWave Lyrics (synced, following the song; click a line to jump
  there), or YouTube Music's own when neither has the song; the source is
  named above them. Comments show Top or Newest, with replies.
- History and Library pages in the sidebar (signed in). Library has your
  playlists, liked songs, albums, artists, profiles and podcasts, with
  YouTube Music's filters and Sort by.
- Shuffle button on album and playlist pages.
- ✕ on the player bar closes the player and clears the queue. Clicking the
  bar's empty space opens the Now playing view; clicking its big cover
  plays or pauses.
- The volume and the window size are remembered; the speaker icon shows
  the volume level.
- The player bar's buttons, chips, Refresh and search animate: play/pause morphs, like and dislike
  pop, repeat and shuffle turn, the speaker's waves follow the volume, and
  a new song slides in; a ring shows while a song loads. With Reduce
  motion they become simple fades.
- Settings → Accessibility: Reduce motion (animations become simple fades;
  also follows the system setting) and Reduce transparency (solid panels,
  no blur).
- Right-click a song, album, playlist or artist for its menu, as in
  YouTube Music: Play next, Add to queue, Shuffle play, Start mix, Go to
  artist or album, Save to library, Not interested, Remove from history,
  Pin to Speed dial, Copy link. The web page's own menu and shortcuts
  (reload, inspect, save image…) are gone.
- Audio only: YouTube Music is kept in Song mode and asked for audio-only
  streams, and a video that plays anyway uses the lowest quality, so the
  hidden player isn't decoding video. Ads are played: the player bar says
  "Ad" and seeking and skipping are off until it ends.
- Updates: About checks for a new version at startup and every 24 hours,
  shows the platform and when it last checked, and installs the AppImage or
  Windows exe in place (Update, or Downgrade from a pre-release). Release
  notes open in the app. Settings → General → Pre-release updates picks the
  channel.
- Home (with mood filters, more shelves as you scroll) and Explore (new
  releases, charts, moods and genres), from YouTube Music's own data.
- Album, playlist and artist pages. Click a cover or title to open it, hover
  it to play it; artist and album names open their pages, also in the player
  bar. Back button, mouse back button and Alt+Left go back.
- Windows build: a single portable `.exe`, with Windows media controls
  (the media overlay, lock screen and media keys).
- GitHub Actions release workflow: AppImage, Arch package and Windows `.exe`
  on every `v*` tag, with this changelog as the release notes.
- Discord Rich Presence also finds the Flatpak and Snap Discord clients.
- Debug builds (`./build-linux.sh --debug`) with a Debug page: engine
  controls and a live console. The log covers system details (OS, CPU,
  memory, GPU, display, web view), startup timing, the engine page's load
  timing, API request timing, track changes and the UI's own timing. Its
  Performance card shows CPU, memory, video memory and disk use for the app
  and each web view process, and the log can be saved to a file.

### Fixed
- The desktop media controls' progress bar starts again with each new song
  instead of running on from the last one.

### Removed
- Qt, CMake and the Qt AppImage build scripts.
- The connection-error message in the status bar.
- The `--debug` and `--menubar` launch options and the App menu. Full
  logging is now in debug builds only.
- Lyrics from Genius, KuGou, Lyrics.ovh and SimpMusic, and the lyrics
  source choice: the app picks the best of the free sources itself.

## [1.2.0] - 2026-10-09

- Add optional Discord Rich Presence with an off-by-default switch in YouTube
  Music's General settings. The choice is saved in the local app profile.
- Show the current track, artist, link, available album art, and a custom
  fallback image in Discord. Display play and pause badges over the artwork.
- Show song position as `elapsed / duration` text, updating about every five
  seconds while playing and remaining fixed while paused. Discord's separate
  activity clock continues to run.
- Clear the presence when playback stops, the switch is turned off, or the app
  exits. Connect through Discord's local IPC without a bot or account login.

## [1.1.0] - 2026-10-01

- Add a lyrics panel with automatic fallback and a choice of LRCLIB, SimpMusic,
  KuGou, Lyrics.ovh, Genius, or YouTube Music.
- Find matching timestamps independently of the selected lyrics provider, with
  optional scrolling, word highlighting, and seeking by clicking a timed line.
- Use provider word timestamps when available and estimated word timing for
  lyrics that only have line timestamps.
- Improve lookup metadata and title cleanup, retry temporary provider failures,
  and retain lyrics through end of song duration changes.
- Style the lyrics dropdown and animation switch to fit YouTube Music.
- Add optional `--debug` logging and a local development run script. Show lyrics
  source and timing diagnostics in the panel only when debug mode is enabled.

## [1.0.0] - 2026-09-10

First stable Qt release. This is the cumulative release changelog from the
`v0.2.0` Git tag to 1.0.0, including changes made during the intervening beta work.

### Application and interface

- Replaced the Deno Desktop/TypeScript shell and WebKitGTK engine with a C++17
  application using Qt 6 WebEngine, which embeds Chromium directly.
- Kept the official YouTube Music interface for browsing, authentication,
  libraries, playlists and playback.
- Open the website directly, removing the local HTTP splash server and startup
  animation.
- Hide the native App menu by default. Enable it with `--menubar` or `-menubar`.
- Keep reload, back and quit keyboard shortcuts available without the menu bar.
- Add Home, Back, Reload, Graphics diagnostics and Quit to the optional menu.
- Show a connection-error message with a reload instruction when a page fails
  to load.
- Save and restore window geometry; prevent simultaneous instances from using
  the same browser profile.
- Handle supported Google sign-in/YouTube Music popup URLs in the application
  and open other HTTP(S) popup links in the external browser.
- Use a persistent Chromium profile for cookies and browser storage through
  supported Qt APIs, replacing the WebKit cookie preload hook.

### Media controls and artwork

- Add an application-owned MPRIS service for Linux desktop media controls.
- Publish track title, artist, album when available, duration, position and
  playback state independently of Chromium's system media controls.
- Support play, pause, play/pause, stop, next, previous, seeking, volume, raise
  and quit; reject SetPosition requests for stale track IDs.
- Disable Chromium's competing hardware-media-key integration to avoid duplicate
  media player entries.
- Prefer album artwork and request a 1200-pixel version when the Google image URL
  supports the recognized size parameters; retain the original as a fallback.
- Fall back to the video's maximum-resolution thumbnail, then its high-quality
  thumbnail, when artwork is absent or fails to download.
- Cache artwork without downscaling and expose the full-size local image through
  `mpris:artUrl`. Reject failed downloads and tiny placeholder images.
- Limit artwork download time and size, restrict image hosts, and trim the cache
  at startup.
- Prevent late artwork downloads or old page callbacks from overwriting the
  current track's metadata after a track change or navigation.

### Linux builds and fixes

- Add native Arch/CachyOS packaging as `yt-music-desktop`, avoiding a collision
  with the unrelated `youtube-music-desktop` package on AUR. The package uses
  system Qt dependencies and includes an application
  launcher and icon. This avoids embedding Chromium and Qt in the native package.
- Replace Deno build tasks with CMake and a common build entry point:
  `./build.sh arch`, `./build.sh appimage`, or `./build.sh all`.
  Plain `./build.sh` continues to select the Arch build.
- Package Qt WebEngine's helper process, resources, translations and desktop
  plugins in the AppImage.
- Fix the AppImage appearing on the taskbar without drawing a window by bundling
  the missing Wayland graphics integration plugins and their dependencies.
- Support native Wayland and X11 with the same Qt executable, replacing separate
  Deno Wayland and X11 compatibility editions.
- Remove WebKit-specific NVIDIA explicit-sync, compositing and shared-memory
  fallback overrides. The Qt rendering stack now selects its graphics path.
- Exclude an unused serial-GPS plugin from the AppImage to avoid a missing
  optional QtSerialPort dependency during packaging.
- Avoid the deployer's outdated stripping tool, which could not process modern
  RELR sections in the system Qt libraries.
- Replace completed AppImages atomically so a running mounted image is not
  overwritten in place; prevent concurrent builds of the same package format.
- Add bridge and MPRIS integration checks, including artwork fallback and Qt
  rendering-error detection. Normal build commands do not run these tests,
  install packages, or launch the application.
- Prepare a separate tagged-source AUR recipe and submission instructions.

### Migration and compatibility

- Requires Qt 6.8 or newer; Qt 6.11 or newer is recommended for the current NVIDIA
  graphics integration.
- WebKit cookies are not imported into Chromium. Existing WebKit data is left
  untouched, and users upgrading from the Deno version must sign in again.
- The Qt AppImage and native Arch package share the same application profile;
  close one before launching the other.
- An old per-user AppImage launcher or KDE menu exclusion can override/hide the
  installed launcher. Remove that stale override if upgrading from such a setup.
- The former Windows Deno build is removed. This release provides Linux AppImage
  and Arch package build workflows; a Qt Windows package is not provided.
- Hardware-accelerated rendering was observed on NVIDIA/Wayland. The tested Qt
  build reports software video decoding; GPU rendering does not imply hardware
  video decoding. Artwork quality remains limited by the available source.

[Unreleased]: https://github.com/TheDoctorTTV/yt-music-desktop/compare/v2.0.0-beta7...HEAD
[2.0.0-rc1]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-rc1
[2.0.0-beta7]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta7
[2.0.0-beta6]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta6
[2.0.0-beta5]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta5
[2.0.0-beta4]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta4
[2.0.0-beta3]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta3
[2.0.0-beta2]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta2
[2.0.0-beta1]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v2.0.0-beta1
[1.2.0]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v1.2
[1.1.0]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v1.1
[1.0.0]: https://github.com/TheDoctorTTV/yt-music-desktop/releases/tag/v1.0
