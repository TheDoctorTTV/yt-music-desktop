(() => {
  const video = document.querySelector('video');
  const player = document.querySelector('#movie_player');
  const data = player?.getVideoData?.() || {};
  const meta = navigator.mediaSession?.metadata;
  const id = data.video_id || new URL(location.href).searchParams.get('v') || '';
  const thumbs = [...(meta?.artwork || [])].sort((a,b) =>
    (parseInt(b.sizes) || 0) - (parseInt(a.sizes) || 0)).map(x => x.src);
  const cover = document.querySelector('ytmusic-player-bar img');
  const lyricsTab = document.querySelector(
    'ytmusic-tab-renderer[page-type="MUSIC_PAGE_TYPE_TRACK_LYRICS"], ' +
    '#tab-renderer[page-type="MUSIC_PAGE_TYPE_TRACK_LYRICS"]');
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
  return {
    id, title: meta?.title || data.title || '',
    artist: meta?.artist || data.author || '', album: meta?.album || '',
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
    discordEnabled,
    lyricsSource: document.querySelector('#ytmd-lyrics-source')?.value || 'auto',
    lyricsOpen: !!lyricsTab?.getClientRects?.().length ||
      !!document.querySelector('#ytmd-standalone-panel[data-open]'),
    // Set by shortcuts.js on Ctrl+Q.
    quit: globalThis.__ytmdQuitRequested === true
  };
})()
