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
   │                   ├─► lyrics.rs   LRCLIB, LastWave, YouTube Music → Lyrics tab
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
  YouTube Music's sign-in link. The `sign_in` command is async: a
  synchronous Tauri command runs on the main thread, and creating a window
  there deadlocks WebView2 on Windows (the window stayed blank and the app
  stopped responding, issue #6). Any command that opens a window must be
  async. When it redirects to `music.youtube.com`, the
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
  turning a page. Its History button isn't drawn: History is a sidebar page.
- **Library** (sidebar, under History) is `FEmusic_library_landing`: your
  playlists, Liked Music, albums, artists and profiles, as one grid. Its
  chips (Playlists, Songs, Albums, Artists, Profiles, Podcasts) each open
  their own page (`FEmusic_liked_playlists`, `FEmusic_liked_videos`…): they
  sit beside the sort button in a `musicSideAlignedItemRenderer` and run a
  `commandExecutorCommand`, whose first `browseEndpoint` is the target
  (`music::chip_target`). Clicking the chosen chip again goes back to the
  landing page; YouTube's icon-only "Clear filters" chip is left out. Sort
  by (Recently played, A to Z…) is `music::sort_menu`: each choice has a
  `browseSectionListReloadEndpoint` continuation that, loaded through
  browse, is the same page sorted that way. Lists are drawn as one column.
  Signed out, it shows a Sign in button. Downloads aren't there.
- **History** (sidebar, under Explore) is the `browse` page `FEmusic_history`:
  what you played, a shelf per day, drawn as one column of songs. It needs
  an account, so signed out it shows a Sign in button instead of asking.
- **Wide screens:** pages keep to a centred column at most 1320 px wide,
  instead of stretching rows of covers across the window. `music.rs` turns YouTube's large JSON into small shapes
  (Page → Shelf → Item) for the UI; it's the only file that knows YouTube's
  JSON layout. Home loads more shelves as you scroll. The UI asks for Home
  first thing at startup, without waiting for the engine.
- **Player bar:** like/dislike (signed in), volume (the slider opens on
  hover; the speaker mutes and shows the level: muted, one wave below
  half, two waves from half up, updating while you drag; it's remembered,
  see below), repeat (off/all/one), shuffle, and ⌃ for the
  Now playing view. Clicking the bar's empty space (or its cover) does what
  ⌃ does; buttons, links, the seek row and the volume slider keep their own
  clicks. Repeat, shuffle and like press YouTube Music's own
  buttons in the engine (`player::action`), and their state is read back
  from its store and like button by `js/player.js`. ✕ closes the player:
  it sends YouTube Music's own `dismissQueueCommand` (as the `yt-action`
  event its app handles, named `yt-dismiss-queue-command` in its script),
  which empties the queue and stops, then pauses as a fallback. YouTube
  Music keeps the song itself in its player (and on its server: the next
  YouTube Music session shows it), so `Hub::dismiss` hides it: until another
  song plays, or this one plays again, every snapshot goes out as "nothing
  playing" to the UI, MPRIS, lyrics and Discord (volume, repeat, shuffle and
  sign-in stay).
- **Now playing view** (⌃, the cover, Esc closes): the cover large on the
  left and YouTube Music's tabs on the right. Clicking the big cover plays
  or pauses: it settles back a little while paused, and a play or pause
  sign pops up in its middle and fades.
- **Play/pause reacts at once.** The engine reports its state every 500 ms,
  so the button used to change up to half a second after a click. A click
  (the button, Space, the big cover, the current Up next row: `togglePlay`)
  now changes it straight away; engine reports still showing the old state
  are ignored for up to 1.5 s, until the new one arrives. Play and pause
  press YouTube Music's own play/pause button (`#play-pause-button` in its
  hidden player bar; `player::TOGGLE_JS`, also used by MPRIS). After a start
  the engine has the last song back without its stream: `video.play()`
  "played" it at 0:00 with no sound and the player's `playVideo()` did
  nothing, but the button loads and starts it. YouTube's player and the
  `<video>` tag are only fallbacks.
- **Loading ring.** While a song is on its way, a ring turns around the play
  button, and on the big cover a frosted dark disc (like the play/pause
  sign) appears with a white arc turning and growing inside it: when `js/player.js` reports
  `buffering` (meant to play, `readyState` below 3, or YouTube's player
  state 3), or after next/previous/play until the song is playing and its
  time moves (10 s at most). It appears after 250 ms, so quick starts
  don't flash it.
- **Faster after a click.** The engine is polled every 500 ms, and every
  150 ms for 3 seconds after a player action, a Play or a song change
  (`Hub::hurry`), so a new song and its start show up sooner. A poll still
  waits for the last one's answer (the page is busy for about half a second
  while it loads a song). Next also shows the next song from the queue in
  the player bar straight away (`showUpcoming`), before the engine has
  loaded it; the engine's own report replaces it, or after 4 s without one
  the bar goes back to what's really playing.
