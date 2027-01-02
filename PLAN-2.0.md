# 2.0 plan: custom UI

Status: **milestones 1–3 tested; milestone 4 tested except Windows SMTC (written, waiting for a Windows test); milestone 5 done.** Tested: playback, sign-in (Home is personalised again), Home, Explore, pages, Search in the header, the engine window's Show/close, Lyrics, Comments, the volume icon, closing the player, in-app release notes, clicking the player bar's space and the big cover, remembered window size, Shuffle on albums/playlists, remembered volume, History page. What's left is in **Left to do** at the end. Decisions marked ✅ are final; ❓ are still open.

## Goal

The app shows its own interface instead of wrapping YouTube Music's. The UI
appears instantly and never waits for YouTube Music to draw. YouTube Music
becomes the backend: it handles sign-in, the catalog data and playback, out
of sight.

## Architecture ✅

```
┌─ Main window (visible) ─────────────┐      ┌─ Engine window (always hidden) ─────┐
│ Custom UI: local HTML/CSS/JS        │      │ music.youtube.com                   │
│ in the app, shows instantly         │      │ cookies, playback (audio), API calls│
└──────────┬──────────────────────────┘      └───────────────▲─────────────────────┘
           │ Tauri commands + events                         │ run scripts, read results
           ▼                                                 │
        Rust ────────────── relays ──────────────────────────┘
           ├─► mpris.rs    media controls (Linux)
           ├─► smtc.rs     media controls (Windows)
           ├─► discord.rs  Rich Presence
           └─► lyrics.rs   LRCLIB, LastWave, YouTube Music → the Lyrics tab

┌─ Sign-in window (only when signed out) ─┐
│ accounts.google.com, nothing else        │
└──────────────────────────────────────────┘
```

- ✅ **Custom UI only.** No option to show YouTube Music's own interface.
- ✅ **The engine window is never shown.** It loads `music.youtube.com`
  hidden, because playback and the API need that page.
- ✅ **Sign-in shows Google's page only, not YouTube Music.** A separate
  window opens Google's sign-in with `continue=https://music.youtube.com/`.
  As soon as it navigates back to `music.youtube.com`, the window closes and
  the engine reloads with the new cookies. All windows share one profile, so
  they share cookies.
- ✅ **The UI is local** (bundled in the app), so it may use Tauri commands.
  The YouTube page still gets no access to them.
- ✅ **Signed out works too.** Home, Explore and Search show YouTube Music's
  signed-out content (the API serves it without an account); signing in only
  personalises it. Sign-in is offered as a button, never a wall.
- ✅ **Account in the sidebar, nowhere else.** The bottom of the main
  sidebar shows a Sign in button; once signed in it becomes your profile
  photo and name (from the `account/account_menu` API call). Clicking that
  opens a small menu with Sign out. No signed-in/connecting status anywhere.
- ✅ **Works the same on Linux and Windows.** WebKitGTK on Linux, WebView2 on
  Windows.
- ✅ **Audio only, ads included.** No video is ever shown: songs, music
  videos and ads all play as sound only, and the player bar shows the
  cover art. The engine is told to stay in Song mode (YouTube Music's
  Song/Video switch) and to use the lowest video quality when a video
  plays anyway, so the hidden window isn't decoding HD video. During an ad
  the player bar says so, and seeking and skipping are disabled; ads are
  played, not blocked. When YouTube shows its own Skip button, the player
  bar has a Skip ad button that presses it.
- ✅ **Windows media controls through SMTC.** A native `smtc.rs` does on
  Windows what `mpris.rs` does on Linux: same player state in, same
  commands out, tied to the main window. WebView2's own media controls are
  switched off on the engine so there aren't two entries.

## Data source ✅ internal API

The UI's data comes from YouTube Music's own internal API. ✅ **Called from
Rust** (`api.rs`, reqwest), not from inside the engine page: the page is busy
starting YouTube Music's app for seconds after it loads, and requests made
inside it waited behind that (Home took ~5 s). Decided after the debug log
showed it:

| Need | Endpoint |
|---|---|
| Home shelves | `browse` with `FEmusic_home` |
| Explore | `browse` with `FEmusic_explore` (+ new releases, charts, moods) |
| Search | `search`, and `music/get_search_suggestions` while typing |
| Album / playlist / artist pages | `browse` with the item's ID |
| Up next / queue | `next` |
| Artist page | `browse` with the artist's channel ID |
| Album / playlist tracks | `browse` with the album/playlist ID |
| Like / dislike | `like/like`, `like/dislike`, `like/removelike` |

- Sign-in: each request carries the engine web view's cookies (read with
  Tauri's `cookies_for_url`) and the `SAPISIDHASH` header, as YouTube
  Music's page does.
