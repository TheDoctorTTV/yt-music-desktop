In `src-tauri/`:

```sh
cargo run --features debug-page   # builds what changed, then starts a debug build
```

Close any installed copy first; only one copy runs at a time.

## The log (every build)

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

## Debug builds

`cargo run --features debug-page` starts one. For an optimised one, add `--features debug-page`
to either `cargo tauri build` command under [Building](Building); it lands in the same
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
| Parser (`music.rs`) | Comments (count, sorts, comments, more), sections and items of a kind it doesn't know, with their keys, and shelves that ended up empty. Each raw `browse`, `search` and comments reply, and the account's YouTube Music settings (these have your name and email address in them), is also saved to `<cache folder>/debug-replies/` (one file per page, replaced each time) to compare against |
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

## Tests

```sh
cd src-tauri && cargo test                      # Discord IPC, lyric parsing and choosing, music.rs parsing, api.rs config and signing, update versions and channels, window size, volume, plugins, YouTube Music settings, tray menu, startup entry
node tests/player.test.cjs                      # js/player.js
dbus-run-session -- python3 tests/integration.py src-tauri/target/debug/youtube-music-desktop
```

The integration test needs Python 3, gdbus, a display and network access. It
uses a temporary profile and private D-Bus session, and also checks that
WebKit doesn't register a second media player next to ours.

## Trying plugins

`test-plugins/` in the repository is ignored by git, for
local test plugins. Link them into the plugins folder, so edits show up there:

```sh
ln -s "$PWD"/test-plugins/* ~/.config/net.thedoctorttv.ytmusicdesktop/plugins/
```

## This wiki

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
