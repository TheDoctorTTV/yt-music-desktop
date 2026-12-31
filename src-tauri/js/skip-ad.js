// Finds YouTube's own Skip button during an ad, in the engine. app.rs adds
// this before YouTube Music's scripts.
//
//   look()    js/player.js, every snapshot: is the button on offer, and notes
//             for the log (the "Ad:" lines)
//   target()  Hub::skip_ad, when Skip ad is pressed: where to click
//
// It never presses anything itself: src/click.rs does, with a real click.
(() => {
  if (window !== window.top) return;
  if (location.hostname !== 'music.youtube.com' && location.protocol !== 'file:') return;
  // YouTube has renamed it over the years; the first is the newest.
  const BUTTON = '.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button';
  const notes = [];
  const add = (text) => { if (notes.length < 40) notes.push(String(text).slice(0, 600)); };

  const adPlayer = () => {
    const player = document.querySelector('#movie_player');
    return player?.classList?.contains('ad-showing') ? player : null;
  };
  const name = (el) => (!el ? 'nothing' :
    el.localName + (el.id ? `#${el.id}` : '') + [...el.classList].map((c) => `.${c}`).join('')).slice(0, 100);
  // Why a person couldn't press it now; empty when they could.
  const unusable = (el) => {
    const box = el.getBoundingClientRect();
    if (!box.width || !box.height) return 'no size';
    if (el.checkVisibility && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return 'hidden';
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') return 'disabled';
    if (el.closest('[aria-hidden="true"]')) return 'aria-hidden';
    return '';
  };
  const offered = (player) => [...player.querySelectorAll(BUTTON)].find((el) => !unusable(el));

  // Everything in the player that's called "skip", for the log: if YouTube
  // renames the button, this shows the new name.
  const describe = (player) => [...player.querySelectorAll('[class*="skip" i]')].slice(0, 8).map((el) => {
    const box = el.getBoundingClientRect();
    return `${name(el)} ${Math.round(box.width)}x${Math.round(box.height)} (${unusable(el) || 'usable'})`;
  }).join('; ') || 'none';

  // For a moment after a click: what the page received.
  let listening = 0;
  for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click']) {
    window.addEventListener(type, (event) => {
      if (Date.now() < listening) add(`page got ${type}, ${event.isTrusted ? 'trusted' : 'not trusted'}, on ${name(event.target)}`);
    }, { capture: true, passive: true });
  }

  let last = '';
  let size = '';
  const api = {
    look() {
      const player = adPlayer();
      const found = player ? describe(player) : '';
      const page = `${innerWidth}x${innerHeight}`;
      if (found && (found !== last || page !== size)) add(`skip parts in the page (${page}): ${found}`);
      last = found;
      size = page;
      return { skip: !!(player && offered(player)), notes: notes.splice(0) };
    },
    target() {
      const player = adPlayer();
      if (!player) return { problem: 'no ad is playing' };
      const button = offered(player);
      if (!button) return { problem: "YouTube isn't offering its skip button" };
      const box = button.getBoundingClientRect();
      const y = box.top + box.height / 2;
      let on = '';
      // The click must land on the button: anything else there could be the
      // ad itself, and pressing that would open it.
      for (const part of [0.5, 0.25, 0.75]) {
        const x = box.left + box.width * part;
        const top = button.getRootNode().elementFromPoint(x, y);
        if (top && button.contains(top)) {
          listening = Date.now() + 3000;
          return { x, y, button: name(button) };
        }
        on ||= `${name(top)} at ${Math.round(x)},${Math.round(y)}`;
      }
      return { problem: `${name(button)} is covered by ${on} (page ${innerWidth}x${innerHeight})` };
    },
  };
  Object.defineProperty(window, '__ytmdSkipAd', { value: Object.freeze(api) });
})();