- The client context, API key and visitor ID come from `ytcfg` in the
  music.youtube.com HTML, which Rust downloads at startup (with the cookies)
  and again after sign-in/out, after 6 hours, or when a request is refused.
- Rust turns YouTube's large JSON into small, stable shapes for the UI
  (shelf, item, track), so the UI doesn't change when YouTube's JSON does.
- Playback uses the engine page's own player (play a video ID through
  YouTube Music's player). We never touch stream URLs or signatures.
- It's unofficial and can change without notice. Parsing lives in one Rust
  module so fixes stay in one place.

## Layout ✅

Based on the smarthome app (newer) plus the design template
(`~/Pictures/thedoctor-design-template.png`).

```
┌──────────────┬────────────────────────────────────────┬───────────────┐
│ 🎵 YT Music   │ ┌ Banner ────────────────────────────┐ │ Side panel    │
│    v2.0.0    │ │ Home        [ search…        ]  ⟳  │ │ Lyrics or     │
│              │ └────────────────────────────────────┘ │ Queue         │
│ ▌Home        │ Shelf title                       ‹ ›  │ (always       │
│  Explore     │ [cover] [cover] [cover] [cover]        │  opposite the │
│  History     │                                        │  main sidebar,│
│  Library     │                                        │               │
│  Settings    │ Shelf title …                          │  can be       │
│  About       │                                        │  closed)      │
│  (Debug)     │                                        │               │
├──────────────┴────────────────────────────────────────┴───────────────┤
│ [art] Title · Artist 👍👎   🔀 ⏮ ⏯ ⏭ 🔁   ━━━━●─── 1:23 / 3:40   🔊 ☰ 📝 │
└───────────────────────────────────────────────────────────────────────┘
```

- **From smarthome:** left sidebar with the sliding accent pill, brand icon +
  name + version, the banner header, 22 px rounded tiles, the 10 themes
  (Amethyst, Cobalt, Ruby, Graphite, Evergreen, Lagoon, Amber, Rose, Ember,
  Midnight), Inter font, Tabler icons (see Icons), page animations.
- **From the template:** pill buttons, theme cards on Settings, the About
  page layout, the Console page (inside the Debug page).
- **New for music:** player bar across the bottom and cover-art shelves.
- ✅ **Main sidebar side is a setting:** left (default) or right.
- ✅ **Now playing view instead of a side panel** (replaces the earlier
  side-panel decision): the player bar's ⌃ button (or its cover) opens a view
  over the sidebar and page, as YouTube Music's player page does: the cover
  large on the left, tabs on the right: Up next, Lyrics, Comments, Related.
  ⌄ or Esc closes it. Audio only: the cover, never the video, and no
  Song/Video switch.
- ✅ **Player bar, as YouTube Music's:** left: cover, title and artist,
  like/dislike (signed in). Middle: previous, play/pause, next, seek bar with
  times. Right: volume (the slider opens on hover; the speaker mutes),
  repeat (off/all/one), shuffle, ⌃.
- ✅ **The engine stays in charge of the queue:** Up next is read from its
  own queue, clicking a song or a chip presses its own item, and repeat,
  shuffle and like press its own buttons.
- ✅ **Default theme:** Amethyst.

## Icons ✅ Tabler Icons (same as the smarthome app)

