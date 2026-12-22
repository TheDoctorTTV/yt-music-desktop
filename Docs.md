# Docs

## How it works

Three windows (WebKitGTK on Linux, WebView2 on Windows):

```
 main    custom UI (ui/), the only window you see
   ▲ events: player-state, engine-status, log-line
   │ invoke(): commands.rs (pages, play, player controls, settings, sign-in, debug)
   ▼
 Rust ── api.rs + music.rs: internal API calls (HTTPS, engine's cookies) → pages, account
   │
 Rust ── Hub (app.rs) ─┬─► mpris.rs    Linux media controls + artwork cache
   │                   ├─► lyrics.rs   provider lookups (shown again in milestone 5)
   │                   └─► discord.rs  Discord IPC on its own thread
   │ every 500 ms: run js/player.js, read the result
   ▼
 engine  music.youtube.com, always hidden: cookies, playback
 signin  Google's sign-in page, only while you sign in (account.rs)
```

- **The YouTube pages never call into Rust.** Only the main window's local
  UI may (`capabilities/default.json`). The engine is only read and driven:
  the app runs scripts in it, and player controls are small scripts too.
- **Sign-in** opens Google's own page in the `signin` window with
  YouTube Music's sign-in link. When it redirects to `music.youtube.com`, the
  window closes and the engine reloads. All windows share one profile, so
  the engine gets the cookies. YouTube Music's interface is never shown.
- **API calls are made by Rust** (`api.rs`), not by the engine page:
  - At startup, alongside the engine, Rust downloads the music.youtube.com
    page and reads its `ytcfg` (API key, client name and version, client
    context, visitor ID, signed in or not). It reads only until the config
    is complete (about the first 100 KB) and then stops: signed in, the
    rest of the page is over 1 MB of YouTube's own copy of Home. This config is kept for 6 hours,
    and fetched again after sign-in or sign-out, or when YouTube refuses a
    request (HTTP 400/401/403, retried once).
  - Each request sends the engine web view's own cookies
    (`cookies_for_url`, read on a blocking thread) and, when signed in, the
    `SAPISIDHASH` header YouTube Music's page sends. So requests act as the
    signed-in account without going through the page. Only the plain
    `SAPISIDHASH <time>_<hash>` form is accepted from outside the page: the
    newer form with `_u` and the 1P/3P hashes is answered as signed out.
  - If the URL lookup returns no `SAPISID`, the whole cookie store is read
    instead (`cookies()`, filtered to cookies music.youtube.com would get).
  - YouTube's reply says whether it treated the request as signed in
    (`logged_in` in `responseContext`). The debug log shows it next to the
    config's value, and a warning (with the cookie names, never values)
    appears when sign-in cookies were sent but the answer is signed out.
  - Why not through the engine page: that page spends seconds starting
    YouTube Music's own app after it loads, and requests made inside it
    waited behind that (the debug log showed Home ready in the page after
    ~1.2 s but read out after ~4.6 s).
  - Signed in or not is known from the config first, then from the engine
    page once its `ytcfg` is filled in (`signInKnown` in `js/player.js`;
    before that `LOGGED_IN` reads as false). A change between two known
    values drops the config and the account and reloads Home or Explore.
