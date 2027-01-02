What's in the app's window, and the rules for adding to it. How it gets its
data and plays music is in [How it works](How-it-works).

## Pages

- **Pages (Home, Explore, albums, playlists, artists)** come from the
  `browse` API call. Covers in shelves are always square, as in YouTube
  Music; video thumbnails are cropped to fit. Speed dial comes in YouTube's
  newer "view model" format (`musicGridCarouselShelfViewModel` with
  `lockupViewModel` tiles) and is drawn as YouTube Music does: pages of
  two rows that fill the width (up to 6 tiles a row, fewer in a narrow
  window), each page read row by row, the title on the picture, the arrows
  turning a page. Its History button isn't drawn: History is a sidebar page.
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
- **Sidebar:** only the music pages. The ☰ button left of the logo collapses it
  to just their icons, with the names as tooltips. That's kept in the page's
  `localStorage`, which `index.html`'s `<head>` reads before the first frame
  (`data-collapsed` on `<html>`, `wireSidebar` in `app.js`).
- **Profile menu:** the bottom of the sidebar shows only your photo, or a
  person and Sign in while signed out. Clicking it opens a menu:

  ```
  ┌────────────────────┐
  │ (photo) Name       │   the account in use, or Sign in
  │         @handle    │
  ├────────────────────┤  ┌─────────────────┐
  │ Switch profile   › │─►│ (photo) Brand   │   only with brand accounts
  │ Plugins            │  │ (photo) Brand 2 │
  │ Settings           │  └─────────────────┘
  │ About              │
  │ Debug              │   only when it's on
  ├────────────────────┤
  │ Sign out           │
  └────────────────────┘
  ```

  The name and handle come from the `account/account_menu` API call (the one
  YouTube Music's own account menu makes). Clicking a profile switches to it,
  and the main account is then in the list to switch back. See
  [Brand accounts](How-it-works#brand-accounts). While one of the menu's pages
  is open, the ring around your photo has the accent colour. Both menus are
  outside `.app` in `index.html`, because the sidebar would cut them off.
- **Wide screens:** pages keep to a centred column at most 1320 px wide,
  instead of stretching rows of covers across the window. `music.rs` turns YouTube's large JSON into small shapes
  (Page → Shelf → Item) for the UI; only it and
  `yt_settings.rs` know YouTube's JSON layout. Home loads more shelves as you scroll. The UI asks for Home
  first thing at startup, without waiting for the engine.

## Player bar

- **Player bar:** like/dislike (signed in), volume (the slider opens on
  hover; the speaker mutes and shows the level: muted, one wave below
  half, two waves from half up, updating while you drag; it's remembered,
  see [Volume](How-it-works#volume)), repeat (off/all/one), shuffle, and ⌃ for the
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

## Now playing view

- **Now playing view** (⌃, the cover, Esc closes): the cover large on the
  left and YouTube Music's tabs on the right. Clicking the big cover plays
  or pauses: it settles back a little while paused, and a play or pause
  sign pops up in its middle and fades.
  - **Up next** is the engine's own queue. `js/player.js` reports a queue
    key (every video ID in order and which one plays); when it changes,
    `app.rs` reads the queue with `js/queue.js`, `music::queue` shapes it,
    and the UI gets a `queue` event (`get_queue` when it starts). Clicking a
    song or a chip presses that item in the engine, so its queue, shuffle
    and autoplay stay in charge.
  - **Related** is the browse page the queue names for the song
    (`MPTRt_…`), loaded once per song.
  - **Lyrics**: see [Features](Features#lyrics).
  - **Comments** come from the API, not the engine page. The song's `next`
    reply has a Comments tab with a token; `next` with that token gives the
    count, Top/Newest (each a token too) and 20 comments, in YouTube's
    "view model" format: each thread names keys, and the text, author,
    counts and heart are entities in `frameworkUpdates` (`music::comments`).
    More load as you scroll; a comment's replies load when you open them.
    Avatars only come from Google's image hosts; text is drawn as text.
    Loaded once per song.

## Right-click menu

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

## Settings page

- The Settings page uses the SmartHome app's layout: a centred title and
  collapsible cards (Theme; General with the sidebar side, Discord Rich
  Presence, Pre-release updates, the tray and startup; YouTube Music, when signed in;
  Accessibility). A card's settings are one above the other at any window size,
  with dropdowns 300 px wide (`.set-list`), so resizing moves nothing. A
  switch's explanation is a tooltip (`data-tip` on its label, drawn by
  `style.css`); under YouTube Music it's YouTube's own text. Cards slide open and shut
  and remember which are open; the Sidebar dropdown is the same themed dropdown. Reduced motion turns the
  animations off.
- **Accessibility** (a Settings card): Reduce motion ([Animations](#animations)), and **Reduce
  transparency**: no blur anywhere and solid panels instead of frosted
  see-through ones (the header, search suggestions, menus, the player's
  signs, dialogs' backdrop), `body.reduce-transparency` in `style.css`.
  It's for comfort and looks: measured on the Debug page, it doesn't lower
  video memory.

## Themes and icons

- **Themes.** All colours come from `--bg`, `--deep`, `--accent`,
  `--accent2`, `--tile` (`ui/style.css`). Use only these in new elements.
  A theme card carries its own `data-theme`, so it draws in that theme.
  The app's own `data-theme` is on `<html>`, with `data-side` (the sidebar
  side). At startup `app.rs` passes the saved values to the page before it's
  parsed, and a script in `index.html`'s `<head>` sets them, so the first
  frame is already right. The window's
  background uses the theme's `--deep`, from `THEMES` in `settings.rs`: keep
  the two in step. In the OLED theme `--bg` and `--deep` are both pure black,
  so only borders and `--tile` set an element apart there.
- **Icons** are [Tabler Icons](https://github.com/tabler/tabler-icons)
  (outline, MIT, credited at the top of `ui/index.html` and next to `ICONS`
  in `ui/app.js`). Each is pasted as its inner `<path>`s, without Tabler's own
  attributes or the empty first path; size, colour and stroke come from
  `style.css` (stroke width 2, round caps and joins). To add one, copy the
  paths from `icons/outline/<name>.svg` in that repo into `ICONS`, then use
  `<span data-icon="name">`.

## Animations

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
