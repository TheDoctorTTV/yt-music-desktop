// Debug builds only: notes who changes the engine's volume. app.rs runs this
// before YouTube Music's own scripts; js/player.js hands the notes to the log
// with each snapshot (the "Volume trace:" lines).
//
// A script in the page has to go through the `volume` or `muted` setter, so
// those are wrapped and the calling code is noted. A `volumechange` event to
// a value no script asked for came from outside the page: the web view passes on
// changes made to its stream in the system's mixer.
(() => {
  const notes = [];
  const add = (text, more) => {
    if (notes.length < 60) notes.push({ at: Date.now(), text, ...more });
  };
  const percent = (v) => `${(v * 100).toFixed(3)}%`;
  // Who is asking: the app marks its own volume command (player.rs), anything
  // else is described by the code that called the setter.
  const caller = () => {
    if (globalThis.__ytmdVolumeBy) return globalThis.__ytmdVolumeBy;
    const frames = String(new Error().stack || '').split('\n')
      .map((line) => line.trim())
      .filter((line) => line && line !== 'Error' && !/ytmdVolume|^caller@|^at caller /.test(line))
      .slice(0, 6)
      // Script names without their long addresses.
      .map((line) => line.replace(/https?:\/\/[^\s)]*\/([^\s/)]*)/g, '$1').slice(0, 120));
    return `the page: ${frames.join(' < ') || 'unknown code'}`;
  };
  // Where the song is, and the volume YouTube's player thinks it has.
  const context = (media) => {
    const player = document.querySelector('#movie_player');
    let own = '';
    try { own = `, YouTube's player says ${player?.getVolume?.()}${player?.isMuted?.() ? ' muted' : ''}`; } catch {}
    return `at ${media.currentTime.toFixed(1)} s, ${media.paused ? 'paused' : 'playing'}${own}`;
  };

  const proto = HTMLMediaElement.prototype;
  const volume = Object.getOwnPropertyDescriptor(proto, 'volume');
  const muted = Object.getOwnPropertyDescriptor(proto, 'muted');
  if (!volume?.set || !muted?.set) return;
  const read = (media) => ({ volume: volume.get.call(media), muted: muted.get.call(media) });
  // The system stores volume as 65536 steps of its cube root, so what a
  // script asked for comes back slightly rounded (5% as 5.0002%).
  const same = (a, b) => Math.abs(Math.cbrt(a) - Math.cbrt(b)) <= 1.5 / 65536;

  // Per media element: the last volume and mute seen, and the ones scripts
  // asked for. While a song plays, the web view takes a new volume only once
  // the audio system has it, so it arrives in a later `volumechange` event.
  const known = new WeakMap();
  const LANDS_WITHIN = 2000;
  const changed = (event) => {
    const media = event.target;
    const k = known.get(media);
    if (!k) return;
    const before = k.seen;
    const now = read(media);
    k.seen = now;
    // Requests that may still be landing, and the last one however old.
    const recent = (list) => list.filter((r, i) => i === list.length - 1 || Date.now() - r.at < LANDS_WITHIN);
    k.volume = recent(k.volume);
    k.muted = recent(k.muted);
    if (!same(before.volume, now.volume) && !k.volume.some((r) => same(r.value, now.volume))) {
      add(`${percent(before.volume)} -> ${percent(now.volume)} by no script: ` +
        `from outside the page (system audio), ${context(media)}`);
    }
    if (before.muted !== now.muted && !k.muted.some((r) => r.value === now.muted)) {
      add(`muted ${before.muted} -> ${now.muted} by no script: ` +
        `from outside the page (system audio), ${context(media)}`);
    }
  };
  const watch = (media) => {
    if (!known.has(media)) {
      known.set(media, { seen: read(media), volume: [], muted: [] });
      // On the element: it may not be in the page.
      media.addEventListener('volumechange', changed);
    }
    return known.get(media);
  };
  const wrap = (name, original, show) => Object.defineProperty(proto, name, {
    ...original,
    set: function ytmdVolumeSet(value) {
      const k = watch(this);
      const before = original.get.call(this);
      original.set.call(this, value);
      const wanted = name === 'volume' ? Number(value) : !!value;
      const last = k[name][k[name].length - 1];
      k[name].push({ value: wanted, at: Date.now() });
      if (k[name].length > 100) k[name].shift();
      // Asking again for what it already has isn't a change.
      if (last?.value === wanted && (name === 'volume' ? same(before, wanted) : before === wanted)) return;
      // YouTube's player often unmutes and mutes again straight away: not
      // worth two lines.
      const prev = notes[notes.length - 1];
      if (name === 'muted' && prev?.muted === !wanted && prev.media === this && Date.now() - prev.at < 50) {
        notes.pop();
        return;
      }
      add(`${show(before)} -> ${show(wanted)} by ${caller()}, ${context(this)}`,
        name === 'muted' ? { muted: wanted, media: this } : {});
    },
  });
  wrap('volume', volume, percent);
  wrap('muted', muted, (v) => `muted ${v}`);
  // Elements that no script has set the volume of yet.
  document.addEventListener('loadstart', (e) => {
    if (e.target instanceof HTMLMediaElement) watch(e.target);
  }, true);

  // The notes since the last call, with how long ago each was.
  globalThis.__ytmdVolumeLog = () =>
    notes.splice(0).map((n) => `${n.text} (${Date.now() - n.at} ms ago)`);
})();
