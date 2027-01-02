What happens behind the app's own interface. For what you see and how it
behaves, go to [Interface](Interface).

## Overview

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

Code lives in `src-tauri/`: Rust in `src/`, the UI in `ui/`, scripts run in
the engine in `js/`. The plan for the rest of 2.0 is in PLAN-2.0.md.

## Sign-in and API calls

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
  - Switching accounts doesn't change "signed in", so it has its own event
    (`account-changed`); see [Brand accounts](#brand-accounts).
- **Loading more** stops at the end of a list: YouTube sometimes ends one
  with a placeholder token (`CONTENT_RELOAD_CONTINUATION_TOKEN_DEFAULT`) that
  it then refuses, so all-caps placeholder tokens are ignored
  (`music::real_token`), and a refused continuation stops loading more on
  that page instead of retrying.

## Brand accounts

A brand account isn't a sign-in of its own: it's another identity of the same
Google login, told apart by a page ID.

```
photo menu ─► Hub::switch_account ─► engine opens music.youtube.com/signin?…&pageid=<ID>
                                        │ YouTube changes the cookies
                                        ▼
              account-changed ◄── config and account fetched again ◄── back on Home
              (the UI reloads)     (is it the account asked for?)
```

- **The list** comes from `GET music.youtube.com/getAccountSwitcherEndpoint`
  (`Api::account_switcher`), the address YouTube Music's own "Switch account"
  asks. It's loaded after the name and photo. Each entry's login number
  (`authuser`) is read from its link, and its page ID from the link or else
  its tokens (`music::identities`). An entry without clear IDs is left out;
  the log says how many there were and why any was left out. Debug builds save
  the answer as `debug-replies/account-switcher.json`. If the list can't be loaded, the menu only
  has Sign out, and the log has a warning.
- **The link** is YouTube Music's own, with `skip_identity_prompt=true`:
  without it YouTube stops at an account chooser, which nobody would see in
  the hidden engine. If the engine isn't back on Home after 20 s, it's sent
  there.
- **Requests from Rust** name the brand account in the `X-Goog-PageId` header
  and the context's `user.onBehalfOfUser`, both from `DELEGATED_SESSION_ID` in
  the page's `ytcfg`, as the page itself does. Without them YouTube answers as
  the main account, while the engine plays as the brand account.
- The engine page reloads for a switch, so the music stops. The choice is in
  YouTube's cookies, not in settings.json.

## Untrusted data

- **Untrusted data:** everything from YouTube is drawn as text, never HTML.
  IDs are checked before they go back to the engine, and pictures only come
  from Google's image hosts (`player::allowed_image_url`).
- **Pictures** only come from Google's image hosts (`player::allowed_image_url`):
  i.ytimg.com, *.googleusercontent.com, *.ggpht.com, YouTube Music's own
  mix covers, and `www.gstatic.com/music/…` (the seasonal Recap playlists).
- **Cover art** (player bar and Now playing): `js/player.js` lists every
  picture it finds, best first: YouTube Music's artwork, the player bar's
  image, then guesses from the video ID (`maxresdefault`, which many
  videos don't have, then `hqdefault`). The UI uses the first one that
  actually loads (`resolveArtwork`); a failed one, or YouTube's 120×90 grey
  placeholder, is skipped. Each address is only tried once per run.

## Playback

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
- **A skipped-to song starts** (`Hub::keep_playing`). The engine sometimes
  leaves the song that next/previous lands on paused at 0:00, mostly just
  after a start, while the first song was still loading. When the song
  changes right after next/previous, or while music was playing, and the
  new one is still paused at 0:00 after 1.5 s, play is pressed once
  (logged as "Autoplay: …").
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

## Volume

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

## Ads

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
    The hidden page would also be 0x0, so nothing in it could be pointed at:
    `size_page` makes it 1200x800, still hidden. That has to happen before
    YouTube Music starts: started at 0x0, it gives its player no height and
    keeps that when the page grows.
    Windows: `Input.dispatchMouseEvent` of WebView2's DevTools protocol.
  - Animations stand still in a page that isn't on screen. YouTube's button
    stays see-through, so its opacity is ignored: until YouTube offers it, it
    has no size, and that's what's checked. The player itself is stuck where
    it starts sliding in, below the visible part, so `target()` ends all
    animations before it looks for the button.
  - `target()` only answers when the button is the topmost thing at that
    spot. Otherwise nothing is clicked, as it could open the ad.
  - The log's `Ad:` lines (every build) say when an ad starts and ends, what
    in the page is called "skip", what was clicked, what the page received
    and whether the ad went away.

## Plugins

A plugin is a folder with a `plugin.json` and a `style.css`, a `page.js` or
both. Installing and writing them is explained on the [Plugins](Plugins) page,
which the **Plugin wiki** button on the app's Plugins page opens.

```
plugins/<id>/ ─► plugins.rs ─┬─ style.css ─► main window, after ui/style.css
                             └─ page.js ───► engine, before YouTube Music's scripts
```

- **The Plugins page** (profile menu, above Settings) lists them with their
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

## YouTube Music's settings

`yt_settings.rs`, for the YouTube Music card in Settings:

```
open Settings ─► account/get_setting ─► the 8 in SHOWN ─► the card
change one ─► load again ─► YouTube's command for that value ─► load again ─► the card
```

- **Each setting comes with its commands:** one per value it can have. A
  `setSettingEndpoint` goes to `account/set_setting` (a setting number and the
  new value), a `feedbackEndpoint` to `feedback` (a token), as YouTube Music's
  own page does. The commands stay in Rust; the UI names a setting and a
  value.
- **Only what's in `SHOWN`** is drawn or changed. A setting without a state, or
  saved in a way the app doesn't know, is left out.
- **The Clear buttons have no ID.** They're recognised by the Pause switch
  right after them, and only shown with YouTube's question.
- **What YouTube says counts:** after a change the settings are loaded again,
  up to three times within about 2 seconds. If the old value is still there,
  the card says so.
- YouTube's questions have the account's name and email address in them, so
  they're never logged.

## Windows and settings

- **Closing the main window quits**, hidden engine included, unless Close to
  tray is on (see [System tray](#system-tray)).
- **Window size** is remembered in logical pixels (`window_size.rs`,
  `window-size.json` in the config folder), saved when the window closes or
  the app quits, and not while maximized, minimized or fullscreen. The
  window-state plugin only restores position, maximized and fullscreen: it
  keeps the size in physical pixels and restores it before the window is on
  a monitor, when Wayland reports scale 1, so on a scaled screen (KDE at
  150 %, GTK scale 2) the window came back twice as big, larger than a 4K
  monitor.
- Settings (theme, sidebar side, Discord, volume, update channel and a
  skipped update, Reduce motion, Reduce transparency and which plugins are
  on) are saved in
  `settings.json` in the app's config folder.

## System tray

`tray.rs`, adapted from the SmartHome app, and `autostart.rs`:

```
Hub::update ─► only when the song or state changed ─► tray thread ─► menu, tooltip
click ─► main thread ─► show or hide, or the player bar's own command
```

- **Neither side waits for the other.** The icon's library holds a lock while
  it calls the app, and an update needs that lock: waiting would freeze both.
- **Linux uses `ksni`** (StatusNotifierItem over D-Bus). Tauri's own tray needs
  libappindicator, which never reports left clicks. Windows uses Tauri's tray.
- **The window is only hidden while there's an icon.** If the desktop's tray
  goes away, the window comes back. At login the app can be up before the
  tray is: a window that starts hidden waits up to 20 seconds for it, then
  shows itself.
- **Quitting** is Ctrl+Q, the tray menu, or Quit from another program (MPRIS).
  Those exit the app; closing the window may only hide it.
- **Start with the system** isn't in settings.json. The system's own entry is
  the setting, so the switch also shows when it was turned off elsewhere:
  `~/.config/autostart/net.thedoctorttv.ytmusicdesktop.desktop`, or on Windows
  a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
  It starts the app with `--autostart`, which is how Start minimized knows.
  Release builds point an entry that's on at themselves each time they start;
  debug builds only write it when the switch is used.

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