[Tabler Icons](https://github.com/tabler/tabler-icons), outline set, MIT
license, used exactly the way the smarthome app uses them:

- No package or icon font. Each icon is pasted inline as its inner `<path>`s
  in `<svg viewBox="0 0 24 24" aria-hidden="true">`, without Tabler's own
  attributes or its empty first path.
- Size, colour and stroke come from the CSS (stroke width 2, round caps and
  joins, `stroke: currentColor`), so icons follow the theme.
- Credit at the top of `index.html` and next to the icon constants in the
  JS: "Tabler Icons (outline), MIT license, (c) Paweł Kuna".
- To add one: copy the paths from `icons/outline/<name>.svg` in the Tabler
  repo. The wiki's Interface page has the same note as the smarthome app's.

Planned icons:

| Where | Tabler names |
|---|---|
| Sidebar | `home`, `compass` (Explore), `search`, `settings`, `info-circle` (About), `bug` (Debug) |
| Player bar | `player-play`, `player-pause`, `player-skip-back`, `player-skip-forward`, `arrows-shuffle`, `repeat`, `repeat-once`, `repeat-off`, `thumb-up`, `thumb-down`, `volume`, `volume-2`, `volume-3`, `playlist` (queue), `microphone-2` (lyrics) |
| Pages | `chevron-left`, `chevron-right` (shelf arrows), `refresh`, `login`, `logout`, `brand-discord`, `music`, `disc`, `user` (artist fallback), `copy`, `folder` (Console) |

The old custom UI (`eb264c1:src/custom_ui.ts`) already has some of these
from Tabler 3.44.0; recheck them against the current Tabler release before
reusing them.

## Pages for 2.0.0

| Page | Contents | Status |
|---|---|---|
| Home | Recommendation shelves | ✅ |
| Explore | New releases, charts, moods & genres | ✅ |
| Search | ✅ Search box in a header at the top of every page (as YouTube Music), not a sidebar page; suggestions while typing; results in the view page with filter chips and a top result | ✅ |
| Settings | SmartHome app layout (animated collapsible cards): Theme; General with sidebar side (left/right) and Discord Rich Presence. ✅ No lyrics source setting: the app picks the best source and names it in the Lyrics tab | ✅ |
| About | Version, links, update status (template layout) | ✅ |
| Album / playlist | Cover, title, track list, Play button | ✅ |
| Artist | Artist's songs, albums, singles; opened by clicking an artist name | ✅ |
| Now playing | Big cover; tabs: Up next (queue, chips, click to play), Lyrics (best of LRCLIB / LastWave, YouTube Music as fallback, source named above them), Comments (from the API), Related | ✅ |
| Debug | Console (live log, including system info) and engine controls | ✅ debug builds only |
| History | ✅ Sidebar page (under Explore): what you played, by day; signed out, a Sign in button. Replaces Speed dial's History button | ✅ |
| Library | ✅ Sidebar page (under History): YouTube Music's library landing page with its chips (Playlists, Songs, Albums, Artists, Profiles, Podcasts) and Sort by; signed out, a Sign in button. No Downloads | ✅ written |

✅ **Clicking a shelf item:** clicking its title or artwork opens its page;
hovering shows a Play button that plays it straight away. ✅ Clicking an
artist name anywhere opens the artist page.

## YouTube Music settings in the app's Settings

**Written, waiting for testing** on a real account (`yt_settings.rs`). Moved
here from 2.1.

Some of YouTube Music's own settings move into the app's Settings page, so
they can be changed without its interface. **Not all of them:** only a
select few that change something this app does.

- ✅ **A "YouTube Music" card** in Settings, shown only when signed in.
- ✅ **They're account settings.** YouTube Music saves them on the Google
  account, not in the app, so a change here also applies on the phone and
  on music.youtube.com. The card says so.
- ✅ **Read from YouTube Music itself.** The names, descriptions and current
  values come from its own settings data through the internal API (Rust,
  `api.rs` / `music.rs`, as pages do), and changes are saved through it too.
  The labels aren't typed into the app, so they stay YouTube's wording, and
  other languages come with them when the app supports those.
- ✅ **Only settings on an allowed list are shown,** so nothing unexpected
  appears when YouTube adds one.

### Which settings

| YouTube Music setting | In 2.0? | Why |
|---|---|---|
| Playback: dynamic queue | ✅ Yes | Changes what lands in Up next, which the app shows. There's no autoplay setting in the list. |
| Playback: audio quality | ✅ Yes | Low, Normal or High. |
| Privacy & data: pause watch history, pause search history, clear history | ✅ Yes | The History page and search suggestions depend on them. |
| Remember most recently used playlists | ✅ No | Only matters for "Save to playlist", which the app doesn't have. |
| Show your liked music from YouTube | ✅ Yes | Decides what's in Liked Music, which the Library page shows. |
| Continue listening on connected devices | ✅ Yes | It already works with the app. |
| Restricted Mode | ✅ No | Saved in the browser, not on the account. |
| Downloads | ✅ No | The app doesn't support downloads. |
| Channel settings | ✅ No | Not needed in a music player. |
| Location and language | ✅ No, for now | The app is English only; other languages may come in a later update. |

### How it's saved

Every setting in the reply (`account/get_setting`) comes with a ready-made
command for each value. See the wiki's How it works page.

## Debug builds ✅

A separate build made with a debug flag on the build scripts (for example
`./build-linux.sh --debug`). It turns on a Cargo feature, so release builds
don't contain the Debug page at all.

- **Debug page** in the sidebar, with:
  - **Console:** the full live log (engine state, API calls and timings,
    lyrics lookups, Discord, MPRIS, page loads), with Copy all and Open log
    folder (template layout).
  - No separate info panel: system details (versions, OS, CPU, memory, GPU,
    display, web view) are logged at startup, in the Console.
  - **Debug settings:** for example show the hidden engine window, log level,
    reload the engine. ✅ No Hide button: the engine's own close button
    hides it (it's never destroyed), and Show always reopens the one window.
- ✅ **Terminal logging (`--debug`) is debug-build only.** Release builds
  print nothing extra and have no `--debug` flag; debug builds always log to
  the terminal and the Console.
- The debug build gets its own file name (for example
  `YouTube-Music-Desktop-<version>-debug-x86_64.AppImage`) so it can't be
  mistaken for a release. CI builds release files only.

## What carries over from 1.x / the Tauri port

- `discord.rs`, `mpris.rs`: unchanged; they read the engine's player state.
- `lyrics.rs`: rewritten for 2.0 (free sources only, compared and the best shown); results go to the Lyrics tab instead of
  the injected panel.
- `player.js`: still the engine's state poll.
- Build scripts, workflow, packaging: unchanged.
- From the old custom UI (`git show eb264c1:src/custom_ui.ts`): the Tabler
  icon subset, shelf and player-bar styling ideas.

Removed: the injected `lyrics.js` and `discord-settings.js` (their features
move into the custom UI), and the white-loading-flash problem (the YouTube
page is never visible).

## Milestones

1. **Engine + shell:** hidden engine window, Google-only sign-in window,
   local UI with sidebar, themes and the player bar (play, pause, skip, seek,
   volume, current track). ✅ *Tested.* Also done early:
   Settings with theme, sidebar side and Discord; About; Debug page and
   `--debug` builds.
2. **Browse:** Home and Explore shelves through the internal API; album,
   playlist and artist pages; hover Play button. ✅ *Tested.* Also: Home's mood chips, more Home shelves on scroll, long
   playlists load on scroll, Explore's category pages, Back history, player
   bar artist/album links.
3. **Search:** search box (in the header), suggestions, results page.
   ✅ *Tested.*
4. **Player extras:** *Written early, before Search:* the new player bar
   (like/dislike, volume, repeat, shuffle, ⌃) and the Now playing view with
   Up next and Related. ✅ *Lyrics and Comments tabs tested.* Also: ✕
   closes the player, Shuffle on albums/playlists, remembered volume
   (all tested). Windows SMTC (`smtc.rs`) written, waiting for a Windows test.
5. **Lyrics in the Now playing view, Settings (incl. sidebar side), About.**
   ✅ *Done* (About's release notes open in the app; update status isn't
   there yet, see Left to do).
   Debug builds and the Debug page start in milestone 1 and grow with each
   step, so problems are visible from the beginning.
6. **Release 2.0.0:** docs, changelog, test on CachyOS, Zorin and Windows.

## Risks to test early (milestone 1)

- **Hidden-window playback:** WebKitGTK may throttle a hidden page. Sound
  should continue; check that position updates and track changes keep up.
- **Sign-in hand-off:** that Google's sign-in works in its own window and the
  cookies reach the engine.
- **Windows media controls:** whether WebView2's own SMTC entry shows up
  for the hidden engine, and that switching it off works.
- **Playing through `yt-navigate`:** checked in a normal browser (song,
  album and playlist endpoints start in place). Check it in the hidden
  WebKitGTK engine, and on Windows with the autoplay flag.
- **Internal API headers:** requests need the page's client context; check
  them signed in and signed out.

## Left to do

Planned above but not in the code yet:

1. ~~**Audio only**~~ *Written, waiting for testing:* audio-only flag, Song
   mode and lowest quality kept by `Hub::keep_audio_only`; "Ad" in the
   player bar with seeking and skipping off.
2. ~~**Windows media controls**~~ *Written (souvlaki), waiting for a
   Windows test:* `smtc.rs`, and switching off WebView2's own
   media controls on the engine so there aren't two entries.
3. ~~**About:** update status~~ *Written, waiting for testing:* as in the
   SmartHome app (`updates.rs`): checks at startup and every 24 h, Platform,
   Last checked, release notes, one Check / Update / Downgrade button, the
   update dialog with Skip, Pre-release updates in Settings.
4. ~~**Debug page extras**~~ Dropped: the Debug page is only in development
   builds, which are never released.
5. ~~**YouTube Music settings**~~ *Written, waiting for testing:* see its
   section above.
6. ~~**System tray**~~ *Written, waiting for testing* (`tray.rs`,
   `autostart.rs`): as in the SmartHome app, with playback in the menu.
   Settings → General: Close to tray, Start with the system, Start minimized,
   all off by default.
7. ~~**Public debug page**~~ *Written, waiting for testing:* seven clicks on
   About's logo. Performance totals (Linux), the last 100 log lines, Save log;
   no engine buttons. The log is anonymous.
8. **Release 2.0.0** (milestone 6): CHANGELOG.md's `[Unreleased]` is
   brought up to date. Left: test on CachyOS, Zorin and Windows, including
   the Windows risks below.

## Open questions ❓

None right now. Add new ones here as they come up.
