Plugins change how the app looks or works. They need version 2.0.0-beta7 or
later.

## Install a plugin

1. In the app, click your profile picture and open **Plugins**, then **Open
   plugins folder**.
2. Put the plugin's folder in there. `plugin.json` must be directly inside it.
3. Go back to the app and switch the plugin on.

A plugin has one or both of these:

| File | Changes | Applies |
|---|---|---|
| `style.css` | How the app looks | At once |
| `page.js` | YouTube Music's hidden page, which plays the music | After restarting the app |

> [!WARNING]
> Plugins are made by other people and aren't checked by this app. A `page.js`
> can act as your YouTube account: like songs, change playlists, read your
> library. The app asks before it runs one. Only say yes if you trust the
> author.

## If a plugin breaks the app

Close the app, then start it in safe mode, where no plugin runs:

```sh
youtube-music-desktop --safe-mode
```

On Windows, open a terminal in the folder with the `.exe` and add
`--safe-mode` after its name. Switch the plugin off on the Plugins page, then restart
normally.

## Write a plugin

The plugins folder is:

- Linux: `~/.config/net.thedoctorttv.ytmusicdesktop/plugins/`
- Windows: `%APPDATA%\net.thedoctorttv.ytmusicdesktop\plugins\`

Each plugin is a folder in it. The folder's name is the plugin's ID.

```
plugins/
   my-plugin/
      plugin.json     required
      style.css       this, page.js, or both
      page.js
```

### plugin.json

```json
{
  "api": 1,
  "name": "My plugin",
  "version": "1.0.0",
  "author": "You",
  "description": "What it does, in a sentence."
}
```

`api` and `name` are required. `api` is the plugin format's version, now 1.

### style.css

Added after the app's own CSS. The simplest theme changes the app's colours:

```css
:root {
  --bg: #12301f;       /* background */
  --deep: #0d2417;     /* sidebar, cards */
  --tile: #1a4029;     /* tiles */
  --accent: #25a862;   /* buttons */
  --accent2: #1c7a48;  /* second button colour */
}
```

Edit the file, go back to the app's Plugins page, and the change is there.

- Everything else is in the app's own
  [style.css](https://github.com/TheDoctorTTV/yt-music-desktop/blob/rust-rebuild/src-tauri/ui/style.css).
  Its class names can change between versions.
- Pictures and fonts can't come from other websites or from files in your
  folder. Put them in the CSS as `data:` addresses.

### page.js

Runs in the hidden `music.youtube.com` page, before YouTube Music's own
scripts. The app's window is separate, so a page script can't change how the
app looks: use `style.css` for that.

```js
log("hello");

document.addEventListener("DOMContentLoaded", () => {
  log("the page is ready");
});
```

- `log(...)` writes to the app's log. Start the app from a terminal to see it.
- The page is still empty when your script starts. Wait for
  `DOMContentLoaded`, or for the element you need.
- Your variables stay inside your script. To share one with the page, put it
  on `window`.
- Errors while the script starts are logged for you. Inside a listener or a
  timer, catch them yourself and `log` them.
- `import` and a top-level `await` don't work.
- It runs again each time the page loads, such as after signing in.
- There's no app API yet: a page script can't call the app.

### Limits

`plugin.json` 16 KB, `style.css` 512 KB, `page.js` 1 MB, all UTF-8 text. A
plugin that can't be used says why on the Plugins page.