- **Account:** the bottom of the sidebar shows Sign in, or once signed in
  your photo and name with a Sign out menu, from the `account/account_menu`
  API call (the one YouTube Music's own account menu makes).
- **Search** is the box in the header, at the top of every page as in
  YouTube Music (`/` or Ctrl+F jumps to it). While you type, suggestions
  come from `music/get_search_suggestions` (searches, then direct matches);
  arrow keys move through them and Enter or a click picks one. Results open
  in the view page, so Back returns to where you searched from: filter
  chips (All, Songs, Albums…), the top result with Play or Shuffle and a
  few of its songs, then the results. Unfiltered, YouTube sends one result
  per `itemSectionRenderer` with no shelf titles, so `music::search` gathers
  them into one list. A filtered search continues as you scroll
  (`search_more`: search continuations go to `search`, not `browse`).
  Choosing a filter replaces the page in the Back history.
- **Pages (Home, Explore, albums, playlists, artists)** come from the
  `browse` API call. Covers in shelves are always square, as in YouTube
  Music; video thumbnails are cropped to fit. Speed dial comes in YouTube's
  newer "view model" format (`musicGridCarouselShelfViewModel` with
  `lockupViewModel` tiles) and is drawn as YouTube Music does: pages of
  two rows that fill the width (up to 6 tiles a row, fewer in a narrow
  window), each page read row by row, the title on the picture, the arrows
  turning a page, plus its History button.
- **Wide screens:** pages keep to a centred column at most 1320 px wide,
  instead of stretching rows of covers across the window. `music.rs` turns YouTube's large JSON into small shapes
  (Page → Shelf → Item) for the UI; it's the only file that knows YouTube's
  JSON layout. Home loads more shelves as you scroll. The UI asks for Home
  first thing at startup, without waiting for the engine.
- **Player bar:** like/dislike (signed in), volume (the slider opens on
  hover; the speaker mutes), repeat (off/all/one), shuffle, and ⌃ for the
  Now playing view. Clicking the bar's empty space (or its cover) does what
  ⌃ does; buttons, links, the seek row and the volume slider keep their own
  clicks. Repeat, shuffle and like press YouTube Music's own
  buttons in the engine (`player::action`), and their state is read back
  from its store and like button by `js/player.js`.
- **Now playing view** (⌃, the cover, Esc closes): the cover large on the
  left and YouTube Music's tabs on the right. Clicking the big cover plays
  or pauses.
  - **Up next** is the engine's own queue. `js/player.js` reports a queue
    key (every video ID in order and which one plays); when it changes,
    `app.rs` reads the queue with `js/queue.js`, `music::queue` shapes it,
    and the UI gets a `queue` event (`get_queue` when it starts). Clicking a
    song or a chip presses that item in the engine, so its queue, shuffle
    and autoplay stay in charge.
  - **Related** is the browse page the queue names for the song
    (`MPTRt_…`), loaded once per song.
  - **Lyrics** and **Comments** come in the next steps.
- **Playing** (`js/play.js`, the one thing the UI still needs the engine
  page for) sends YouTube Music's own app a `yt-navigate` event
  with a watch endpoint, as its own links do, so the song starts in place
  without reloading the page. Clicking a cover or title opens its page; the
  Play button on hover plays it. Artist and album names, also in the player
  bar, open their pages. Back (or the mouse's back button, or Alt+Left)
  returns to the previous page.
- **Untrusted data:** everything from YouTube is drawn as text, never HTML.
  IDs are checked before they go back to the engine, and pictures only come
  from Google's image hosts (`player::allowed_image_url`).
- **Closing the main window quits**, hidden engine included.
- Settings (theme, sidebar side, Discord) are saved in `settings.json` in
  the app's config folder.
- The Settings page uses the SmartHome app's layout: a centred title and
  collapsible cards (Theme; General with the sidebar side and Discord Rich
  Presence). Cards slide open and shut and remember which are open; the
  Sidebar dropdown is the same themed dropdown. Reduced motion turns the
  animations off.

Code lives in `src-tauri/`: Rust in `src/`, the UI in `ui/`, scripts run in
the engine in `js/`. The plan for the rest of 2.0 is in PLAN-2.0.md.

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
media controls come from WebView2 itself, so `mpris.rs` is Linux only
(native SMTC is planned). Every window starts WebView2 with the same flags
(`desktop::WEBVIEW2_ARGS`): wry's defaults plus
`--autoplay-policy=no-user-gesture-required`, because the hidden engine never
gets a click and would otherwise refuse to start a song.

## Development

`./run-local.sh` builds what changed and starts a debug build. The output
also goes to `/tmp/ytmd-local.log`. Close any installed copy first; only one
copy runs at a time.

### Debug builds

```sh
./build-linux.sh --debug     # dist/YouTube-Music-Desktop-<version>-debug-x86_64.AppImage
./build-windows.sh --debug   # dist/YouTube-Music-Desktop-<version>-debug.exe
```

`--debug` turns on the Cargo feature `debug-page`. A debug build has:

- a **Debug page** in the sidebar: buttons to show or reload the hidden
  engine window, and the **Console** (live log, Copy all). There's no
  separate info panel: everything is in the log. The engine window is never
  destroyed: its close button only hides it again (playback and the API
  need it), so Show engine window always brings back the same, single
  window;
- full logging (`info!`/`debug!` in `log.rs`) to the terminal and the
  Console. Each line starts with seconds since the process started.

What the log records:

| Area | Lines |
|---|---|
| System (`diag.rs`, at startup) | App and Tauri version, web view version (WebKitGTK/WebView2), OS and kernel, CPU and threads, memory, each GPU with its driver, session type and desktop, the display variables `desktop.rs` set, executable or AppImage path, config/data/cache folders, locale |
| Startup | Settings loaded, main window created, engine window created, setup done, UI page loaded |
| Engine page | Load started/finished and how long it took; the page's own timing (DNS, connect, first byte, DOM ready, load), resource counts and sizes, the slowest downloads, whether `ytcfg` and the YouTube Music app are there; status changes with the reason; URL changes; slow or lost poll answers |
| Player | Track changes (ID, title, artist, length, album), play state changes, player actions from the UI, Play requests, each queue read (items, which plays, where autoplay starts, source, chips, Related found) |
| API (`api.rs`) | Config fetched: time, how much of the page was read, cookie count, client version, signed in, visitor ID; config dropped and why. Each request: body, then done with time for the config, reading cookies (count, SAPISID found), server, download and JSON parse, reply size, HTTP status, signed in per the config and per YouTube's answer; a warning when sign-in cookies were sent but YouTube answered signed out; refused requests with the start of YouTube's answer; parse results (shelves, chips, header; search filters, top result, results) and parse time |
| UI (`app.js` `dlog`, the `debug_log` command) | Script start, DOMContentLoaded, start-up done; Home/Explore requested, answer time and draw time; failed commands, script errors and unhandled rejections |
| Parser (`music.rs`) | Sections and items of a kind it doesn't know, with their keys, and shelves that ended up empty. Each raw `browse` and `search` reply is also saved to `<cache folder>/debug-replies/` (one file per page, replaced each time) to compare against |
| Other | Signed in or out and where that came from (API config or engine page), account loaded, settings saved, MPRIS, Discord, lyric lookups (not lyric text) |

Release builds have neither: they only print warnings, and the Debug page
isn't in them at all. CI builds release files only.

Shortcuts: Space plays/pauses, `/` or Ctrl+F searches, Ctrl+Q quits.

### Tests

```sh
cd src-tauri && cargo test                      # Discord IPC, lyric matching, music.rs parsing, api.rs config and signing, release picking
node tests/player.test.cjs                      # js/player.js
dbus-run-session -- python3 tests/integration.py src-tauri/target/debug/youtube-music-desktop
```

The integration test needs Python 3, gdbus, a display and network access. It
uses a temporary profile and private D-Bus session, and also checks that
WebKit doesn't register a second media player next to ours.

## UI conventions

- **Themes.** All colours come from `--bg`, `--deep`, `--accent`,
  `--accent2`, `--tile` (`ui/style.css`). Use only these in new elements.
  A theme card carries its own `data-theme`, so it draws in that theme.
- **Icons** are [Tabler Icons](https://github.com/tabler/tabler-icons)
  (outline, MIT, credited at the top of `ui/index.html` and next to `ICONS`
  in `ui/app.js`). Each is pasted as its inner `<path>`s, without Tabler's own
  attributes or the empty first path; size, colour and stroke come from
  `style.css` (stroke width 2, round caps and joins). To add one, copy the
  paths from `icons/outline/<name>.svg` in that repo into `ICONS`, then use
  `<span data-icon="name">`.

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

*Not shown in 2.0 milestone 1: lyrics move to the side panel in milestone 5.*
The lookups below are unchanged. In the Lyrics tab, pick a source: Auto (default), LRCLIB, SimpMusic, KuGou,
Lyrics.ovh, Genius, or YouTube Music. Timestamps come from LRCLIB, SimpMusic,
or KuGou and are only used if at least 60% of lines match. Click a timed line
to seek. The sync animation can be turned off in the panel.

Lookups send track info to the chosen services; no account cookies are sent.
Code: `js/lyrics.js` (panel) and `src/lyrics.rs` (providers).

### Discord Rich Presence

Off by default. Turn it on in Settings → General → Discord Rich Presence. Needs the
Discord desktop client running (also the Flatpak or Snap one on Linux);
talks over local IPC.

For the play/pause badges, upload `icons/yt-music-playing.png` and
`icons/yt-music-paused.png` to your Discord app's Rich Presence → Art Assets with
keys `yt-music-playing` and `yt-music-paused`. Fallback art uses key
`yt-music-discord-rpc`. Icons are from [Tabler Icons](https://tabler.io/icons) (MIT).

## Profile

Linux: `~/.local/share/net.thedoctorttv.ytmusicdesktop/`. Windows:
`%LOCALAPPDATA%\net.thedoctorttv.ytmusicdesktop\`. The window size and
position are saved there too (the engine and sign-in windows are left out
of that). Settings are in `~/.config/net.thedoctorttv.ytmusicdesktop/settings.json`
(Windows: `%APPDATA%\net.thedoctorttv.ytmusicdesktop\`). The AppImage, Arch package and dev build share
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

**Release notes in the app:** About's Release notes button opens a dialog
(the SmartHome app's, with its grow-from-the-button animation) instead of
the browser. `releases.rs` asks GitHub's API for the releases and picks the
running version's (or the newest, for a local build without one); the
release's Markdown is drawn by `renderNotes` in `app.js`, escaped first so
it can't become HTML. Links in it and View on GitHub open in the browser.
The notes are fetched once per run.
