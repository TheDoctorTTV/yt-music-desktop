// Runs the plugins' page scripts in the engine (plugins.rs). app.rs adds this
// before YouTube Music's own scripts, then one script per plugin that calls
// `run`; js/player.js hands the notes to the log with each snapshot.
//
// Nothing here can call the app: YouTube's pages have no permissions
// (capabilities/default.json). Notes are only ever read as text.
//
// `EXPECTED` is replaced with the IDs of the scripts that should start.
(() => {
  if (window !== window.top || location.protocol !== 'https:' || location.hostname !== 'music.youtube.com') return;
  const notes = [];
  const started = new Set();
  const add = (id, kind, text) => {
    // The rest until the next poll is dropped: a busy plugin can't flood the log.
    if (notes.length < 50) notes.push([id, kind, String(text).slice(0, 500)]);
  };
  const api = {
    run(id, script) {
      started.add(id);
      add(id, 'started', '');
      try {
        script.call(window, (...parts) => add(id, 'log', parts.map(String).join(' ')));
      } catch (e) {
        add(id, 'error', e?.message ?? e);
      }
    },
    take: () => notes.splice(0),
  };
  Object.defineProperty(window, '__ytmdPlugins', { value: Object.freeze(api) });
  // A script with a syntax error never gets as far as `run`.
  document.addEventListener('DOMContentLoaded', () => {
    for (const id of EXPECTED) {
      if (!started.has(id)) add(id, 'error', "didn't start, most likely a syntax error in page.js");
    }
  });
})();
