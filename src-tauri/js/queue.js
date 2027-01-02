// The engine's queue, read on demand when player.js's queueKey changes
// (src/app.rs). Returns the raw pieces; src/music.rs (queue) turns them into
// what the Up next tab draws, so YouTube's JSON layout stays in one place.
//
//   { header: {title, subtitle}, chips: [{text, selected}],
//     items: [{ data: <playlistPanelVideoRenderer fields>, selected, automix }],
//     tabs: [{ title, endpoint }] }      ← Up next, Lyrics, Comments, Related
//
// The item order is the page's own (the same filter as player.js and the
// queue_play action), so an index here is the item clicked there.
(() => {
  const state = document.querySelector('ytmusic-player-queue')?.queue?.store?.getState?.() || {};
  const queue = state.queue || {};
  const seenWrappers = new Set();
  const elements = [...document.querySelectorAll('ytmusic-player-queue-item')].filter((e) => {
    const wrapper = e.closest('ytmusic-playlist-panel-video-wrapper-renderer');
    if (!wrapper) return true;
    if (seenWrappers.has(wrapper)) return false;
    seenWrappers.add(wrapper);
    return true;
  });
  const pick = (d = {}) => ({
    videoId: d.videoId, title: d.title, shortBylineText: d.shortBylineText,
    longBylineText: d.longBylineText, thumbnail: d.thumbnail, lengthText: d.lengthText,
  });
  return {
    header: { title: queue.header?.title, subtitle: queue.header?.subtitle },
    chips: (queue.steeringChips?.chips || []).map((c) => ({
      text: c.chipCloudChipRenderer?.text,
      selected: !!c.chipCloudChipRenderer?.isSelected,
    })),
    items: elements.map((e) => ({
      data: pick(e.data), selected: e.hasAttribute('selected'), automix: e.hasAttribute('is-automix'),
    })),
    tabs: (state.playerPage?.playerPageTabs || []).map((t) => ({
      title: t.tabRenderer?.title, endpoint: t.tabRenderer?.endpoint,
    })),
  };
})()