- **Where a song's start time goes:** about 0.5–1 s from Next to the
  engine having the new song (YouTube Music fetches it), then the audio
  stream itself. That part is YouTube's and the web view's media pipeline;
  audio-only streams are the smallest there are.
- **A skipped-to song starts** (`Hub::keep_playing`). The engine sometimes
  leaves the song that next/previous lands on paused at 0:00, mostly just
  after a start, while the first song was still loading. When the song
  changes right after next/previous, or while music was playing, and the
  new one is still paused at 0:00 after 1.5 s, play is pressed once
  (logged as "Autoplay: …").
  - **Up next** is the engine's own queue. `js/player.js` reports a queue
    key (every video ID in order and which one plays); when it changes,
    `app.rs` reads the queue with `js/queue.js`, `music::queue` shapes it,
    and the UI gets a `queue` event (`get_queue` when it starts). Clicking a
    song or a chip presses that item in the engine, so its queue, shuffle
    and autoplay stay in charge.
  - **Related** is the browse page the queue names for the song
    (`MPTRt_…`), loaded once per song.
  - **Lyrics**: see Features → Lyrics.
  - **Comments** come from the API, not the engine page. The song's `next`
    reply has a Comments tab with a token; `next` with that token gives the
    count, Top/Newest (each a token too) and 20 comments, in YouTube's
    "view model" format: each thread names keys, and the text, author,
    counts and heart are entities in `frameworkUpdates` (`music::comments`).
    More load as you scroll; a comment's replies load when you open them.
    Avatars only come from Google's image hosts; text is drawn as text.
    Loaded once per song.
