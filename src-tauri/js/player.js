(() => {
  const video = document.querySelector('video');
  const player = document.querySelector('#movie_player');
  const data = player?.getVideoData?.() || {};
  const meta = navigator.mediaSession?.metadata;
  const id = data.video_id || new URL(location.href).searchParams.get('v') || '';
  const thumbs = [...(meta?.artwork || [])].sort((a,b) =>
    (parseInt(b.sizes) || 0) - (parseInt(a.sizes) || 0)).map(x => x.src);
  const cover = document.querySelector('ytmusic-player-bar img');
  let discordEnabled = false;
  try { discordEnabled = localStorage.getItem('ytmd-discord-rpc') === 'on'; } catch {}
  if (cover?.src) thumbs.push(cover.src);
  const candidates = [];
  const videoThumbs = [];
  for (const src of thumbs) {
    try {
      const u = new URL(src);
      if (u.protocol !== 'https:') continue;
      // Google image servers expose size-qualified originals. Keep the original
      // URL as a fallback rather than assuming every image supports resizing.
      if (/(^|\.)(googleusercontent\.com|ggpht\.com)$/.test(u.hostname)) {
        candidates.push(u.href.replace(/=w\d+[^?#]*|=s\d+[^?#]*/, '=w1200-h1200-l90-rj'));
      }
      if (/(^|\.)ytimg\.com$/.test(u.hostname)) videoThumbs.push(u.href);
      else candidates.push(u.href);
    } catch {}
  }
  // Discord can use artwork supplied by YouTube Music, but its generated video
  // thumbnail guesses should not hide the uploaded fallback asset.
  const discordArtwork = [...new Set([...candidates, ...videoThumbs])];
  if (/^[\w-]{11}$/.test(id)) {
    candidates.push(`https://i.ytimg.com/vi/${id}/maxresdefault.jpg`,
      `https://i.ytimg.com/vi/${id}/hqdefault.jpg`);
  }
  candidates.push(...videoThumbs);
  // Artist and album names in the page's player bar, with the page each opens.
  const links = [...(document.querySelectorAll?.('ytmusic-player-bar .byline a') || [])].map((a) => {
    const m = /(?:channel|browse)\/([\w-]+)/.exec(a.getAttribute('href') || '');
    return m ? {text: (a.textContent || '').trim(), browseId: m[1]} : null;
  }).filter(Boolean);
  // YouTube Music's own player state (its Redux-style store): repeat and
  // shuffle, and for audio only its audio-only flag and Song/Video mode.
  // The like status is on the player bar's like buttons.
  const appState = document.querySelector('ytmusic-player-queue')?.queue?.store?.getState?.();
  const queueState = appState?.queue;
  const bar = document.querySelector('ytmusic-player-bar');
  // The queue as the page shows it (js/queue.js reads the details only when
  // this key changes): every video ID in order, and which one is playing.
  const seenWrappers = new Set();
  const queueItems = [...document.querySelectorAll('ytmusic-player-queue-item')].filter((e) => {
    const wrapper = e.closest('ytmusic-playlist-panel-video-wrapper-renderer');
    if (!wrapper) return true;
    if (seenWrappers.has(wrapper)) return false;
    seenWrappers.add(wrapper);
    return true;
  });
  const queueKey = queueItems.map((e) => e.data?.videoId || '?').join(',') +
    '|' + queueItems.findIndex((e) => e.hasAttribute('selected'));
  // YouTube's own Skip button (js/skip-ad.js).
  const skipAd = globalThis.__ytmdSkipAd?.look();
  return {
    id, title: meta?.title || data.title || '',
    artist: meta?.artist || data.author || '', album: meta?.album || '', links,
    // MediaSession can still describe the previous song after video_id changes.
    // Keep lookup metadata paired with the player data that supplied the ID.
    lyricsTitle: data.video_id === id ? data.title || '' : '',
    lyricsArtist: data.video_id === id ? data.author || '' : '',
    artwork: [...new Set(candidates)],
    discordArtwork,
    status: !video || video.ended ? 'Stopped' : video.paused ? 'Paused' : 'Playing',
    position: Number.isFinite(video?.currentTime) ? video.currentTime : 0,
    duration: Number.isFinite(video?.duration) ? video.duration : 0,
    volume: video?.volume ?? 1, available: !!video && !!id,
    seeking: !!video?.seeking,
    // Meant to play but waiting for data (the start of a song, a slow
    // network): the UI shows a loading ring. YouTube's state 3 is buffering.
    buffering: (!!video && !video.paused && !video.ended && video.readyState < 3) ||
      player?.getPlayerState?.() === 3,
    discordEnabled,
    signedIn: globalThis.ytcfg?.get?.('LOGGED_IN') === true,
    // Until ytcfg is filled in, LOGGED_IN is missing and signedIn means nothing.
    signInKnown: typeof globalThis.ytcfg?.get?.('LOGGED_IN') === 'boolean',
    repeat: queueState?.repeatMode || 'NONE',
    shuffle: !!queueState?.shuffleEnabled,
    like: bar?.querySelector('ytmusic-like-button-renderer')?.getAttribute('like-status') || 'INDIFFERENT',
    queueKey,
    // Audio only (app.rs keep_audio_only puts these right): the store's
    // audio-only flag, Song (ATV) or Video (OMV) mode, and the quality of
    // whatever video plays anyway.
    audioOnly: appState?.player?.audioOnly === true,
    contentMode: queueState?.playbackContentMode || '',
    // The playing item has a song version beside its video (its queue
    // entry is a wrapper holding both): only then can Song mode switch to it.
    hasSongVersion: !!document.querySelector('ytmusic-player-queue-item[selected]')
      ?.closest('ytmusic-playlist-panel-video-wrapper-renderer'),
    quality: player?.getPlaybackQuality?.() || '',
    // An ad is playing: YouTube's player marks itself while it does.
    ad: !!player?.classList?.contains('ad-showing'),
    // YouTube offers to skip it, and what that looked like, for the log.
    adSkip: skipAd?.skip === true,
    adLog: skipAd?.notes || [],
    // Debug builds: who changed the volume since the last poll (js/volume-log.js).
    volumeLog: globalThis.__ytmdVolumeLog?.() || [],
    // What plugins' page scripts did since the last poll (js/plugins.js).
    pluginLog: globalThis.__ytmdPlugins?.take() || []
  };
})()
