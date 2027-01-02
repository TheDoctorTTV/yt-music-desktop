## Media controls on Linux

MPRIS: registers `org.mpris.MediaPlayer2.ytmusicdesktop` with metadata,
play/pause, stop, next/previous, seek, volume, raise and quit. Artwork prefers album art
at 1200px, then the video thumbnail, and is cached as PNG (newest 128 files)
in `~/.cache/net.thedoctorttv.ytmusicdesktop/artwork/`. The page bridge is
`js/player.js`; it may break when YouTube changes its page.

## Media controls on Windows

`smtc.rs` does on Windows what `mpris.rs` does on Linux, through the
`souvlaki` crate (SMTC, SystemMediaTransportControls, for the main window's HWND,
set up on the window's own thread). The media overlay, lock screen and
media keys show the title, artist, album, cover (the first picture that
isn't the `maxresdefault` guess) and play state with the position, sent on
changes, on jumps and every 5 s while playing. Play, pause, toggle, stop,
next, previous and seeking run the same engine scripts as the app's own
buttons; seeking and skipping wait out an ad; Raise brings the window
forward. WebView2's own entry for the hidden engine is switched off (see
[Building](Building#windows)).

## Lyrics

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

## Discord Rich Presence

Off by default. Turn it on in Settings → General → Discord Rich Presence. Needs the
Discord desktop client running (also the Flatpak or Snap one on Linux);
talks over local IPC.

For the play/pause badges, upload `icons/yt-music-playing.png` and
`icons/yt-music-paused.png` to your Discord app's Rich Presence → Art Assets with
keys `yt-music-playing` and `yt-music-paused`. Fallback art uses key
`yt-music-discord-rpc`. Icons are from [Tabler Icons](https://tabler.io/icons) (MIT).

## System tray

Click the icon to show or hide the window. Right-click it for the song,
Play/Pause, Previous, Next, Check for updates and Quit.

Settings → General has three switches for it, all off at first:

- **Close to tray:** the window's X hides the app instead of quitting, and the
  music keeps playing. Quit from the icon's menu or with Ctrl+Q.
- **Start with the system:** opens the app when you log in.
- **Start minimized:** when it starts with the system, it stays in the tray.

On Linux the desktop has to show tray icons. KDE Plasma does; GNOME needs the
AppIndicator extension. Without a tray, Close to tray and Start minimized are
greyed out and X quits, so the window can't get lost.

## YouTube Music's settings

Settings → YouTube Music, when signed in. They're saved on your YouTube
account, not in the app, so a change also applies on your phone and on
music.youtube.com:

- Audio quality, Dynamic queue, Continue listening on connected devices
- Show your liked music from YouTube
- Pause watch history, Pause search history, and clearing either one

The titles, tooltips and questions are YouTube's own. The rest of YouTube
Music's settings aren't in the app; change those on music.youtube.com. How it
works: [How it works](How-it-works#youtube-musics-settings).

## Reporting a problem

1. Click your profile picture, open **About** and click the logo seven times.
   **Debug** appears in the same menu.
2. If it's about starting the app, close it and open it again: the page stays
   on.
3. Make the problem happen, then press **Save log…** on the Debug page.
4. [Open an issue](https://github.com/TheDoctorTTV/yt-music-desktop/issues/new)
   and attach the file.

The log has your system, package versions and what the app did. It doesn't say
who you are or which songs you play, so name the song yourself if it matters.
Plugins write their own lines in it: check those before you share it.

## Plugins

They have [their own page](Plugins).