- **Playing** (`js/play.js`, the one thing the UI still needs the engine
  page for) sends YouTube Music's own app a `yt-navigate` event
  with a watch endpoint, as its own links do, so the song starts in place
  without reloading the page. Clicking a cover or title opens its page; the
  Play button on hover plays it. Albums and playlists also have Shuffle
  next to Play: the "Shuffle play" item from the page's own ⋮ menu (found
  by its `MUSIC_SHUFFLE` icon), or what the page's shuffle button does (its
  command is in the reply's entity updates). Without either, the same
  playlist with YouTube Music's shuffle params: `wAEB8gECGAE%3D` for the
  playlists YouTube makes (IDs starting with `RD`), `wAEB8gECKAE%3D` for all
  others. The wrong one gets an empty queue for an `RD` playlist. If nothing
  starts within 10 s of a play request, the log has a warning with what was
  asked for (`Hub::check_play`). The playing song's row is marked with the class
  `playing` (not `now`: that's the Now playing view's, and its grid layout
  would apply to the row). Artist and album names, also in the player
  bar, open their pages. Back (or the mouse's back button, or Alt+Left)
  returns to the previous page.
- **Audio only** (`Hub::keep_audio_only`, from what `js/player.js` reports).
  No video is ever shown, so none should be fetched or decoded. YouTube
  Music's own settings are put back whenever a snapshot shows otherwise
  (at most every 3 seconds each):
  - its store's audio-only flag (`SET_AUDIO_ONLY`): songs are then asked
    for with `audio_only=1`, as YouTube Music does for plain songs;
  - Song mode (`SET_PLAYBACK_CONTENT_MODE` → `ATV_PREFERRED`): playing a
    music video switches it to Video; this switches it back, so the song
    version plays, but only when there is one (`hasSongVersion`: its queue
    entry is a wrapper holding both). For a video-only upload the switch
    found nothing to play and stalled the start of the song for seconds;
  - the lowest quality ("tiny", `setPlaybackQualityRange`) for a video
    that plays anyway (one with no song version).
- **Ads** are played, not blocked. YouTube's player marks itself
  `ad-showing` during one: the player bar shows "Ad", seeking and skipping
  are disabled (and refused by `player_command`), the quality is left alone
  and synced lyrics hold still. The desktop media controls aren't blocked.
- **Skip ad** is in the player bar only while YouTube shows its own Skip
  button, and presses that one:

  ```
  js/skip-ad.js look()     every snapshot: is YouTube's button usable? ─► adSkip ─► Skip ad
  Skip ad ─► Hub::skip_ad ─► js/skip-ad.js target(): where is it now?
                                 └─► src/click.rs: a mouse click there
  ```

  - It's a click from the web view, not `element.click()`: YouTube's button is
    reported to ignore clicks made by scripts (`isTrusted` is false).
  - Linux: GTK drops mouse events for a window that isn't on screen, so
    `click.rs` emits the web view's own signals (`button-press-event`…).
    The hidden page is also 0x0, so nothing in it can be pointed at:
    `size_page` makes it 1200x800 while an ad plays, still hidden.
    Windows: `Input.dispatchMouseEvent` of WebView2's DevTools protocol.
  - `target()` only answers when the button is the topmost thing at that
    spot. Otherwise nothing is clicked, as it could open the ad.
  - The log's `Ad:` lines (every build) say when an ad starts and ends, what
    in the page is called "skip", what was clicked, what the page received
    and whether the ad went away.
- **Right-click menu.** The browser's own menu (Back, Reload, Open image in
  new window, Copy image address, Inspect…) never opens, and browser
  shortcuts (reload, print, save, find, zoom, view source) do nothing. The
  web inspector exists only in development builds (cargo's debug profile,
  `cargo run`; `.devtools(cfg!(debug_assertions))`), opened with
  Ctrl+Shift+I. Right-clicking a song, album, playlist, artist, search
  suggestion, the top result or a page's header opens its menu as YouTube
  Music has it (`music::menu`, from each item's `menuRenderer` or a Speed
  dial tile's `menuPopupRenderer`), keeping only what the app can do:
  - play: Shuffle play, Start mix; open: Go to artist/album/podcast, View
    song credits; Copy link (instead of Share: the item's
    music.youtube.com address);
  - done by YouTube Music's own app in the engine, as its menu does
    (`commands::menu_action` → `player::service`, the `yt-service-request`
    action): Play next, Add to queue, Save to library, Add to liked songs,
    Not interested, Remove from history, Pin to Speed dial, Subscribe. Only
    those endpoint kinds (`music::SERVICE_ENDPOINTS`) are accepted, as one
    object, without YouTube's tracking data.
  - Left out: Download, Save to playlist, Edit/Delete playlist, Report.
  A message confirms each one; Not interested and Remove from history take
  the item off the page.
- **Cover art** (player bar and Now playing): `js/player.js` lists every
  picture it finds, best first: YouTube Music's artwork, the player bar's
  image, then guesses from the video ID (`maxresdefault`, which many
  videos don't have, then `hqdefault`). The UI uses the first one that
  actually loads (`resolveArtwork`); a failed one, or YouTube's 120×90 grey
  placeholder, is skipped. Each address is only tried once per run.
- **Pictures** only come from Google's image hosts (`player::allowed_image_url`):
  i.ytimg.com, *.googleusercontent.com, *.ggpht.com, YouTube Music's own
  mix covers, and `www.gstatic.com/music/…` (the seasonal Recap playlists).
- **Loading more** stops at the end of a list: YouTube sometimes ends one
  with a placeholder token (`CONTENT_RELOAD_CONTINUATION_TOKEN_DEFAULT`) that
  it then refuses, so all-caps placeholder tokens are ignored
  (`music::real_token`), and a refused continuation stops loading more on
  that page instead of retrying.
- **Untrusted data:** everything from YouTube is drawn as text, never HTML.
  IDs are checked before they go back to the engine, and pictures only come
  from Google's image hosts (`player::allowed_image_url`).
- **Closing the main window quits**, hidden engine included.
- **Window size** is remembered in logical pixels (`window_size.rs`,
  `window-size.json` in the config folder), saved when the window closes or
  the app quits, and not while maximized, minimized or fullscreen. The
  window-state plugin only restores position, maximized and fullscreen: it
  keeps the size in physical pixels and restores it before the window is on
  a monitor, when Wayland reports scale 1, so on a scaled screen (KDE at
  150 %, GTK scale 2) the window came back twice as big, larger than a 4K
  monitor.
- **Accessibility** (a Settings card): Reduce motion (above), and **Reduce
  transparency**: no blur anywhere and solid panels instead of frosted
  see-through ones (the header, search suggestions, menus, the player's
  signs, dialogs' backdrop), `body.reduce-transparency` in `style.css`.
  It's for comfort and looks: measured on the Debug page, it doesn't lower
  video memory.
- Settings (theme, sidebar side, Discord, volume, update channel and a
  skipped update, Reduce motion, Reduce transparency and which plugins are
  on) are saved in
  `settings.json` in the app's config folder.
- **Volume is kept** (`Hub::keep_volume`): only the user changes it, with the
  slider, the speaker button or another program's media controls (MPRIS).
  YouTube Music starts every song, and every app start, at 100%, and its
  player sets its own volume again now and then (lowered for loud songs). So
  whenever the engine has another volume, the chosen one is put back, at the
  next poll and at most every 0.6 s. This also undoes changes to the app's
  stream in the system's mixer: the web view reports those and YouTube's the
  same way. Values are compared by cube root, because PipeWire rounds them.
  Snapshots in the 1.2 s after a new choice are ignored, so an old one can't
  undo it. The volume is saved once it has stayed put for 1.5 s; the Settings
  page can't overwrite it with an old copy.
- The volume is set through YouTube's player (`setVolume`, so its own setting
  follows) and then on the video. `unMute` is only called when the player is
  muted, and before `setVolume`: it raises YouTube's volume to at least 5%,
  which the player would apply to the video later in the song. `setVolume`
  takes whole percentages, so a volume under 1% is sent as 1 there (the video
  gets the exact value).
- **The volume slider is curved** (`toVolume` and `toPosition` in `app.js`):
  volume = position³, as in PipeWire's mixer, because hearing isn't linear.
  The slider is 110 px wide; 0–5% volume gets about 40 of them instead of 5.
  Only the slider and the speaker icon use positions: settings, commands and
  MPRIS keep the real volume.
- The Settings page uses the SmartHome app's layout: a centred title and
  collapsible cards (Theme; General with the sidebar side, Discord Rich
  Presence and Pre-release updates; Accessibility). A switch's explanation is a tooltip
  (`data-tip` on its label, drawn by `style.css`). Cards slide open and shut
  and remember which are open; the Sidebar dropdown is the same themed dropdown. Reduced motion turns the
  animations off.

Code lives in `src-tauri/`: Rust in `src/`, the UI in `ui/`, scripts run in
the engine in `js/`. The plan for the rest of 2.0 is in PLAN-2.0.md.

## Building

Releases are built by GitHub Actions (see Releases). To build one yourself,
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

### Arch package

The `arch` job in `release.yml` builds it in an Arch container with
`packaging/arch/PKGBUILD`, linked against Arch's own WebKitGTK.
The `-` in a version is dropped for pacman (`2.0.0-beta3` → `2.0.0beta3`),
which sorts before `2.0.0`. The first two betas used `2.0.0_beta1`, which
pacman sorts *after* `2.0.0`, so they need one update by hand.

The package is named `yt-music-desktop` because `youtube-music-desktop` is an
unrelated AUR package. The executable is still `youtube-music-desktop`. The
app isn't on the AUR: it has its own pacman repository (see Releases).

### .deb and .rpm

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

### Windows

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
controls are `smtc.rs` (see Features). Every window starts WebView2 with the
same flags (`desktop::WEBVIEW2_ARGS`): wry's defaults, plus
`HardwareMediaKeyHandling` and `MediaSessionService` switched off so WebView2
doesn't add a media controls entry of its own for the hidden engine, plus
`--autoplay-policy=no-user-gesture-required`, because the hidden engine never
gets a click and would otherwise refuse to start a song.

## Development

In `src-tauri/`:

```sh
cargo run --features debug-page   # builds what changed, then starts a debug build
```

Close any installed copy first; only one copy runs at a time.

### The log (every build)

Release builds keep a log too, for technical users and AI helpers to follow
what the app does. It stays in memory (the last 2000 lines) and is printed
live on the terminal (stderr), so it's seen by starting the app from one;
it's never written to a file and isn't shown anywhere in the interface.
On Windows the exe is a GUI program, which Windows doesn't connect to the
terminal that started it, so at start-up it attaches to that terminal
(`desktop::attach_parent_console`): started from Command Prompt or
PowerShell, the log appears there (press Enter after the app closes to get
the prompt back); started with a double click, nothing changes; with the
output redirected (`2> log.txt`) it goes to the file. Debug builds can also
save to a file (the Debug page).

It has only the essential lines (`note!` and `warn!` in `log.rs`): the app
and system (version, OS, web view, GPU, display), the engine's state and page
loads, signed in or out (never who), each play request (and a warning if
nothing starts), each song and play/pause, ads and Skip ad, lyrics
sources, update checks, settings changes, plugins (how many, which are
on, why one can't be used, what their page scripts log), and every problem, including the
UI's own warnings. Debug builds add everything else (`info!`, `debug!`).

**Redaction** (`log::redact`, on every line before it's printed or saved):
cookies and the sign-in header (`SAPISIDHASH`) in every build; in release
builds also long tokens (continuation, feedback, visitor IDs) as `[token]`,
email addresses as `[email]`, and the home folder's path as `~`. The account
name is only logged in debug builds.

### Debug builds

`cargo run --features debug-page` starts one. For an optimised one, add `--features debug-page`
to either `cargo tauri build` command under Building; it lands in the same
place as the release build. The Cargo feature `debug-page` gives it:

- a **Debug page** in the sidebar: buttons to show or reload the hidden
  engine window, and the **Console** (live log, Copy all). There's no
  separate info panel: everything is in the log. The engine window is never
  destroyed: its close button only hides it again (playback and the API
  need it), so Show engine window always brings back the same, single
  window;
- full logging (`info!`/`debug!` in `log.rs`) to the terminal and the
  Console. Each line starts with seconds since the process started.
- **Performance** (`perf.rs`, Linux): every 5 s the app and every process
  under it (each window's `WebKitWebProcess`, `WebKitNetworkProcess`) are
  sampled: CPU (% of one core), memory (RSS), threads, disk reads and
  writes (KB/s, from `/proc/<pid>/io`), and video memory. Video memory
  comes from the DRM `fdinfo` keys (AMD, Intel, open drivers) or, for
  NVIDIA, from `nvidia-smi`'s process table; the GPU's own use and memory
  (all apps) from `nvidia-smi` or AMD's sysfs. The Debug page shows it live
  (tiles and a table per process), and every 30 s a `Perf:` line goes to the
  log with the totals and each process. Release builds don't sample.
- **Save the log to a file** (Debug page, remembered in settings.json as
  `saveLog`): every line also goes to
  `~/.cache/net.thedoctorttv.ytmusicdesktop/logs/ytmd-<date>_<time>.log`
  (the time is UTC), one file per run; the lines from before it was switched
  on are written first, and the last 10 files are kept. **Open log folder**
  opens that folder. The cache folder rather than the repository: it works
  the same for any debug build wherever it runs, and the log has account
  tokens in it, which must never end up in git.

What the log records:

| Area | Lines |
|---|---|
| System (`diag.rs`, at startup) | App and Tauri version, web view version (WebKitGTK/WebView2), OS and kernel, CPU and threads, memory, each GPU with its driver, session type and desktop, the display variables `desktop.rs` set, executable path, config/data/cache folders, locale |
| Startup | Settings loaded, main window created, engine window created, setup done, UI page loaded |
| Engine page | Load started/finished and how long it took; the page's own timing (DNS, connect, first byte, DOM ready, load), resource counts and sizes, the slowest downloads, whether `ytcfg` and the YouTube Music app are there; status changes with the reason; URL changes; slow or lost poll answers |
| Player | Track changes (ID, title, artist, length, album), play state changes, player actions from the UI, volume changes and who made them (below), Play requests, each queue read (items, which plays, where autoplay starts, source, chips, Related found) |
| API (`api.rs`) | Config fetched: time, how much of the page was read, cookie count, client version, signed in, visitor ID; config dropped and why. Each request: body, then done with time for the config, reading cookies (count, SAPISID found), server, download and JSON parse, reply size, HTTP status, signed in per the config and per YouTube's answer; a warning when sign-in cookies were sent but YouTube answered signed out; refused requests with the start of YouTube's answer; parse results (shelves, chips, header; search filters, top result, results) and parse time |
| UI (`app.js` `dlog`, the `debug_log` command) | Script start, DOMContentLoaded, start-up done; Home/Explore requested, answer time and draw time; failed commands, script errors and unhandled rejections |
| Parser (`music.rs`) | Comments (count, sorts, comments, more), sections and items of a kind it doesn't know, with their keys, and shelves that ended up empty. Each raw `browse`, `search` and comments reply is also saved to `<cache folder>/debug-replies/` (one file per page, replaced each time) to compare against |
| Performance (`perf.rs`) | Every 30 s: CPU, memory, video memory, disk read/write and threads, in total and per process (app, WebKitWebProcess, WebKitNetworkProcess); GPU busy and memory; free system memory |
| Other | Signed in or out and where that came from (API config or engine page), account loaded, settings saved, MPRIS, Discord, lyric lookups: each source's result, score and the choice (not lyric text) |

**Who changed the volume** (`js/volume-log.js`, debug builds only, run in the
engine before YouTube Music's scripts): it wraps the `volume` and `muted`
setters, which any script in the page has to use. Each change is a
`Volume trace:` line with the old and new value, the place in the song, the
volume YouTube's player reports, and who made it:

- `by the app`: the slider, the speaker button, `Hub::keep_volume`, or
  another program through MPRIS (an `MPRIS:` line comes first)
- `by the page: …`: YouTube Music's own code, with the calling functions
- `by no script: from outside the page (system audio)`: the web view took
  over a change made to its stream by PipeWire/PulseAudio or a mixer

On Linux an `Audio stream` line (`diag::audio_streams`, from `pactl`) follows
each change from outside and each play state change. A new stream number
means the web view opened a new stream, which starts at the volume the audio
system remembers for the app; the same number with another volume means
something changed it while it played.

`Volume: putting back` marks when `keep_volume` undoes a change. Muting and
unmuting within 50 ms isn't logged: YouTube's player does it all the time.

Release builds have neither the Debug page nor the detailed log: they keep
only the essential, redacted log (see "The log" above). CI builds release
files only.

Shortcuts: Space plays/pauses, `/` or Ctrl+F searches, Ctrl+Q quits.

### Tests

```sh
cd src-tauri && cargo test                      # Discord IPC, lyric parsing and choosing, music.rs parsing, api.rs config and signing, update versions and channels, window size, volume, plugins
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
  The app's own `data-theme` is on `<html>`, with `data-side` (the sidebar
  side). At startup `app.rs` passes the saved values to the page before it's
  parsed, and a script in `index.html`'s `<head>` sets them, so the first
  frame is already right. The window's
  background uses the theme's `--deep`, from `THEMES` in `settings.rs`: keep
  the two in step.
- **Icons** are [Tabler Icons](https://github.com/tabler/tabler-icons)
  (outline, MIT, credited at the top of `ui/index.html` and next to `ICONS`
  in `ui/app.js`). Each is pasted as its inner `<path>`s, without Tabler's own
  attributes or the empty first path; size, colour and stroke come from
  `style.css` (stroke width 2, round caps and joins). To add one, copy the
  paths from `icons/outline/<name>.svg` in that repo into `ICONS`, then use
  `<span data-icon="name">`.

- **Animations** are short (about 0.2–0.4 s) and use the same easing
  (`cubic-bezier(.2,.9,.25,1)`, and a springy one for presses and icons
  growing in). With **Reduce motion** (Settings → Accessibility, or the
  system's preference) they become plain fades: `motion()` in `app.js`
  keeps only an animation's opacity (one that doesn't fade isn't run),
  icons still cross-fade without growing or turning, dialogs and the Now
  playing view fade in and out, and `body.reduce-motion` in `style.css`
  lets only opacity and colours transition. Spinners keep turning, slowly. In the player
  bar: buttons dip when pressed and spring back; play/pause and repeat's
  icons cross-fade and turn (`swapIcon`); like and dislike fill in and pop;
  repeat's arrows turn once around per step; shuffle's arrows cross over;
  prev/next nudge the way they go; the speaker's waves and ✕ grow and fade
  with the volume (one `volume-levels` icon, `data-level`); ⌃ turns over
  into ⌄; ✕ turns as it closes the player; a new song's title and cover
  slide in. Elsewhere: chips pop when clicked, Refresh's arrows spin while
  the page loads, the search box widens a little while you type and its
  suggestions drop in, and the right-click menu grows from the pointer.
  An endless animation (a spinner) only runs while it's shown: one left
  running at opacity 0 kept the main web view redrawing all the time
  (about 10% CPU and hundreds of MB of video memory, per the Debug page's
  Performance numbers).

## Linux display and GPU rendering

**The hidden engine draws without the GPU** (`app.rs`, WebKitGTK's
`HardwareAccelerationPolicy::Never` on the engine's web view, through the
`webkit2gtk` crate Tauri already uses). It's never seen and plays audio
only, so it needn't keep textures and GPU buffers; with both web views
accelerated the app used over 500 MB of video memory. The main window keeps
the GPU for its animations. On Windows, WebView2's GPU setting is shared by
both windows, so it's unchanged there.

**Process names:** in nvtop or a task manager, the web views show up as
`WebKitWebProcess` (and `WebKitNetworkProcess`), not as the app. Those are
WebKitGTK's own helper programs, started by WebKit under fixed names; the
app can't rename them. The app's own process is `youtube-music-desktop`.

`main.rs` sets these before GTK starts (for the two `WEBKIT_` ones, a value
you set yourself is kept):

- `GDK_BACKEND`: Wayland on a Wayland session, X11 otherwise.
- `WEBKIT_DISABLE_DMABUF_RENDERER=0`: keeps GPU rendering on.
- `WEBKIT_FORCE_DMABUF_RENDERER=1`: Debian's WebKitGTK
  switches NVIDIA to slow shared-memory rendering; this opts out.

Links opened from the app go through `xdg-open` with these three removed, so
the browser doesn't inherit them.

## Features

### Media controls (MPRIS, Linux)

Registers `org.mpris.MediaPlayer2.ytmusicdesktop`: metadata, play/pause,
stop, next/previous, seek, volume, raise and quit. Artwork prefers album art
at 1200px, then the video thumbnail, and is cached as PNG (newest 128 files)
in `~/.cache/net.thedoctorttv.ytmusicdesktop/artwork/`. The page bridge is
`js/player.js`; it may break when YouTube changes its page.

### Media controls (SMTC, Windows)

`smtc.rs` does on Windows what `mpris.rs` does on Linux, through the
`souvlaki` crate (SystemMediaTransportControls for the main window's HWND,
set up on the window's own thread). The media overlay, lock screen and
media keys show the title, artist, album, cover (the first picture that
isn't the `maxresdefault` guess) and play state with the position, sent on
changes, on jumps and every 5 s while playing. Play, pause, toggle, stop,
next, previous and seeking run the same engine scripts as the app's own
buttons; seeking and skipping wait out an ad; Raise brings the window
forward. WebView2's own entry for the hidden engine is switched off (see
Windows above).

### Lyrics

The Now playing view's Lyrics tab. There's no source to choose: small text
under the tabs names where the lyrics came from (the name links to the
provider's site; LastWave asks for that credit).

**Sources**, all free for other apps to use:

| Source | Gives | How it's asked |
|---|---|---|
| [LRCLIB](https://lrclib.net) | synced (LRC), some word-level | `/api/get` by title, artist and length; `/api/search` when there's no exact match |
| [LastWave Lyrics](https://clashgram.org) | synced, line or word | `/v1/lyrics` by title, artist and length |
| YouTube Music | plain text (from LyricFind) | the song's Lyrics tab (`next` → `MPLYt_…` → `browse`), through `api.rs` |

Both outside services ask apps to identify themselves: requests send
`YouTube Music Desktop/<version> (<repo URL>)` as the User-Agent.

Not used: SimpMusic (its API answers "only available to SimpMusic clients"),
Genius (lyrics only by reading its web pages, which its terms don't allow),
KuGou (private endpoints of a commercial service), Lyrics.ovh (plain text
taken from other sites; its API docs are gone), Musixmatch (full lyrics need
a paid license), and bundles of those (Lrcmux, Lyrica).

**Choosing** (`lyrics.rs`): all three are asked at once (10 s each at most),
then each synced candidate is scored:

- length: more than 15 s off the song, or a timestamp past its end, is
  another version and is out; closer scores higher;
- synced over plain, word-synced a little more;
- title and artist matching the song;
- agreement with the other sources: lines in common, in order (longest
  common subsequence), with YouTube Music's text as a reference when it's
  there. A candidate that agrees with none of the others is out.

The best of LRCLIB and LastWave is shown; YouTube Music only when neither
has the song; otherwise "No lyrics available". A leading credit line some
sources add ("Song (Radio Edit) - Artist") is dropped. Comparing a few
dozen lines takes no noticeable time; the wait is the network.

**When:** only while the Lyrics tab is open, once the song's length is known
(or two seconds in). Results are kept for the last 40 songs. The title and
artist come from the same player data as the video ID, so they never
describe the previous song; upload labels and a repeated artist credit are
stripped from the title first.

**Showing:** synced lyrics light up line by line and keep the current line
in the middle (scrolling yourself pauses that for 3 seconds); clicking a
line seeks there. The position comes every 500 ms and is counted on from
the clock in between, so the highlight moves on time. Plain lyrics are
selectable text.

Lookups send the song's title, artist and length to LRCLIB and LastWave; no
account cookies go to them. Code: `src/lyrics.rs`; the tab is in `ui/app.js`.

### Plugins

A plugin is a folder with a `plugin.json` and a `style.css`, a `page.js` or
both. Installing and writing them is explained in the wiki's Plugins page
([wiki/Plugins.md](wiki/Plugins.md)), which the **Plugin wiki** button on the
app's Plugins page opens on GitHub.

```
plugins/<id>/ ─► plugins.rs ─┬─ style.css ─► main window, after ui/style.css
                             └─ page.js ───► engine, before YouTube Music's scripts
```

- **The Plugins page** (sidebar, above Settings) lists them with their
  switches. The warning at its top is always there, because the app can limit
  plugins but not check them. Switching on a page script asks as well.
- **Settings:** `plugins` in settings.json lists the ones that are on, and
  `pageScripts` those whose page script was allowed. Only `set_plugin` adds to
  them. A plugin that gains a `page.js` later is off until that's allowed, and
  one whose folder is deleted is taken off both lists.
- **CSS** is passed to the page before it's parsed, as the theme is, so it's
  there from the first frame. Later changes go through `renderPlugins` in
  `app.js`; both use `setPluginCss` in `index.html`. The folder is read again
  whenever the Plugins page opens or gets the focus.
- **CSS can't run code**, but it could load a picture from any website and so
  report what's on screen. The `Content-Security-Policy` in `index.html`
  prevents that: style sheets, fonts and pictures only come from the app
  itself, `data:` addresses, and for pictures the hosts the app already uses.
  A new picture host has to be added there as well as in
  `player::allowed_image_url`.
- **Page scripts** are initialization scripts of the engine window, one per
  plugin, so a syntax error in one doesn't stop the others. They can only be
  added when the window is created, so a change needs a restart (the page
  says so).
- **Where they run:** each one first checks that it's in the top frame of
  `https://music.youtube.com`. The engine also opens Google's sign-out page,
  where none may run. The sign-in window never gets them.
- **What they can do:** anything the signed-in user can on YouTube Music, so
  there's a warning first. They can't call the app, like the rest of that page
  (`capabilities/default.json`).
- **Their log:** `js/plugins.js` runs them and collects what they `log`, their
  errors, and whether they started. `js/player.js` passes that on with each
  snapshot, at most 50 lines a time.
- `--safe-mode` starts the app without any plugin.
- There's no API over the network, so other programs and websites can't
  control the app through plugins.

**Trying them out:** `test-plugins/` in the repository is ignored by git, for
local test plugins. Link them into the plugins folder, so edits show up there:

```sh
ln -s "$PWD"/test-plugins/* ~/.config/net.thedoctorttv.ytmusicdesktop/plugins/
```

### The wiki

The pages are kept in `wiki/` and copied to the GitHub wiki, which is a
separate git repository (`yt-music-desktop.wiki.git`). `Home.md` is its front
page, `_Sidebar.md` the menu, and every other file a page named after it.
Links between pages leave out `.md`.

Edit them in `wiki/`, not on GitHub, then publish:

```sh
wiki/publish.sh "Updated plugin pages"   # the message is optional
```

It makes the wiki an exact copy of the folder (a page deleted here goes there
too), shows what changes and asks before pushing. If someone edited the wiki
on GitHub, it shows those edits first, because publishing would replace them.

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
(Windows: `%APPDATA%\net.thedoctorttv.ytmusicdesktop\`), with the `plugins` folder beside it. The installed app and the dev build share
it. The 1.x (Qt/Chromium) profile isn't carried over: sign in again.

## Releases

`.github/workflows/release.yml` builds the files on GitHub and
publishes them:

```
checks ─┬─► arch     (archlinux container, makepkg)          ─┐
        ├─► deb-rpm  (ubuntu:24.04, nfpm) ─► test-pkgs       ├─► publish ─► repos (tags only)
        └─► windows  (debian:13 container, cargo-xwin)       ─┘
```

A tag push publishes the release; **Run workflow** stops after the builds and
leaves the files as the run's artifacts. Nothing is cached
between runs: a tag can only read caches saved on `main`, so releases tagged
on other branches would never find one. Most of the Windows job's time is
cargo-xwin downloading Microsoft's files (about 10 minutes).

**To release:**

1. Set `version` in `src-tauri/Cargo.toml`, and `prerelease` under
   `[package.metadata]` (`true` → pre-release, `false` → latest).
2. In `CHANGELOG.md`, rename `[Unreleased]` to `[<version>] - <date>` and add
   a new empty `[Unreleased]` above it.
3. Commit, then `git tag v<version>` and `git push origin v<version>`.

Never move a published tag to another commit; release a new version instead.

The `checks` job fails in seconds if the tag isn't `v` + the Cargo.toml
version, `prerelease` isn't a boolean, or CHANGELOG.md has no notes for that
version.

### Package repositories

The Linux packages can't update themselves, so each release also goes into
signed pacman, apt and dnf repositories on GitHub Pages:

```
                                      ┌─► pacman ─► pacman -Syu
GitHub releases ─► build-repo.sh ─────┼─► apt    ─► apt upgrade
                   (signs everything) └─► dnf    ─► dnf upgrade
```

`.github/workflows/pages.yml` runs `packaging/repos/build-repo.sh`, after
`publish` on a tag push or with its own **Run workflow** button (only shown
once the file is on the default branch). It rebuilds the whole site from the
releases each time, because a Pages deploy replaces the whole site. Each
repository has only the newest package:

| | Normal releases | Pre-releases too |
|---|---|---|
| pacman | `ytmdesktop/x86_64/` | `ytmdesktop-beta/x86_64/` |
| apt | `deb/`, suite `stable` | `deb/`, suite `beta` |
| dnf | `rpm/stable/` | `rpm/beta/` |

The beta ones hold the newest release of either kind, so beta users also get
the final version. The normal apt and dnf ones are empty until 2.0.0, the
first normal release with a `.deb` and `.rpm`: an empty repository works and
fills later, a missing one is an error on every update.

**What is signed**, all with one key:

| | Signed | Which vouches for |
|---|---|---|
| pacman | package and database | |
| apt | `InRelease` | the package list, which has the `.deb`'s checksum |
| dnf | package and `repomd.xml` | the package list |

Arch packages with a `_` in their version (2.0.0 beta 1 and 2) are left out:
they would never update to 2.0.0.

**For users:** `add-repo.sh` (made from `add-repo.sh.in`) looks at
`/etc/os-release`, trusts the signing key and adds the repository:

| | Writes |
|---|---|
| pacman | `/etc/pacman.d/ytmdesktop.conf`, and an `Include` line for it in `/etc/pacman.conf` |
| apt | `/etc/apt/sources.list.d/ytmdesktop.sources`, `/etc/apt/keyrings/ytmdesktop.asc` |
| dnf | `/etc/yum.repos.d/ytmdesktop.repo`, `/etc/pki/rpm-gpg/RPM-GPG-KEY-ytmdesktop` |

If the normal repository is still empty, it says so and gives the `beta`
command. To switch later, use the app's settings (below) or run it again with
or without `beta`. Run it with `remove` to undo it:

```sh
curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash -s remove
```

On Fedora, `dnf install` doesn't update an app that's already installed, so
the script also shows `dnf upgrade`.

On Arch, `sudo pacman -Syu yt-music-desktop` names the package on purpose:
pacman then installs the repository's version even over a `_beta` one it
thinks is newer.

**Switching in the app** (`channel.rs`): Settings → General → Pre-release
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

**One-time setup:**

1. Make a signing key without a passphrase (CI can't type one), and back it up
   somewhere safe. If it's lost, every user has to run `add-repo.sh` again.
2. Save the private key as the repository secret `PACMAN_SIGNING_KEY` (named
   when there was only pacman; it signs all three).
3. Settings → Pages → Source: **GitHub Actions**.
4. Settings → Environments → `github-pages` → Deployment branches and tags:
   add the tag rule `v*`. By default only the default branch may deploy.

### Updates in the app

**How it works** (`updates.rs`, as in the SmartHome app). About shows
the update status (Up to date / Update available / Newer than all
releases), the platform and how it was installed, and when it last checked.

- **Channel:** Settings → General → Pre-release updates. Off lists only
  normal releases, on lists both kinds. The highest version wins, so both
  channels get every new normal release, and only the pre-release one gets
  a beta that's higher. It defaults to the running
  version's kind, so a beta checks pre-releases. On Linux it switches the
  package manager's repository instead (see Package repositories),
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
