// Sets the volume to `x` (0 to 1.5) in the engine page. player.rs runs this
// with `v` (the <video>), `p` (YouTube's player) and `elementCounts` defined.
//
// Up to 100% it's the video's own volume. A <video> can't go above that, so
// the first time the volume boost is used its sound goes through a Web Audio
// gain instead. That can't be undone for the element, so from then on the
// gain stays in use, at any volume:
//
//   WebKitGTK (elementCounts false)  ignores the video's volume once its
//                                    sound is rerouted: the gain is all of it
//   WebView2  (elementCounts true)   multiplies the two: the gain is only
//                                    what's above 100%
//
// js/player.js reads the result back (globalThis.__ytmdBoost): the video's
// volume times what's above 100%.
//
// __ytmdVolumeBy tells js/volume-log.js (debug builds) that the app is asking.
globalThis.__ytmdVolumeBy = 'the app';
try {
  // Through YouTube's player too, so its own volume setting follows; then the
  // video itself, for the exact value. Unmuting raises YouTube's volume to at
  // least 5%, and it applies that to the video later on: only when muted, and
  // before setVolume. setVolume takes whole percentages: at least 1, so a very
  // low volume isn't rounded down to silence.
  if (p?.setVolume) {
    if (x > 0 && p.isMuted?.()) p.unMute?.();
    p.setVolume(x > 0 ? Math.min(100, Math.max(1, Math.round(x * 100))) : 0);
  }
  if (v) v.volume = Math.min(x, 1);
} finally {
  globalThis.__ytmdVolumeBy = '';
}
if (v) {
  const boost = globalThis.__ytmdBoost ??= { context: null, gains: new WeakMap(), waiting: new WeakSet(), wanted: 1 };
  boost.wanted = x;
  const apply = () => {
    const gain = boost.gains.get(v);
    if (gain) gain.gain.value = elementCounts ? Math.max(1, boost.wanted) : boost.wanted;
  };
  const reroute = async () => {
    if (boost.wanted <= 1 || boost.gains.has(v)) return;
    boost.context ??= new AudioContext();
    // Rerouted only once the context runs: before that it would be silent.
    await boost.context.resume();
    if (boost.gains.has(v) || boost.context.state !== 'running') return;
    const gain = boost.context.createGain();
    boost.context.createMediaElementSource(v).connect(gain);
    boost.gains.set(v, gain);
    apply();
    gain.connect(boost.context.destination);
  };
  const failed = (e) => console.warn('Volume boost', e);
  apply();
  if (x > 1 && !boost.gains.has(v)) {
    if (!v.paused) {
      reroute().catch(failed);
    } else if (!boost.waiting.has(v)) {
      // PipeWire gives a new stream the volume the app's last one had, and
      // the gain's stream keeps it. So the video plays for a moment first:
      // its stream sets that to 100%.
      boost.waiting.add(v);
      v.addEventListener('playing', () => setTimeout(() => {
        boost.waiting.delete(v);
        reroute().catch(failed);
      }, 500), { once: true });
    }
  } else if (boost.context && boost.context.state !== 'running') {
    boost.context.resume().catch(failed);
  }
}
