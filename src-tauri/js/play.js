// Plays a watch endpoint in the hidden engine page's own player. src/api.rs
// puts this file in front of `__ytmdPlay({...})`.
//
// YouTube Music's app handles "yt-navigate" itself: a watch endpoint starts
// playing in place, without reloading the page. Without the app element
// (the page is still starting), load the watch page instead.
globalThis.__ytmdPlay ??= (endpoint) => {
  const app = document.querySelector("ytmusic-app");
  if (app) {
    app.dispatchEvent(new CustomEvent("yt-navigate", { bubbles: true, composed: true, detail: { endpoint } }));
    return "navigate";
  }
  const watch = endpoint.watchEndpoint || endpoint.watchPlaylistEndpoint || {};
  const url = new URL("/watch", location.origin);
  if (watch.videoId) url.searchParams.set("v", watch.videoId);
  if (watch.playlistId) url.searchParams.set("list", watch.playlistId);
  location.href = url.href;
  return "load";
};
