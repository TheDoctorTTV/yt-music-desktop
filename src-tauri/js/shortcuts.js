// Keyboard shortcuts while the menu bar is hidden: F5 reloads, Alt+Left goes
// back, Ctrl+Q quits (picked up by the next player poll in app.rs).
(() => {
  if (window.__ytmdNativeShortcuts || window.__ytmdShortcuts) return;
  window.__ytmdShortcuts = true;
  window.addEventListener('keydown', event => {
    if (event.key === 'F5' && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      location.reload();
    } else if (event.altKey && event.key === 'ArrowLeft') {
      event.preventDefault();
      history.back();
    } else if (event.ctrlKey && !event.altKey && event.key.toLowerCase() === 'q') {
      event.preventDefault();
      window.__ytmdQuitRequested = true;
    }
  }, true);
})();
