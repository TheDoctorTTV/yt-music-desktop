# 2.1 plan

Status: **planning.** Nothing here is written yet. Decisions marked ✅ are
final; ❓ are still open.

## YouTube Music settings in the app's Settings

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

| YouTube Music setting | In 2.1? | Why |
|---|---|---|
| Playback: dynamic queue (and the other Up next / autoplay options) | ✅ Yes | Changes what lands in Up next, which the app shows. |
| Privacy & data: pause watch history, pause search history, clear history | ✅ Yes | The History page and search suggestions depend on them. |
| Remember most recently used playlists | Later | Only matters for "Save to playlist", which the app doesn't have yet. |
| Show liked music / liked songs options | ❓ Maybe | The Library page (2.0) shows Liked Music; check what these options change there. |
| Continue listening on connected devices | ❓ Probably not | Handing playback between devices; the app does nothing with it, so the switch would seem to do nothing. |
| Downloads | ✅ No | The app doesn't support downloads. |
| Channel settings | ✅ No | Not needed in a music player. |
| Location and language | ✅ No, for now | The app is English only; other languages may come in a later update. |

### First step

Look at YouTube Music's settings replies (how the settings page loads them,
and the call that saves one) before writing anything, the way Search and
Comments were checked first. Nothing about the API is confirmed yet.

## Carried over from 2.0

- The "Later" settings above (recently used playlists, liked music) go
  with "Save to playlist" and the liked songs options, now that the
  Library page is in 2.0.
- **Windows media controls** (`smtc.rs`), if they don't make it into 2.0.0.

## Open questions ❓

- Continue listening on connected devices: include it or not?
