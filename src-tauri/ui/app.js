/* YouTube Music Desktop: custom UI.
 *
 * Talks to Rust only: invoke(...) for commands (src/commands.rs) and
 * listen(...) for events. Events:
 *   player-state   every 500 ms, the engine's player snapshot (src/player.rs)
 *   queue          the engine's queue changed (src/music.rs Queue): Up next
 *   engine-status  { status: "loading" | "ready", signedIn: bool | null }
 *                  (signedIn comes from the API config first, then the engine page)
 *   account-changed  switched to another account (still signed in)
 * Music data comes from browse / browse_more (src/music.rs shapes: Page,
 * Shelf, Item) and play starts something in the hidden engine.
 *   log-line       a new console line (debug builds only)
 */
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

/* ================================================================ icons
   Tabler Icons (outline), MIT license, (c) 2020-2026 Paweł Kuna,
   https://github.com/tabler/tabler-icons. Each is pasted as its inner paths
   (24×24, stroke-based); size and stroke come from style.css. To add one,
   copy the paths from icons/outline/<name>.svg in the Tabler repo. */
const ICONS = {
  home: '<path d="M5 12l-2 0l9 -9l9 9l-2 0"/><path d="M5 12v7a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-7"/><path d="M9 21v-6a2 2 0 0 1 2 -2h2a2 2 0 0 1 2 2v6"/>',
  compass: '<path d="M8 16l2 -6l6 -2l-2 6l-6 2"/><path d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2"/>',
  search: '<path d="M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0"/><path d="M21 21l-6 -6"/>',
  puzzle: '<path d="M4 7h3a1 1 0 0 0 1 -1v-1a2 2 0 0 1 4 0v1a1 1 0 0 0 1 1h3a1 1 0 0 1 1 1v3a1 1 0 0 0 1 1h1a2 2 0 0 1 0 4h-1a1 1 0 0 0 -1 1v3a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-1a2 2 0 0 0 -4 0v1a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1h1a2 2 0 0 0 0 -4h-1a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1"/>',
  settings: '<path d="M10.325 4.317c.426 -1.756 2.924 -1.756 3.35 0a1.724 1.724 0 0 0 2.573 1.066c1.543 -.94 3.31 .826 2.37 2.37a1.724 1.724 0 0 0 1.065 2.572c1.756 .426 1.756 2.924 0 3.35a1.724 1.724 0 0 0 -1.066 2.573c.94 1.543 -.826 3.31 -2.37 2.37a1.724 1.724 0 0 0 -2.572 1.065c-.426 1.756 -2.924 1.756 -3.35 0a1.724 1.724 0 0 0 -2.573 -1.066c-1.543 .94 -3.31 -.826 -2.37 -2.37a1.724 1.724 0 0 0 -1.065 -2.572c-1.756 -.426 -1.756 -2.924 0 -3.35a1.724 1.724 0 0 0 1.066 -2.573c-.94 -1.543 .826 -3.31 2.37 -2.37c1 .608 2.296 .07 2.572 -1.065"/><path d="M9 12a3 3 0 1 0 6 0a3 3 0 0 0 -6 0"/>',
  info: '<path d="M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0"/><path d="M12 9h.01"/><path d="M11 12h1v4h1"/>',
  menu: '<path d="M4 6l16 0"/><path d="M4 12l16 0"/><path d="M4 18l16 0"/>', // Tabler's menu-2
  users: '<path d="M5 7a4 4 0 1 0 8 0a4 4 0 1 0 -8 0"/><path d="M3 19a4 4 0 0 1 4 -4h4a4 4 0 0 1 4 4a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/><path d="M18 15.15a4 4 0 0 1 3 3.85a2 2 0 0 1 -2 2h-1"/>',
  login: '<path d="M15 8v-2a2 2 0 0 0 -2 -2h-7a2 2 0 0 0 -2 2v12a2 2 0 0 0 2 2h7a2 2 0 0 0 2 -2v-2"/><path d="M21 12h-13l3 -3"/><path d="M11 15l-3 -3"/>',
  logout: '<path d="M14 8v-2a2 2 0 0 0 -2 -2h-7a2 2 0 0 0 -2 2v12a2 2 0 0 0 2 2h7a2 2 0 0 0 2 -2v-2"/><path d="M9 12h12l-3 -3"/><path d="M18 15l3 -3"/>',
  bug: '<path d="M9 9v-1a3 3 0 0 1 6 0v1"/><path d="M8 9h8a6 6 0 0 1 1 3v3a5 5 0 0 1 -10 0v-3a6 6 0 0 1 1 -3"/><path d="M3 13l4 0"/><path d="M17 13l4 0"/><path d="M12 20l0 -6"/><path d="M4 19l3.35 -2"/><path d="M20 19l-3.35 -2"/><path d="M4 7l3.75 2.4"/><path d="M20 7l-3.75 2.4"/>',
  music: '<path d="M9 18v-12l12 -2v12"/><path d="M6 21a3 3 0 1 0 0 -6a3 3 0 0 0 0 6M18 19a3 3 0 1 0 0 -6a3 3 0 0 0 0 6"/>',
  play: '<path d="M7 4v16l13 -8l-13 -8"/>',
  pause: '<path d="M6 6a1 1 0 0 1 1 -1h2a1 1 0 0 1 1 1v12a1 1 0 0 1 -1 1h-2a1 1 0 0 1 -1 -1v-12"/><path d="M14 6a1 1 0 0 1 1 -1h2a1 1 0 0 1 1 1v12a1 1 0 0 1 -1 1h-2a1 1 0 0 1 -1 -1v-12"/>',
  previous: '<path d="M20 5v14l-12 -7l12 -7"/><path d="M4 5v14"/>',
  next: '<path d="M4 5v14l12 -7l-12 -7"/><path d="M20 5v14"/>',
  // The speaker follows the volume: volume-off (muted), volume (low, one
  // wave, Tabler's volume-2), volume-high (two waves, Tabler's volume).
  "volume-high": '<path d="M15 8a5 5 0 0 1 0 8"/><path d="M17.7 5a9 9 0 0 1 0 14"/><path d="M6 15h-2a1 1 0 0 1 -1 -1v-4a1 1 0 0 1 1 -1h2l3.5 -4.5a.8 .8 0 0 1 1.5 .5v14a.8 .8 0 0 1 -1.5 .5l-3.5 -4.5"/>',
  volume: '<path d="M15 8a5 5 0 0 1 0 8"/><path d="M6 15h-2a1 1 0 0 1 -1 -1v-4a1 1 0 0 1 1 -1h2l3.5 -4.5a.8 .8 0 0 1 1.5 .5v14a.8 .8 0 0 1 -1.5 .5l-3.5 -4.5"/>',
  // One speaker whose waves and ✕ fade in and out with the level (the
  // player bar's mute button), instead of swapping between three icons.
  "volume-levels": '<path d="M6 15h-2a1 1 0 0 1 -1 -1v-4a1 1 0 0 1 1 -1h2l3.5 -4.5a.8 .8 0 0 1 1.5 .5v14a.8 .8 0 0 1 -1.5 .5l-3.5 -4.5"/><path class="vw1" d="M15 8a5 5 0 0 1 0 8"/><path class="vw2" d="M17.7 5a9 9 0 0 1 0 14"/><path class="vx" d="M16 10l4 4m0 -4l-4 4"/>',
  "volume-off": '<path d="M6 15h-2a1 1 0 0 1 -1 -1v-4a1 1 0 0 1 1 -1h2l3.5 -4.5a.8 .8 0 0 1 1.5 .5v14a.8 .8 0 0 1 -1.5 .5l-3.5 -4.5"/><path d="M16 10l4 4m0 -4l-4 4"/>',
  repeat: '<path d="M4 12v-3a3 3 0 0 1 3 -3h13m-3 -3l3 3l-3 3"/><path d="M20 12v3a3 3 0 0 1 -3 3h-13m3 3l-3 -3l3 -3"/>',
  "repeat-once": '<path d="M4 12v-3a3 3 0 0 1 3 -3h13m-3 -3l3 3l-3 3"/><path d="M20 12v3a3 3 0 0 1 -3 3h-13m3 3l-3 -3l3 -3"/><path d="M11 11l1 -1v4"/>',
  shuffle: '<path d="M18 4l3 3l-3 3"/><path d="M18 20l3 -3l-3 -3"/><path d="M3 7h3a5 5 0 0 1 5 5a5 5 0 0 0 5 5h5"/><path d="M21 7h-5a4.978 4.978 0 0 0 -3 1m-4 8a4.984 4.984 0 0 1 -3 1h-3"/>',
  "thumb-up": '<path d="M7 11v8a1 1 0 0 1 -1 1h-2a1 1 0 0 1 -1 -1v-7a1 1 0 0 1 1 -1h3a4 4 0 0 0 4 -4v-1a2 2 0 0 1 4 0v5h3a2 2 0 0 1 2 2l-1 5a2 3 0 0 1 -2 2h-7a3 3 0 0 1 -3 -3"/>',
  "thumb-down": '<path d="M7 13v-8a1 1 0 0 0 -1 -1h-2a1 1 0 0 0 -1 1v7a1 1 0 0 0 1 1h3a4 4 0 0 1 4 4v1a2 2 0 0 0 4 0v-5h3a2 2 0 0 0 2 -2l-1 -5a2 3 0 0 0 -2 -2h-7a3 3 0 0 0 -3 3"/>',
  "chevron-up": '<path d="M6 15l6 -6l6 6"/>',
  history: '<path d="M12 8l0 4l2 2"/><path d="M3.05 11a9 9 0 1 1 .5 4m-.5 5v-5h5"/>',
  "chevron-down": '<path d="M6 9l6 6l6 -6"/>',
  // Right-click menu entries.
  "playlist-add": '<path d="M19 8h-14"/><path d="M5 12h9"/><path d="M11 16h-6"/><path d="M15 16h6"/><path d="M18 13v6"/>',
  link: '<path d="M9 15l6 -6"/><path d="M11 6l.463 -.536a5 5 0 0 1 7.071 7.072l-.534 .464"/><path d="M13 18l-.397 .534a5.068 5.068 0 0 1 -7.127 0a4.972 4.972 0 0 1 0 -7.071l.524 -.463"/>',
  pin: '<path d="M15 4.5l-4 4l-4 1.5l-1.5 1.5l7 7l1.5 -1.5l1.5 -4l4 -4"/><path d="M9 15l-4.5 4.5"/><path d="M14.5 4l5.5 5.5"/>',
  book: '<path d="M3 19a9 9 0 0 1 9 0a9 9 0 0 1 9 0"/><path d="M3 6a9 9 0 0 1 9 0a9 9 0 0 1 9 0"/><path d="M3 6l0 13"/><path d="M12 6l0 13"/><path d="M21 6l0 13"/>',
  bookmark: '<path d="M18 7v14l-6 -4l-6 4v-14a4 4 0 0 1 4 -4h4a4 4 0 0 1 4 4z"/>',
  ban: '<path d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0"/><path d="M5.7 5.7l12.6 12.6"/>',
  "user-plus": '<path d="M8 7a4 4 0 1 0 8 0a4 4 0 0 0 -8 0"/><path d="M16 19h6"/><path d="M19 16v6"/><path d="M6 21v-2a4 4 0 0 1 4 -4h4"/>',
  check: '<path d="M5 12l5 5l10 -10"/>',
  folder: '<path d="M5 4h4l3 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2"/>',
  heart: '<path d="M19.5 12.572l-7.5 7.428l-7.5 -7.428a5 5 0 1 1 7.5 -6.566a5 5 0 1 1 7.5 6.572"/>',
  "circle-check": '<path d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0"/><path d="M9 12l2 2l4 -4"/>',
  message: '<path d="M3 20l1.3 -3.9c-2.324 -3.437 -1.426 -7.872 2.1 -10.374c3.526 -2.501 8.59 -2.296 11.845 .48c3.255 2.777 3.695 7.266 1.029 10.501c-2.666 3.235 -7.615 4.215 -11.574 2.293l-4.7 1"/>',
  refresh: '<path d="M20 11a8.1 8.1 0 0 0 -15.5 -2m-.5 -4v4h4"/><path d="M4 13a8.1 8.1 0 0 0 15.5 2m.5 4v-4h-4"/>',
  "chevron-left": '<path d="M15 6l-6 6l6 6"/>',
  "chevron-right": '<path d="M9 6l6 6l-6 6"/>',
  x: '<path d="M18 6l-12 12"/><path d="M6 6l12 12"/>',
  "arrow-left": '<path d="M5 12l14 0"/><path d="M5 12l6 6"/><path d="M5 12l6 -6"/>',
  radio: '<path d="M18.364 19.364a9 9 0 1 0 -12.728 0"/><path d="M15.536 16.536a5 5 0 1 0 -7.072 0"/><path d="M11 13a1 1 0 1 0 2 0a1 1 0 1 0 -2 0"/>',
  alert: '<path d="M12 9v4"/><path d="M10.363 3.591l-8.106 13.534a1.914 1.914 0 0 0 1.636 2.871h16.214a1.914 1.914 0 0 0 1.636 -2.87l-8.106 -13.536a1.914 1.914 0 0 0 -3.274 0z"/><path d="M12 16h.01"/>',
  user: '<path d="M8 7a4 4 0 1 0 8 0a4 4 0 0 0 -8 0"/><path d="M6 21v-2a4 4 0 0 1 4 -4h4a4 4 0 0 1 4 4v2"/>',
  disc: '<path d="M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0"/><path d="M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0"/><path d="M7 12a5 5 0 0 1 5 -5"/><path d="M12 17a5 5 0 0 0 5 -5"/>',
  playlist: '<path d="M11 17a3 3 0 1 0 6 0a3 3 0 0 0 -6 0"/><path d="M17 17v-13h4"/><path d="M13 5h-10"/><path d="M3 9l10 0"/><path d="M9 13h-6"/>',
  github: '<path d="M9 19c-4.3 1.4 -4.3 -2.5 -6 -3m12 5v-3.5c0 -1 .1 -1.4 -.5 -2c2.8 -.3 5.5 -1.4 5.5 -6a4.6 4.6 0 0 0 -1.3 -3.2a4.2 4.2 0 0 0 -.1 -3.2s-1.1 -.3 -3.5 1.3a12.3 12.3 0 0 0 -6.2 0c-2.4 -1.6 -3.5 -1.3 -3.5 -1.3a4.2 4.2 0 0 0 -.1 3.2a4.6 4.6 0 0 0 -1.3 3.2c0 4.6 2.7 5.7 5.5 6c-.6 .6 -.6 1.2 -.5 2v3.5"/>',
};
const svg = (name) => `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name] || ""}</svg>`;
function drawIcon(el, name) {
  el.dataset.icon = name;
  el.innerHTML = svg(name);
}
const drawIcons = (root = document) => $$("[data-icon]", root).forEach((el) => drawIcon(el, el.dataset.icon));

/* ================================================================ state */
const THEMES = [
  ["amethyst", "Amethyst"], ["cobalt", "Cobalt"], ["ruby", "Ruby"], ["graphite", "Graphite"], ["evergreen", "Evergreen"],
  ["lagoon", "Lagoon"], ["amber", "Amber"], ["rose", "Rose"], ["ember", "Ember"], ["midnight", "Midnight"],
  ["oled", "OLED"],
];
// debug is null until app_info answers; dlog sends lines until then.
let info = { version: "", debug: null, os: "" };
let settings = { theme: "amethyst", sidebar: "left", discord: false };
let engine = { status: "loading", signedIn: null };
let player = null;
let seeking = false;

const fmtTime = (s) => {
  if (!Number.isFinite(s) || s < 0) s = 0;
  s = Math.floor(s);
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, r = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${r}` : `${m}:${r}`;
};
const setFill = (range) => {
  const max = Number(range.max) || 0;
  const p = max > 0 ? (Number(range.value) - Number(range.min)) / (max - Number(range.min)) * 100 : 0;
  range.style.setProperty("--p", `${Math.max(0, Math.min(100, p))}%`);
};
const call = (cmd, args) => invoke(cmd, args).catch((e) => { console.warn(cmd, e); dlog(`${cmd} failed: ${e}`, "WARN"); });

/* Debug builds: a line in the app's log (Debug page console and terminal),
   prefixed "UI:". Release builds only keep the warnings (debug_log too).
   `ms()` is milliseconds since this page started loading. */
const ms = () => Math.round(performance.now());
function dlog(message, level = "INFO") {
  if (info.debug === false && level !== "WARN") return;
  invoke("debug_log", { level, message }).catch(() => {});
}
dlog(`script started at ${ms()} ms`);
window.addEventListener("error", (e) => dlog(`error: ${e.message} at ${e.filename}:${e.lineno}`, "WARN"));
window.addEventListener("unhandledrejection", (e) => dlog(`unhandled rejection: ${e.reason}`, "WARN"));
document.addEventListener("DOMContentLoaded", () => dlog(`DOMContentLoaded at ${ms()} ms`));

/* ================================================================ navigation
   The pages are the [data-page] buttons: the music ones in the sidebar, the
   app's own (Plugins, Settings, About, Debug) in the profile menu. */
/** The pill behind the sidebar's active item; gone while a page from the profile menu is open. */
function placeIndicator(animate = true) {
  const ind = $("#nav-ind");
  const active = $(".nav-item.active");
  if (!active) { ind.classList.remove("ready"); return; }
  if (!ind.classList.contains("ready")) animate = false; // it fades in where it belongs
  if (!animate) ind.style.transition = "none";
  ind.style.top = `${active.offsetTop}px`;
  ind.style.height = `${active.offsetHeight}px`;
  if (!animate) { ind.offsetHeight; ind.style.transition = ""; }
  ind.classList.add("ready");
}

let currentPage = "home";

function showPage(name) {
  const item = $(`[data-page="${name}"]`);
  if (!item || item.hidden) return;
  currentPage = name;
  more = null;
  views.length = 0; // the sidebar always starts fresh, without Back history
  $$("[data-page]").forEach((b) => b.classList.toggle("active", b === item));
  $("#me-btn").classList.toggle("active", $("#me-menu").contains(item));
  showSection(`page-${name}`);
  item.classList.remove("pop"); item.offsetWidth; item.classList.add("pop");
  placeIndicator();
  if (FEEDS[name]) loadFeed(name);
  if (name === "plugins") refreshPlugins();
  if (name === "settings") { loadYtSettings(); loadStartup(); }
}

function showSection(id) {
  $$(".page").forEach((p) => p.classList.toggle("active", p.id === id));
  $("#main").scrollTop = 0;
}

/** The ☰ button: the whole sidebar or just its icons. Remembered in
    localStorage, where index.html's <head> reads it before the first frame. */
function wireSidebar() {
  const root = document.documentElement;
  const button = $("#nav-toggle");
  const show = () => {
    const collapsed = root.hasAttribute("data-collapsed");
    button.title = collapsed ? "Expand sidebar" : "Collapse sidebar";
    button.setAttribute("aria-label", button.title);
    button.setAttribute("aria-expanded", String(!collapsed));
    // Without the words, each icon says what it is when you point at it.
    $$(".nav-item").forEach((b) => { b.title = collapsed ? b.textContent.trim() : ""; });
  };
  button.addEventListener("click", () => {
    localStorage.setItem("sidebar-collapsed", root.toggleAttribute("data-collapsed") ? "1" : "0");
    show();
  });
  show();
}

/* ================================================================ settings */
function applySettings() {
  document.documentElement.dataset.theme = settings.theme;
  document.documentElement.dataset.side = settings.sidebar;
  $$(".swatch").forEach((c) => c.classList.toggle("sel", c.dataset.pick === settings.theme));
  $("#theme-name").textContent = THEMES.find(([id]) => id === settings.theme)?.[1] ?? "";
  $("#set-sidebar").value = settings.sidebar;
  $("#set-discord").checked = settings.discord;
  renderChannel();
  renderStartup();
  $("#set-reduce-motion").checked = !!settings.reduceMotion;
  $("#set-reduce-transparency").checked = !!settings.reduceTransparency;
  document.body.classList.toggle("reduce-motion", reduceMotion());
  document.body.classList.toggle("reduce-transparency", !!settings.reduceTransparency);
  requestAnimationFrame(() => placeIndicator(false));
}

/* Settings → General: the tray, and starting with the system. The latter is
   the system's own setting, so it's asked for again whenever the page opens. */
let startup = { tray: false, autostart: false };

function renderStartup() {
  const noTray = "Your desktop isn't showing a tray icon for the app right now.";
  const draw = (id, on, usable, tip) => {
    const input = $(id);
    input.checked = on;
    input.disabled = !usable;
    input.closest(".check").dataset.tip = tip;
  };
  draw("#set-close-to-tray", !!settings.closeToTray, startup.tray, startup.tray
    ? "The window's X hides the app in the tray instead of quitting, and the music keeps playing. To quit, use the tray icon's menu or Ctrl+Q."
    : noTray);
  draw("#set-autostart", startup.autostart, true, "Opens the app when you log in to your computer.");
  draw("#set-start-minimized", !!settings.startMinimized, startup.tray && startup.autostart,
    !startup.tray ? noTray : startup.autostart
      ? "When it starts with the system, it stays in the tray until you click the icon."
      : "Only for when the app starts with the system: turn that on first.");
}

async function loadStartup() {
  const now = await call("startup");
  if (now) { startup = now; renderStartup(); }
}

async function setAutostart(on) {
  try {
    startup = await invoke("set_autostart", { on });
  } catch (e) {
    toast(String(e), true);
  }
  renderStartup(); // failed: the switch as it really is
}

async function saveSettings(change) {
  settings = { ...settings, ...change };
  applySettings();
  try {
    settings = await invoke("set_settings", { settings });
    applySettings();
  } catch (e) {
    console.warn("set_settings", e);
  }
}

function buildThemeGrid() {
  $("#theme-grid").innerHTML = THEMES.map(([id, name]) => `
    <button class="swatch" data-theme="${id}" data-pick="${id}">
      <span class="b1"></span><span class="b2"></span><span class="lbl">${name}</span>
    </button>`).join("");
  $("#theme-grid").addEventListener("click", (e) => {
    const s = e.target.closest("[data-pick]");
    if (s) saveSettings({ theme: s.dataset.pick });
  });
}

/** Settings cards: slide open and shut, and remember which are open. */
function wireSettings() {
  const cards = $$("#page-settings details.card");
  const open = JSON.parse(localStorage.getItem("settings-open") || "null");
  cards.forEach((d) => {
    if (open) d.open = open.includes(d.dataset.card);
    d.addEventListener("toggle", () =>
      localStorage.setItem("settings-open", JSON.stringify(cards.filter((x) => x.open).map((x) => x.dataset.card))));
    animateDetails(d);
  });
  $$(".select-wrap select").forEach(enhanceSelect);
  $("#set-sidebar").addEventListener("change", (e) => saveSettings({ sidebar: e.target.value }));
  $("#set-discord").addEventListener("change", (e) => saveSettings({ discord: e.target.checked }));
  $("#set-reduce-motion").addEventListener("change", (e) => saveSettings({ reduceMotion: e.target.checked }));
  $("#set-reduce-transparency").addEventListener("change", (e) => saveSettings({ reduceTransparency: e.target.checked }));
  $("#set-close-to-tray").addEventListener("change", (e) => saveSettings({ closeToTray: e.target.checked }));
  $("#set-autostart").addEventListener("change", (e) => setAutostart(e.target.checked));
  $("#set-start-minimized").addEventListener("change", (e) => saveSettings({ startMinimized: e.target.checked }));
  systemReduceMotion.addEventListener("change", applySettings);
}

/* ================================================================ YouTube Music's settings
   Settings → YouTube Music: settings saved on the account (yt_settings.rs),
   so only when signed in. Loaded each time the page opens, as they can
   change on another device. A change shows at once, and what YouTube
   answers with replaces it. */
let yt = null; // the settings, once loaded
let ytError = "";
let ytSaving = null; // { id, value } on its way
let ytTurn = 0; // answers to anything but the last request are dropped
let ytAnswer = null; // the open question's callback

function renderYtSettings() {
  $("#yt-card").hidden = engine.signedIn !== true;
  const now = (s) => (ytSaving?.id === s.id ? ytSaving.value : s.value);
  const row = (s) => {
    if (s.kind === "choice") {
      const select = h("select", { class: "input", disabled: !!ytSaving, onchange: (e) => changeYt(s, e.target.value) },
        s.options.map((o) => h("option", { value: o.value, selected: o.value === now(s) }, o.text ? `${o.name} (${o.text})` : o.name)));
      const field = h("div", { class: "field" }, h("label", {}, s.title), h("div", { class: "select-wrap" }, select));
      enhanceSelect(select);
      return field;
    }
    return h("label", { class: "check", "data-tip": s.text || null },
      h("input", { type: "checkbox", checked: now(s) === "on", disabled: !!ytSaving, onchange: (e) => changeYt(s, e.target.checked ? "on" : "off") }),
      h("span"), s.title);
  };
  const buttons = (yt || []).filter((s) => s.kind === "button");
  if (openDropdown && $("#yt-settings").contains(openDropdown.sel)) openDropdown.close(false);
  $("#yt-settings").replaceChildren(...(yt ? [
    h("div", { class: "set-list" }, yt.filter((s) => s.kind !== "button").map(row)),
    buttons.length > 0 && h("div", { class: "row-buttons" }, buttons.map((s) =>
      h("button", { class: "btn outline small", disabled: !!ytSaving, onclick: () => changeYt(s, "run") }, s.title))),
    !yt.length && h("p", { class: "hint" }, "YouTube Music didn't list any settings this app knows."),
  ].filter(Boolean) : ytError ? [
    h("p", { class: "hint" }, `Couldn't load them: ${ytError}`),
    h("div", { class: "row-buttons" }, h("button", { class: "btn outline small", onclick: () => { ytError = ""; loadYtSettings(); } }, "Try again")),
  ] : [h("p", { class: "hint" }, "Loading…")]));
}

async function loadYtSettings() {
  if (engine.signedIn !== true || ytSaving) return;
  const turn = ++ytTurn;
  if (!yt) renderYtSettings();
  let list = null, error = "";
  try { list = await invoke("yt_settings"); } catch (e) { error = String(e); }
  if (turn !== ytTurn) return;
  ytError = error;
  // Only redrawn when something changed: that would close an open dropdown.
  if (list && JSON.stringify(list) === JSON.stringify(yt)) return;
  if (list) yt = list;
  renderYtSettings();
}

/** A control was used: YouTube's question first, where it has one. */
function changeYt(setting, value) {
  const question = setting.options.find((o) => o.value === value)?.confirm;
  if (!question) return saveYt(setting, value);
  askYt(question, (yes) => (yes ? saveYt(setting, value) : renderYtSettings()));
}

async function saveYt(setting, value) {
  const turn = ++ytTurn;
  ytSaving = { id: setting.id, value };
  renderYtSettings();
  let list = null, error = "";
  try { list = await invoke("set_yt_setting", { id: setting.id, value }); } catch (e) { error = String(e); }
  if (turn !== ytTurn) return; // signed out meanwhile
  ytSaving = null;
  if (list) yt = list;
  renderYtSettings();
  if (error) {
    toast(`Couldn't change it: ${error}`, true);
    loadYtSettings();
    return;
  }
  toast(setting.kind === "button" ? "Done" : "Saved to your YouTube account");
  // What these pages show may be different now.
  FEEDS.history.loaded = false;
  FEEDS.library.loaded = false;
}

function askYt(question, answer) {
  $("#ask-title").textContent = question.title;
  $("#ask-text").textContent = question.text;
  $("#ask-yes").textContent = question.yes;
  $("#ask-no").textContent = question.no;
  ytAnswer = answer;
  morphOpen($("#ask-modal"), null);
  $("#ask-no").focus();
}

function answerYt(yes) {
  const answer = ytAnswer;
  ytAnswer = null;
  morphClose($("#ask-modal"));
  answer?.(yes);
}

/** Signed in, out, or to another account: nothing of the last one stays. */
function resetYtSettings() {
  ytTurn++;
  yt = null; ytError = ""; ytSaving = null;
  if (ytAnswer) { ytAnswer = null; morphClose($("#ask-modal")); }
  renderYtSettings();
  if (currentPage === "settings") loadYtSettings();
}

function wireYtSettings() {
  const modal = $("#ask-modal");
  $("#ask-yes").addEventListener("click", () => answerYt(true));
  $("#ask-no").addEventListener("click", () => answerYt(false));
  modal.addEventListener("click", (e) => { if (e.target === modal) answerYt(false); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && ytAnswer) { e.preventDefault(); e.stopPropagation(); answerYt(false); }
  }, true);
}

/* ================================================================ plugins
   The Plugins page. The folder is read again whenever the page opens or you
   come back to the window on it, so a new plugin or an edited style.css
   shows up without a restart. A page script (page.js) runs in the
   engine: switching it on asks first, and takes a restart. */
let pluginsShown = "";
let pluginAsking = ""; // the plugin whose page script warning is open

function renderPlugins(list) {
  // Only when something changed: redrawing under the pointer would lose a click.
  const now = JSON.stringify([list, pluginAsking]);
  if (now === pluginsShown) return;
  pluginsShown = now;
  setPluginCss(list.plugins.filter((p) => p.css !== null).map((p) => [p.id, p.css]));
  $("#plugins-safe").hidden = !list.safeMode;
  $("#plugin-list").replaceChildren(...(list.plugins.length ? list.plugins.map((p) => h("div", { class: "plugin" },
    h("label", { class: "check" },
      // A broken one can still be switched off.
      h("input", { type: "checkbox", checked: p.enabled, disabled: !!p.error && !p.enabled, onchange: (e) => pluginSwitched(p, e.target.checked, list) }),
      h("span"), p.name),
    h("div", { class: "plugin-by" }, [p.version, p.author && `by ${p.author}`].filter(Boolean).join(" ")),
    p.description && h("div", { class: "plugin-about" }, p.description),
    p.error && h("div", { class: "plugin-error" }, `Can't be used: ${p.error}`),
    pluginAsking === p.id && !p.enabled && h("div", { class: "plugin-ask" },
      h("p", {}, "This plugin runs a script on YouTube Music's page. It can act as your YouTube account. Only turn it on if you trust the author."),
      h("div", { class: "row-buttons" },
        h("button", { class: "btn primary small", onclick: () => switchPlugin(p.id, true, true) }, "Turn on"),
        h("button", { class: "btn outline small", onclick: () => { pluginAsking = ""; renderPlugins(list); } }, "Cancel"))),
    p.restart && !list.safeMode && h("div", { class: "plugin-restart" }, "Restart the app to apply its page script."),
  )) : [h("p", { class: "muted" }, "No plugins yet. Put each one in its own folder inside the plugins folder.")]));
}

async function refreshPlugins() {
  const list = await call("list_plugins");
  if (list) renderPlugins(list);
}

/** A plugin's switch was clicked: one with a page script asks first. */
function pluginSwitched(p, on, list) {
  if (!on || !p.page) return switchPlugin(p.id, on);
  pluginAsking = p.id;
  pluginsShown = ""; // draws the switch as off until the answer
  renderPlugins(list);
}

async function switchPlugin(id, on, allowScript = false) {
  pluginAsking = "";
  const list = await call("set_plugin", { id, on, allowScript });
  if (list) return renderPlugins(list);
  pluginsShown = ""; // failed: draw the switch as it really is
  refreshPlugins();
}

function wirePlugins() {
  $("#open-plugins").addEventListener("click", () => call("open_plugins"));
  window.addEventListener("focus", () => { if (currentPage === "plugins") refreshPlugins(); });
  refreshPlugins();
}

/* ================================================================ settings cards
   The Settings page layout, cards, dropdowns and their animations come
   from the SmartHome app (smartplugs/ui/app.js), kept the same on purpose. */
/* Reduce motion: the Accessibility setting, or the system's own preference.
   When on, animations become plain fades (motion(), swapIcon, the dialogs
   and the Now playing view here; body.reduce-motion in style.css). */
const systemReduceMotion = matchMedia("(prefers-reduced-motion: reduce)");
const reduceMotion = () => !!settings.reduceMotion || systemReduceMotion.matches;
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

/* Makes a <details> open and close with an animation. A <details> on its own
   shows or hides its content instantly, and CSS can't animate to
   height: auto in every webview we ship (WebKitGTK on Linux), so the
   summary click is taken over here:
   - opening: set `open` first (so the content exists), then animate the
     element's height from the closed height up to its full height.
   - closing: animate down to the summary's height and only clear `open`
     at the end; clearing it first would make the content vanish at once.
     `.closing` flips the arrow back straight away.
   The content fades and slides a little as well. A click mid-animation
   reverses from the current height. With reduced motion turned on, the
   browser's normal instant toggle is left alone. */
function animateDetails(d) {
  const sum = d.querySelector(":scope > summary");
  if (!sum) return;
  sum.addEventListener("click", (e) => {
    if (reduceMotion()) return;
    e.preventDefault();
    const opening = !d.open || d.classList.contains("closing");
    const start = d.offsetHeight; // includes a running animation
    d._anims?.forEach((a) => a.cancel());
    d.classList.toggle("closing", !opening);
    d.open = true;

    const cs = getComputedStyle(d);
    const edges = ["paddingTop", "paddingBottom", "borderTopWidth", "borderBottomWidth"]
      .reduce((n, k) => n + parseFloat(cs[k]), 0);
    const end = opening ? d.offsetHeight : sum.offsetHeight + edges;
    // Longer for taller content, within 240–460 ms.
    const duration = Math.min(460, 240 + Math.abs(end - start) * 0.4);
    const easing = "cubic-bezier(.2,.8,.2,1)";

    d.style.overflow = "hidden";
    const grow = d.animate([{ height: `${start}px` }, { height: `${end}px` }], { duration, easing });
    const content = [...d.children].filter((c) => c !== sum);
    const fades = content.map((c) => c.animate(
      opening
        ? [{ opacity: 0, transform: "translateY(-6px)" }, { opacity: 1, transform: "none" }]
        : [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(-6px)" }],
      { duration: opening ? duration : duration * 0.6, easing, fill: "forwards" },
    ));
    d._anims = [grow, ...fades];
    grow.onfinish = () => {
      d._anims.forEach((a) => a.cancel());
      d._anims = null;
      d.style.overflow = "";
      if (!opening) { d.open = false; d.classList.remove("closing"); }
    };
  });
}



/* ================================================================ dropdowns
   Every <select> in a .select-wrap gets a themed dropdown instead of the
   system one. The real <select> stays in the page, invisible, and is still
   the source of truth: the rest of the app keeps reading and setting
   .value, filling it with innerHTML and listening for "change", unchanged.

   - The button shows the selected option's text. It's kept in step with
     the select by wrapping that one select's value/selectedIndex setters,
     and by a MutationObserver for new options and `disabled`.
   - Picking an option selects it in the real select and fires
     "input" and "change" on it, like the system dropdown would.
   - The menu is built fresh from the select's options each time it opens,
     so lists filled later (protocols, versions) are always current.
   - It's added to <body> with position: fixed, so a scrolling sheet can't
     clip it. It opens below the button, or above if there's more room
     there, and unfolds from the button's edge (clip-path).
   - The select stays focusable for form validation (the editor's required
     Protocol), but is out of the tab order: the button takes its place.
   - Keys: ↓/↑ open it and move, Enter/Space pick, Esc/Tab close. Tapping
     outside, scrolling the page or resizing closes it. */

const SEL_VALUE = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value");
const SEL_INDEX = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "selectedIndex");
const DD_EASE = "cubic-bezier(.2,.9,.25,1)";
let openDropdown = null; // { sel, close } of the menu that's open

function enhanceSelect(sel) {
  const wrap = sel.parentElement;
  wrap.classList.add("dd");
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "input dd-btn";
  btn.setAttribute("aria-haspopup", "listbox");
  btn.setAttribute("aria-expanded", "false");
  const label = sel.closest(".field")?.querySelector("label")?.textContent;
  if (label) btn.setAttribute("aria-label", label);
  wrap.prepend(btn);
  sel.tabIndex = -1;
  sel.setAttribute("aria-hidden", "true");

  const sync = () => {
    const o = sel.selectedOptions[0];
    btn.textContent = o ? o.textContent : "";
    btn.classList.toggle("placeholder", !o || o.disabled); // e.g. "Choose…"
    btn.disabled = sel.disabled;
  };
  for (const [prop, d] of [["value", SEL_VALUE], ["selectedIndex", SEL_INDEX]]) {
    Object.defineProperty(sel, prop, {
      configurable: true,
      get() { return d.get.call(this); },
      set(v) { d.set.call(this, v); sync(); },
    });
  }
  new MutationObserver(sync).observe(sel, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["disabled"] });
  sel.addEventListener("change", sync);
  sel._ddSync = sync;

  btn.addEventListener("click", () => openDropdownMenu(sel, btn));
  btn.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    if (openDropdown?.sel !== sel) openDropdownMenu(sel, btn);
  });
  sync();
}

function openDropdownMenu(sel, btn) {
  if (openDropdown) {
    const same = openDropdown.sel === sel;
    openDropdown.close(false);
    if (same) return; // a second tap on the button closes it
  }
  const opts = [...sel.options].filter((o) => !o.disabled && !o.hidden);
  if (!opts.length || sel.disabled) return;
  const wrap = sel.parentElement;
  const motion = !reduceMotion();

  const menu = document.createElement("div");
  menu.className = "dd-menu";
  menu.setAttribute("role", "listbox");
  menu.innerHTML = opts.map((o, i) =>
    `<div class="dd-opt${o.selected ? " sel" : ""}" role="option" aria-selected="${o.selected}" data-i="${i}">${esc(o.textContent)}</div>`).join("");
  document.body.append(menu);

  // Below the button, or above when that has more room. Never off screen.
  const r = btn.getBoundingClientRect();
  menu.style.minWidth = `${r.width}px`;
  const below = innerHeight - r.bottom - 12, above = r.top - 12;
  const up = menu.offsetHeight > below && above > below;
  menu.style.maxHeight = `${Math.min(320, up ? above : below)}px`;
  menu.style.top = up ? `${r.top - 6 - menu.offsetHeight}px` : `${r.bottom + 6}px`;
  menu.style.left = `${Math.max(8, Math.min(r.left, innerWidth - menu.offsetWidth - 8))}px`;
  menu.style.transformOrigin = up ? "50% 100%" : "50% 0";

  const items = [...menu.children];
  let active = Math.max(0, opts.findIndex((o) => o.selected));
  const setActive = (i, scroll = true) => {
    active = (i + items.length) % items.length;
    items.forEach((el, k) => el.classList.toggle("active", k === active));
    if (scroll) items[active].scrollIntoView({ block: "nearest" });
  };
  setActive(active);

  wrap.classList.add("open");
  btn.setAttribute("aria-expanded", "true");
  if (motion) {
    menu.animate([
      { opacity: 0, transform: `translateY(${up ? 6 : -6}px) scale(.96)`, clipPath: up ? "inset(100% 0 0 0 round 16px)" : "inset(0 0 100% 0 round 16px)" },
      { opacity: 1, transform: "none", clipPath: "inset(0 0 0 0 round 16px)" },
    ], { duration: 240, easing: DD_EASE });
  }

  let closed = false;
  const close = (focus = true) => {
    if (closed) return;
    closed = true;
    openDropdown = null;
    wrap.classList.remove("open");
    btn.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", onDown, true);
    document.removeEventListener("keydown", onKey, true);
    window.removeEventListener("scroll", onScroll, true);
    window.removeEventListener("resize", onResize);
    if (focus) btn.focus({ preventScroll: true });
    if (!motion) { menu.remove(); return; }
    menu.style.pointerEvents = "none";
    menu.animate([
      { opacity: 1, transform: "none" },
      { opacity: 0, transform: `translateY(${up ? 4 : -4}px) scale(.98)` },
    ], { duration: 130, easing: "ease-in", fill: "forwards" }).onfinish = () => menu.remove();
  };
  const pick = (i) => {
    const o = opts[i];
    close();
    if (o.selected) return;
    o.selected = true;
    sel._ddSync();
    sel.dispatchEvent(new Event("input", { bubbles: true }));
    sel.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const onDown = (e) => { if (!menu.contains(e.target) && !btn.contains(e.target)) close(false); };
  const onScroll = (e) => { if (!menu.contains(e.target)) close(false); };
  const onResize = () => close(false);
  const onKey = (e) => {
    const k = e.key;
    if (k === "Escape") { e.preventDefault(); e.stopPropagation(); close(); }
    else if (k === "Tab") close(false);
    else if (k === "ArrowDown") { e.preventDefault(); setActive(active + 1); }
    else if (k === "ArrowUp") { e.preventDefault(); setActive(active - 1); }
    else if (k === "Home") { e.preventDefault(); setActive(0); }
    else if (k === "End") { e.preventDefault(); setActive(items.length - 1); }
    else if (k === "Enter" || k === " ") { e.preventDefault(); pick(active); }
  };
  menu.addEventListener("click", (e) => {
    const el = e.target.closest(".dd-opt");
    if (el) pick(Number(el.dataset.i));
  });
  menu.addEventListener("pointermove", (e) => {
    const el = e.target.closest(".dd-opt");
    if (el && Number(el.dataset.i) !== active) setActive(Number(el.dataset.i), false);
  });
  document.addEventListener("pointerdown", onDown, true);
  document.addEventListener("keydown", onKey, true);
  window.addEventListener("scroll", onScroll, true);
  window.addEventListener("resize", onResize);
  openDropdown = { sel, close };
}


/* ================================================================ account
   Bottom of the sidebar: your photo, or a person while signed out (with a
   Sign in button) or not known yet. Clicking it opens the profile menu: your
   name (from account/account_menu, app.rs), Switch profile, the app's own
   pages and Sign out. The pages are always there, signed in or not.
   Switch profile pops out the accounts to switch to; without brand accounts
   there are none, so it's left out. */
let account = null;
let switchingAccount = false;

/** The account's photo in `el`, or the first letter of its name without one
    (yet), or a person without a name. */
function paintPhoto(el, src, name) {
  if ((el.dataset.src || "") !== src) {
    el.dataset.src = src;
    el.style.backgroundImage = src ? `url("${src.replace(/"/g, "%22")}")` : "";
  }
  if (!src && !name) { drawIcon(el, "user"); return; }
  delete el.dataset.icon;
  el.textContent = src ? "" : name.trim().charAt(0).toUpperCase();
}

function renderAccount() {
  const known = engine.signedIn !== null;
  const signedIn = engine.signedIn === true;
  $("#sign-in").hidden = $("#me-sign-in").hidden = !known || signedIn;
  $("#me-who").hidden = $("#sign-out").hidden = !signedIn;

  const name = signedIn ? account?.name || "Your account" : "";
  $("#me-name").textContent = name;
  $("#me-handle").textContent = (signedIn && account?.handle) || "";
  [$("#me-photo"), $("#me-menu-photo")].forEach((el) => paintPhoto(el, (signedIn && account?.photo) || "", name));

  const others = (signedIn && account?.others) || [];
  $("#me-switch").hidden = !others.length;
  if (!others.length) closeProfiles();
  $("#me-profiles").replaceChildren(...others.map((other) => {
    const photo = h("span", { class: "me-photo" });
    paintPhoto(photo, other.photo, other.name);
    return h("button", { class: "me-row", role: "menuitem", title: `Switch to ${other.name}`, disabled: switchingAccount, onclick: () => switchAccount(other) },
      photo,
      h("span", { class: "me-text" },
        h("span", { class: "me-name" }, other.name),
        other.handle ? h("span", { class: "me-handle" }, other.handle) : null));
  }));
}

/** To a brand account or back to the main one. The engine reloads for it, so the music stops. */
async function switchAccount(to) {
  if (switchingAccount) return;
  switchingAccount = true;
  closeAccountMenu();
  renderAccount();
  toast(`Switching to ${to.name}…`);
  try {
    await invoke("switch_account", { authuser: to.authuser, pageId: to.pageId });
    toast(`Switched to ${to.name}`);
  } catch (e) {
    toast(String(e), true);
  } finally {
    switchingAccount = false;
    renderAccount();
  }
}

/** Opens the profile menu above your photo, kept inside the window. */
function openAccountMenu() {
  const menu = $("#me-menu");
  const at = $("#me-btn").getBoundingClientRect();
  menu.hidden = false;
  menu.style.left = `${Math.max(8, Math.min(at.left, innerWidth - menu.offsetWidth - 8))}px`;
  // Held at the bottom: it grows upwards if the account arrives while it's open.
  menu.style.bottom = `${innerHeight - at.top + 8}px`;
  menu.style.maxHeight = `${at.top - 16}px`;
  $("#me-btn").setAttribute("aria-expanded", "true");
}

function closeAccountMenu() {
  closeProfiles();
  $("#me-menu").hidden = true;
  $("#me-btn").setAttribute("aria-expanded", "false");
}

/** Pops the profiles out beside Switch profile: on the right, or on the left
    when there's no room (the sidebar on the right). */
function openProfiles() {
  const list = $("#me-profiles");
  if (!list.hidden || $("#me-menu").hidden) return; // the menu may have closed while the hover waited
  const menu = $("#me-menu").getBoundingClientRect();
  const row = $("#me-switch").getBoundingClientRect();
  list.style.maxHeight = `${menu.bottom - 8}px`;
  list.hidden = false;
  const right = menu.right + 6;
  list.style.left = `${right + list.offsetWidth + 8 <= innerWidth ? right : Math.max(8, menu.left - list.offsetWidth - 6)}px`;
  // Its first profile level with the row, but no lower than the menu.
  list.style.top = `${Math.max(8, Math.min(row.top - 7, menu.bottom - list.offsetHeight))}px`;
  $("#me-switch").setAttribute("aria-expanded", "true");
}

function closeProfiles() {
  $("#me-profiles").hidden = true;
  $("#me-switch").setAttribute("aria-expanded", "false");
}

function wireAccount() {
  const button = $("#me-btn"), menu = $("#me-menu"), profiles = $("#me-profiles"), switcher = $("#me-switch");
  const rows = (el) => $$("button", el).filter((b) => !b.hidden && !b.disabled);
  // A click from the keyboard (detail 0) moves on into what it opened.
  button.addEventListener("click", (e) => {
    if (!menu.hidden) { closeAccountMenu(); return; }
    openAccountMenu();
    if (!e.detail) rows(menu)[0]?.focus();
  });
  switcher.addEventListener("click", (e) => {
    openProfiles();
    if (!e.detail) rows(profiles)[0]?.focus();
  });
  $("#sign-in").addEventListener("click", () => call("sign_in"));
  $("#me-sign-in").addEventListener("click", () => { closeAccountMenu(); call("sign_in"); });
  $("#sign-out").addEventListener("click", () => { closeAccountMenu(); call("sign_out"); });
  $$("[data-page]", menu).forEach((b) => b.addEventListener("click", closeAccountMenu));

  // Pointing at Switch profile pops the profiles out; pointing at another row
  // puts them away. Both wait a moment, so crossing a row on the way to the
  // profiles doesn't close them.
  let timer = 0;
  menu.addEventListener("pointerover", (e) => {
    if (e.pointerType !== "mouse") return;
    clearTimeout(timer);
    const row = e.target.closest("button");
    if (row) timer = setTimeout(row === switcher ? openProfiles : closeProfiles, row === switcher ? 120 : 300);
  });
  menu.addEventListener("pointerleave", () => { if (profiles.hidden) clearTimeout(timer); });
  profiles.addEventListener("pointerenter", () => clearTimeout(timer));

  document.addEventListener("pointerdown", (e) => {
    if (![button, menu, profiles].some((el) => el.contains(e.target))) closeAccountMenu();
  }, true);
  document.addEventListener("keydown", (e) => {
    if (menu.hidden) return;
    const inProfiles = profiles.contains(document.activeElement);
    const take = () => { e.preventDefault(); e.stopPropagation(); };
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      take();
      const list = rows(inProfiles ? profiles : menu);
      const at = list.indexOf(document.activeElement);
      const next = e.key === "ArrowDown" ? at + 1 : (at < 0 ? 0 : at) - 1;
      list[(next + list.length) % list.length]?.focus();
    } else if (e.key === "ArrowRight" && document.activeElement === switcher) {
      take();
      openProfiles();
      rows(profiles)[0]?.focus();
    } else if (inProfiles && (e.key === "ArrowLeft" || e.key === "Escape")) {
      take();
      closeProfiles();
      switcher.focus();
    } else if (e.key === "Escape") {
      take();
      closeAccountMenu();
      button.focus();
    } else if (e.key === "Tab") {
      closeAccountMenu();
    }
  }, true);
  // It's placed for this window size.
  for (const type of ["resize", "blur"]) window.addEventListener(type, closeAccountMenu);
}

/* ================================================================ music pages
   Home and Explore (sidebar pages) and the view page (album, playlist,
   artist, category) are all drawn from the same shapes (src/music.rs):
     Page  { header, chips, shelves, continuation }
     Shelf { title, strapline, more, layout, items, continuation }
     Item  { kind, title, subtitle[runs], thumbnail, open, play, … }
   Clicking a title or cover opens `open`; the Play button plays `play`. */

/** Small DOM builder: h("div", { class: "x", onclick }, child, "text"). Text is never parsed as HTML. */
function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else if (k === "icon") drawIcon(el, v);
    else if (k === "menu") el._menu = v; // { title, menu: [...] } for the right-click menu
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) el.append(c);
  return el;
}

const FEEDS = {
  home: { browseId: "FEmusic_home", params: null, feed: "#home-feed", chips: "#home-chips" },
  explore: { browseId: "FEmusic_explore", params: null, feed: "#explore-feed" },
  // What you played, by day. Only for a signed-in account; drawn as one
  // column of songs instead of the two-column lists elsewhere.
  history: { browseId: "FEmusic_history", params: null, feed: "#history-feed", signedIn: true, rows: true,
    signInIcon: "history", signInTitle: "Sign in to see your history", signInText: "The songs you play while signed in show up here." },
  // Your playlists, songs, albums, artists, profiles and podcasts, with
  // YouTube Music's own chips and sort menu.
  library: { browseId: "FEmusic_library_landing", params: null, feed: "#library-feed", chips: "#library-chips", sort: "#library-sort",
    signedIn: true, rows: true,
    signInIcon: "bookmark", signInTitle: "Sign in to see your library", signInText: "Your playlists, liked songs, albums and artists show up here." },
};
const FEED_NAMES = { home: "Home", explore: "Explore", history: "History", library: "Library" };
const views = []; // Back history of the view page: [{ browseId, params, kind }] or [{ search, params }]
let viewToken = 0;
let more = null; // what scrolling to the bottom loads next: { load, busy }

const play = (what) => what && call("play", { what });
function activate(item) {
  if (item.open) openView(item.open);
  else play(item.play);
}

/** Text runs, with artist/album/playlist names as links. */
function runs(list = []) {
  return list.map((r) => r.browse
    ? h("button", { class: "link", onclick: (e) => { e.stopPropagation(); openView(r.browse); } }, r.text)
    : r.text);
}

/** A picture that falls back to the theme tile with an icon if it can't load. */
function picture(src, icon = "music") {
  const box = h("span", { class: "pic" }, h("span", { class: "pic-icon", icon }));
  if (src) {
    const img = h("img", { loading: "lazy", alt: "", draggable: "false" });
    img.addEventListener("load", () => box.classList.add("loaded"));
    img.addEventListener("error", () => img.remove());
    img.src = src;
    box.prepend(img);
  }
  return box;
}
const iconFor = (item) => ({ artist: "user", album: "disc", playlist: "playlist" }[item.kind] || "music");

function playButton(item, cls) {
  if (!item.play) return null;
  return h("button", { class: cls, title: `Play ${item.title}`, icon: "play",
    onclick: (e) => { e.stopPropagation(); play(item.play); } });
}

function card(item) {
  return h("div", { class: `card${item.round ? " round" : ""}`, menu: item },
    h("div", { class: "cover", onclick: () => activate(item) },
      picture(item.thumbnail, iconFor(item)), playButton(item, "cover-play")),
    h("button", { class: "card-title", title: item.title, onclick: () => activate(item) }, item.title),
    h("div", { class: "card-sub runs" }, runs(item.subtitle)));
}

/* Speed dial, as in YouTube Music: pages of two rows that fill the width
   (up to 6 tiles a row), each page read row by row, and the arrows turn a
   page. The grid flows in columns (top, bottom, next column…), so the tiles
   are put in that order, with an empty slot where a short last page has no
   tile below. The number of columns follows the width (ResizeObserver). */
const DIAL_GAP = 14;
function speedDial(items) {
  const tiles = items.map(dialCard);
  const el = h("div", { class: "carousel speed-dial" });
  let cols = 0;
  const layout = () => {
    if (!el.clientWidth) return;
    const next = Math.max(2, Math.min(6, Math.floor((el.clientWidth + DIAL_GAP) / (150 + DIAL_GAP))));
    if (next === cols) return;
    cols = next;
    el.style.setProperty("--cols", cols);
    const order = [];
    for (let page = 0; page * cols * 2 < tiles.length; page++) {
      for (let c = 0; c < cols; c++) {
        const top = tiles[page * cols * 2 + c];
        const bottom = tiles[page * cols * 2 + cols + c];
        if (!top) break;
        order.push(top, bottom ?? h("div", { class: "dial-gap" }));
      }
    }
    el.replaceChildren(...order);
    el.scrollLeft = 0; // pages changed size: start again at the first
  };
  el.append(...tiles);
  new ResizeObserver(layout).observe(el);
  return el;
}

/** A Speed dial tile: square picture with the title on it, as in YouTube Music. */
function dialCard(item) {
  return h("div", { class: `card dial${item.round ? " round" : ""}`, menu: item },
    h("div", { class: "cover", title: item.title, onclick: () => activate(item) },
      picture(item.thumbnail, iconFor(item)),
      h("span", { class: "dial-title" }, item.title),
      playButton(item, "cover-play")));
}

/** A song row (lists and track lists). Clicking it plays the song. Album
 * tracks show their number; playlist tracks and lists show a cover. */
function songRow(item, numbered) {
  const lead = numbered && item.index
    ? h("div", { class: "song-index" }, h("span", {}, item.index || ""), playButton(item, "index-play"))
    : h("div", { class: `thumb${item.round ? " round" : ""}` }, picture(item.thumbnail, iconFor(item)), playButton(item, "thumb-play"));
  return h("div", {
    class: `song${item.unavailable ? " unavailable" : ""}`,
    "data-video": item.play?.videoId || null,
    menu: item,
    onclick: () => activate(item),
  },
  lead,
  h("div", { class: "song-text" },
    h("div", { class: "song-title", title: item.title }, item.title),
    h("div", { class: "song-sub runs" }, runs(item.subtitle))),
  item.duration ? h("div", { class: "song-dur" }, item.duration) : null);
}

function category(item) {
  return h("button", { class: "category", style: item.color ? `--stripe:${item.color}` : null,
    onclick: () => activate(item) }, item.title);
}

function shelfItems(shelf) {
  switch (shelf.layout) {
    case "categories": return h("div", { class: "categories" }, shelf.items.map(category));
    case "list": return h("div", { class: "list" }, shelf.items.map((i) => songRow(i, false)));
    case "tracks": return h("div", { class: "tracks" }, shelf.items.map((i) => songRow(i, true)));
    case "grid": return h("div", { class: "grid" }, shelf.items.map(card));
    case "speed-dial": return speedDial(shelf.items);
    default: return h("div", { class: "carousel" }, shelf.items.map(card));
  }
}

function shelfEl(shelf) {
  const body = shelfItems(shelf);
  // Speed dial turns whole pages; other rows move most of a screen.
  const step = () => (shelf.layout === "speed-dial" ? body.clientWidth + DIAL_GAP : body.clientWidth * 0.8);
  const scroll = (dir) => body.scrollBy({ left: dir * step(), behavior: "smooth" });
  const tools = h("div", { class: "shelf-tools" },
    // History has its own sidebar page, so Speed dial's History button goes.
    shelf.more && shelf.more.browseId !== "FEmusic_history"
      ? h("button", { class: "btn outline small", onclick: () => openView(shelf.more) }, shelf.moreLabel || "More") : null,
    shelf.layout === "carousel" || shelf.layout === "speed-dial" ? [
      h("button", { class: "round-btn", title: "Back", icon: "chevron-left", onclick: () => scroll(-1) }),
      h("button", { class: "round-btn", title: "Forward", icon: "chevron-right", onclick: () => scroll(1) }),
    ] : null);
  const head = shelf.title || shelf.strapline || (shelf.more && shelf.more.browseId !== "FEmusic_history")
    ? h("div", { class: "shelf-head" },
      h("div", {}, shelf.strapline ? h("div", { class: "strap" }, shelf.strapline) : null,
        shelf.title ? h("h3", {}, shelf.title) : null),
      tools)
    : null;
  const el = h("section", { class: "shelf" }, head, body);
  el._shelf = shelf;
  return el;
}

/** Album, playlist and artist pages start with a big header. */
function heroEl(header) {
  if (header.kind === "page") return h("div", { class: "banner" }, h("h2", {}, header.title));
  const buttons = h("div", { class: "row-buttons" },
    header.play ? h("button", { class: "btn primary", onclick: () => play(header.play) },
      h("span", { icon: "play", class: "btn-fill" }), header.kind === "artist" ? "Shuffle" : "Play") : null,
    // Albums and playlists: start shuffled instead of from the first song.
    header.shuffle ? h("button", { class: "btn secondary", onclick: () => play(header.shuffle) },
      h("span", { icon: "shuffle" }), "Shuffle") : null,
    header.radio ? h("button", { class: "btn secondary", onclick: () => play(header.radio) },
      h("span", { icon: "radio" }), "Radio") : null);
  const desc = header.description
    ? h("p", { class: "hero-desc", title: "Show more", onclick: (e) => e.currentTarget.classList.toggle("open") }, header.description)
    : null;
  if (header.kind === "artist") {
    const hero = h("div", { class: "hero artist", menu: header },
      h("div", { class: "hero-text" },
        h("h1", {}, header.title),
        header.details ? h("div", { class: "hero-details" }, header.details) : null,
        desc, buttons));
    if (header.thumbnail) hero.style.backgroundImage = `url("${header.thumbnail.replace(/"/g, "%22")}")`;
    return hero;
  }
  return h("div", { class: "hero", menu: header },
    h("div", { class: "hero-art" }, picture(header.thumbnail, header.kind === "album" ? "disc" : "playlist")),
    h("div", { class: "hero-text" },
      header.subtitle.length ? h("div", { class: "hero-kind runs" }, runs(header.subtitle)) : null,
      h("h1", {}, header.title),
      header.artists.length ? h("div", { class: "hero-artists runs" }, runs(header.artists)) : null,
      header.details ? h("div", { class: "hero-details" }, header.details) : null,
      desc, buttons));
}

function stateEl(kind, text, retry) {
  if (kind === "loading") return h("div", { class: "state" }, h("div", { class: "spinner" }));
  return h("div", { class: "state" },
    h("div", { class: "empty-icon", icon: "alert" }),
    h("p", {}, text),
    retry ? h("button", { class: "btn primary", onclick: retry }, "Try again") : null);
}

function markPlaying(root = document) {
  const id = player?.id || "";
  $$(".song[data-video]", root).forEach((el) => el.classList.toggle("playing", !!id && el.dataset.video === id));
}

/** The track-list shelf of a page whose tracks continue (long playlists). */
const trackShelf = (root) => $$(".shelf", root).find((el) => el._shelf?.continuation);

/** Load more when scrolled near the bottom: page shelves or more tracks.
    Search results continue through search_more instead of browse_more. */
function setMore(root, pageContinuation, command = "browse_more") {
  let token = pageContinuation;
  more = {
    busy: false,
    async load() {
      const shelfEl_ = trackShelf(root);
      const next = shelfEl_ ? shelfEl_._shelf.continuation : token;
      if (!next) { more = null; return; }
      const answer = await invoke(command, { continuation: next });
      if (shelfEl_) {
        const list = $(".tracks, .list, .grid", shelfEl_);
        answer.items.forEach((i) => list.append(shelfEl_._shelf.layout === "grid" ? card(i) : songRow(i, shelfEl_._shelf.layout === "tracks")));
        shelfEl_._shelf.continuation = answer.continuation;
      } else {
        answer.shelves.forEach((s) => root.append(shelfEl(s)));
        token = answer.continuation;
      }
      markPlaying(root);
    },
  };
}

async function checkMore() {
  const main = $("#main");
  if (!more || more.busy || main.scrollTop + main.clientHeight < main.scrollHeight - 600) return;
  more.busy = true;
  const current = more;
  try {
    await current.load();
  } catch (e) {
    // A refused continuation won't work on a second try: stop loading more
    // here instead of asking again and again.
    dlog(`loading more failed, stopping: ${e}`, "WARN");
    if (more === current) more = null;
    return;
  }
  current.busy = false;
  if (more === current) setTimeout(checkMore, 50); // still at the bottom: keep going
}

/* ------------------------------------------------ Home, Explore and History */
async function loadFeed(name, force = false) {
  const f = FEEDS[name];
  const feed = $(f.feed);
  if (f.signedIn && engine.signedIn === false) {
    f.loaded = false;
    if (f.chips) $(f.chips).replaceChildren();
    if (f.sort) $(f.sort).replaceChildren();
    feed.replaceChildren(h("div", { class: "empty" },
      h("div", { class: "empty-icon", icon: f.signInIcon }),
      h("h3", {}, f.signInTitle),
      h("p", {}, f.signInText),
      h("button", { class: "btn primary", onclick: () => call("sign_in") }, "Sign in")));
    return;
  }
  if (f.loaded && !force) { if (currentPage === name) setMore(feed, f.continuation); return; }
  // A forced reload while one is running (sign-in changed): run it after.
  if (f.busy) { if (force) f.again = true; return; }
  f.loaded = false;
  feed.replaceChildren(stateEl("loading"));
  const refresh = $(`[data-refresh="${name}"]`);
  refresh?.classList.add("busy");
  // Pages come from the API in Rust: no need to wait for the engine page.
  f.busy = true;
  const asked = ms();
  dlog(`${name}: requested at ${asked} ms`);
  try {
    // A chosen chip opens its own page (Library) or the same one filtered (Home).
    const target = f.target || { browseId: f.browseId, params: f.params };
    const page = await invoke("browse", { browseId: target.browseId, params: target.params ?? null });
    const got = ms();
    if (f.chips) drawChips(name, page.chips);
    if (f.sort) drawSort(name, page.sort);
    if (f.rows) page.shelves.forEach((sh) => { if (sh.layout === "list") sh.layout = "tracks"; });
    feed.replaceChildren(...page.shelves.map(shelfEl));
    requestAnimationFrame(() => dlog(`${name}: answer after ${got - asked} ms, drawn ${page.shelves.length} shelves in ${ms() - got} ms (on screen at ${ms()} ms)`));
    if (!page.shelves.length) feed.append(stateEl("error", "Nothing here right now."));
    f.continuation = page.continuation;
    f.loaded = true;
    markPlaying(feed);
    if (currentPage === name && !views.length) { setMore(feed, page.continuation); checkMore(); }
  } catch (e) {
    dlog(`${name}: failed after ${ms() - asked} ms: ${e}`, "WARN");
    feed.replaceChildren(stateEl("error", `Couldn't load ${FEED_NAMES[name] || name}: ${e}`, () => loadFeed(name, true)));
  } finally {
    f.busy = false;
    refresh?.classList.remove("busy");
    if (f.again) { f.again = false; loadFeed(name, true); }
  }
}

/** The Library's "Sort by": a button with what it's sorted by; its menu
    loads the same page sorted another way (a continuation, through browse). */
function drawSort(name, sort) {
  const f = FEEDS[name];
  const box = $(f.sort);
  if (!sort?.options?.length) { box.replaceChildren(); return; }
  const button = h("button", { class: "btn outline small sort-btn", "aria-haspopup": "menu" },
    h("span", { class: "sort-label" }, sort.label), h("span", { icon: "chevron-down" }));
  button.addEventListener("click", () => ctx?.anchor === button ? closeMenu() : openChoices(button, sort.options.map((o) => ({
    text: o.text, selected: o.selected,
    pick: () => sortFeed(name, sort, o),
  }))));
  box.replaceChildren(button);
}

async function sortFeed(name, sort, option) {
  const f = FEEDS[name];
  const feed = $(f.feed);
  sort.options.forEach((o) => { o.selected = o === option; });
  sort.label = option.text;
  drawSort(name, sort);
  feed.replaceChildren(stateEl("loading"));
  try {
    const answer = await invoke("browse_more", { continuation: option.continuation });
    if (f.rows) answer.shelves.forEach((sh) => { if (sh.layout === "list") sh.layout = "tracks"; });
    feed.replaceChildren(...answer.shelves.map(shelfEl));
    if (!answer.shelves.length) feed.append(stateEl("error", "Nothing here right now."));
    f.continuation = answer.continuation;
    markPlaying(feed);
    if (currentPage === name && !views.length) { setMore(feed, answer.continuation); checkMore(); }
  } catch (e) {
    feed.replaceChildren(stateEl("error", `Couldn't sort ${FEED_NAMES[name] || name}: ${e}`, () => sortFeed(name, sort, option)));
  }
}

/** Home's filter chips (Relax, Workout…) and the Library's (Playlists, Songs…). */
function drawChips(name, chips) {
  const f = FEEDS[name];
  $(f.chips).replaceChildren(...chips.map((c) => h("button", {
    class: `chip${c.selected ? " selected" : ""}`,
    onclick: () => {
      const off = c.selected; // clicking the chosen chip again clears it
      f.target = off ? null : c.browse;
      loadFeed(name, true);
    },
  }, c.text)));
}

/* ------------------------------------------------ the view page */
async function openView(target, push = true) {
  if (!target?.browseId && !target?.search) return;
  closeNow(); // a link in the Now playing view opens its page behind it
  if (push) views.push(target);
  const token = ++viewToken;
  more = null;
  showSection("page-view");
  const body = $("#view-body");
  body.replaceChildren(stateEl("loading"));
  try {
    if (target.search) {
      const results = await invoke("search", { query: target.search, params: target.params ?? null });
      if (token !== viewToken) return;
      body.replaceChildren(...searchEls(target, results));
      markPlaying(body);
      setMore(body, null, "search_more");
      checkMore();
      return;
    }
    const page = await invoke("browse", { browseId: target.browseId, params: target.params ?? null });
    if (token !== viewToken) return;
    body.replaceChildren(
      ...(page.header ? [heroEl(page.header)] : []),
      ...page.shelves.map(shelfEl));
    if (!page.header && !page.shelves.length) body.append(stateEl("error", "Nothing here."));
    markPlaying(body);
    setMore(body, page.continuation);
    checkMore();
  } catch (e) {
    if (token !== viewToken) return;
    const what = target.search ? "search" : "page";
    body.replaceChildren(stateEl("error", `Couldn't load this ${what}: ${e}`, () => openView(target, false)));
  }
}

function goBack() {
  if (!$("#page-view").classList.contains("active")) return;
  views.pop();
  const previous = views[views.length - 1];
  if (previous) openView(previous, false);
  else { showSection(`page-${currentPage}`); if (FEEDS[currentPage]) loadFeed(currentPage); }
}

/* ------------------------------------------------ search
   The box in the header: suggestions while typing (arrow keys move through
   them, Enter or a click picks one), and the results in the view page, so
   Back returns to where you searched from. / or Ctrl+F jumps to the box. */
const search = { timer: 0, token: 0, active: -1, options: [] };

function searchFor(query, params = null) {
  query = query.trim();
  if (!query) return;
  const input = $("#search-input");
  input.value = query;
  $("#search-clear").hidden = false;
  closeSuggest();
  input.blur();
  openView({ search: query, params });
}

/** The results page: the query, filter chips, the top result, then the results. */
function searchEls(target, results) {
  const chips = results.filters.length
    ? h("div", { class: "chips" }, results.filters.map((f) => h("button", {
      class: `chip${f.selected ? " selected" : ""}`,
      onclick: () => {
        if (f.selected) return;
        // A filter replaces this page in the Back history instead of adding one.
        const next = { search: target.search, params: f.params ?? null };
        views[views.length - 1] = next;
        openView(next, false);
      },
    }, f.text)))
    : null;
  const shelves = results.shelves.map(shelfEl);
  const empty = !results.top && !results.shelves.length
    ? stateEl("error", `No results for “${target.search}”.`)
    : null;
  return [h("div", { class: "banner" }, h("h2", {}, target.search)), chips,
    results.top ? topResultEl(results.top) : null, ...shelves, empty].filter(Boolean);
}

function topResultEl(top) {
  const it = top.item;
  const button = it.play
    ? h("button", { class: "btn primary small", onclick: (e) => { e.stopPropagation(); play(it.play); } },
      h("span", { icon: "play", class: "btn-fill" }), it.kind === "artist" ? "Shuffle" : "Play")
    : null;
  return h("section", { class: "shelf" },
    h("div", { class: "shelf-head" }, h("div", {}, h("h3", {}, "Top result"))),
    h("div", { class: "top-result" },
      h("div", { class: `top-card${it.round ? " round" : ""}`, onclick: () => activate(it), menu: it },
        h("div", { class: "top-art" }, picture(it.thumbnail, iconFor(it))),
        h("div", { class: "top-text" },
          h("div", { class: "top-title", title: it.title }, it.title),
          h("div", { class: "top-sub runs" }, runs(it.subtitle)),
          button)),
      top.items.length ? h("div", { class: "tracks top-items" }, top.items.map((i) => songRow(i, false))) : null));
}

async function suggest() {
  const input = $("#search-input");
  const text = input.value;
  const token = ++search.token;
  if (!text.trim()) { closeSuggest(); return; }
  let answer;
  try {
    answer = await invoke("search_suggestions", { input: text });
  } catch (e) {
    dlog(`search suggestions failed: ${e}`, "WARN");
    return;
  }
  if (token !== search.token || document.activeElement !== input) return;
  drawSuggest(text, answer);
}

/** The typed part in bold, as YouTube Music shows it. */
function highlight(query, typed) {
  const t = typed.trim().toLowerCase();
  if (t && query.toLowerCase().startsWith(t)) return h("span", {}, h("b", {}, query.slice(0, t.length)), query.slice(t.length));
  return h("span", {}, query);
}

function drawSuggest(typed, answer) {
  const box = $("#search-suggest");
  search.options = [];
  search.active = -1;
  const option = (el, pick) => {
    const i = search.options.length;
    el.id = `sg-${i}`;
    el.setAttribute("role", "option");
    // Keep the focus in the box while clicking.
    el.addEventListener("pointerdown", (e) => e.preventDefault());
    el.addEventListener("click", pick);
    el.addEventListener("pointermove", () => { if (search.active !== i) setActive(i); });
    search.options.push({ el, pick });
    return el;
  };
  const queries = answer.queries.map((q) => option(
    h("div", { class: "sg sg-query" }, h("span", { class: "sg-icon", icon: "search" }), highlight(q, typed)),
    () => searchFor(q)));
  const items = answer.items.map((it) => option(
    h("div", { class: "sg sg-item", menu: it },
      h("div", { class: `thumb${it.round ? " round" : ""}` }, picture(it.thumbnail, iconFor(it))),
      h("div", { class: "song-text" },
        h("div", { class: "song-title" }, it.title),
        h("div", { class: "song-sub" }, it.subtitle.map((r) => r.text).join("")))),
    () => { closeSuggest(); $("#search-input").blur(); activate(it); }));
  const line = queries.length && items.length ? [h("div", { class: "sg-sep" })] : [];
  box.replaceChildren(...queries, ...line, ...items);
  const open = search.options.length > 0;
  // Opening: the panel drops in under the box.
  if (open && box.hidden) {
    motion(box, [{ opacity: 0, transform: "translateY(-6px) scale(.98)" }, { opacity: 1, transform: "none" }],
      { duration: 220, easing: EASE });
  }
  box.hidden = !open;
  $("#search-input").setAttribute("aria-expanded", String(open));
}

function setActive(i) {
  search.active = i;
  search.options.forEach((o, j) => o.el.classList.toggle("active", j === i));
  const input = $("#search-input");
  if (i >= 0) input.setAttribute("aria-activedescendant", `sg-${i}`);
  else input.removeAttribute("aria-activedescendant");
}

function moveSuggest(step) {
  const n = search.options.length;
  let i = search.active + step;
  if (i < -1) i = n - 1;
  if (i >= n) i = -1; // past either end: back to what you typed
  setActive(i);
  search.options[i]?.el.scrollIntoView({ block: "nearest" });
}

function closeSuggest() {
  search.token++; // drops an answer still on its way
  clearTimeout(search.timer);
  search.options = [];
  search.active = -1;
  $("#search-suggest").hidden = true;
  const input = $("#search-input");
  input.setAttribute("aria-expanded", "false");
  input.removeAttribute("aria-activedescendant");
}

function wireSearch() {
  const form = $("#search");
  const input = $("#search-input");
  const clear = $("#search-clear");
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const chosen = search.options[search.active];
    if (chosen) chosen.pick();
    else searchFor(input.value);
  });
  input.addEventListener("input", () => {
    clear.hidden = !input.value;
    clearTimeout(search.timer);
    search.timer = setTimeout(suggest, 150);
  });
  input.addEventListener("focus", () => { if (input.value.trim()) suggest(); });
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!search.options.length) return;
      e.preventDefault();
      moveSuggest(e.key === "ArrowDown" ? 1 : -1);
    } else if (e.key === "Escape") {
      // Closes the suggestions first; the Now playing view stays open.
      e.stopPropagation();
      if (!$("#search-suggest").hidden) closeSuggest();
      else input.blur();
    }
  });
  clear.addEventListener("click", () => {
    input.value = "";
    clear.hidden = true;
    closeSuggest();
    input.focus();
  });
  document.addEventListener("pointerdown", (e) => { if (!form.contains(e.target)) closeSuggest(); });
  document.addEventListener("keydown", (e) => {
    const typing = e.target instanceof Element && e.target.closest("input, textarea, select, [contenteditable]");
    const ctrlF = (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "f";
    if ((e.key === "/" && !typing) || ctrlF) {
      e.preventDefault();
      closeNow();
      input.focus();
      input.select();
    }
  });
}

/** Any chip (Home's moods, search filters, Up next, comment sorts) pops
    when clicked, and the chosen one takes the accent right away. */
function wireChips() {
  document.addEventListener("click", (e) => {
    const chip = e.target.closest?.(".chip");
    if (!chip || chip.disabled) return;
    motion(chip, [{ transform: "scale(.92)" }, { transform: "scale(1.06)", offset: 0.5 }, { transform: "none" }],
      { duration: 360, easing: EASE });
  }, true);
}

function wireMusic() {
  $("#view-back").addEventListener("click", goBack);
  $$("[data-refresh]").forEach((b) => b.addEventListener("click", () => loadFeed(b.dataset.refresh, true)));
  $("#main").addEventListener("scroll", checkMore, { passive: true });
  // Mouse back button and Alt+Left go back, like a browser.
  window.addEventListener("mouseup", (e) => { if (e.button === 3) goBack(); });
  document.addEventListener("keydown", (e) => { if (e.altKey && e.key === "ArrowLeft") goBack(); });
}

/** Signed in or out (not the first time it's known): reload what's on screen. */
function engineChanged(previous) {
  const signInChanged = previous.signedIn !== null && engine.signedIn !== null && previous.signedIn !== engine.signedIn;
  if (signInChanged) reloadFeeds();
}

/** Another account, or none: what's loaded is the last one's. */
function reloadFeeds() {
  Object.values(FEEDS).forEach((f) => { f.loaded = false; f.params = null; f.target = null; });
  if (FEEDS[currentPage] && !views.length) loadFeed(currentPage, true);
}

/* ================================================================ player bar */
/* ------------------------------------------------ play and pause
   The engine says it's playing or paused every 500 ms, so the play button
   used to change up to half a second after the click. Now a click (the
   button, Space, the big cover, the current Up next row) changes it at once
   and remembers what it asked for; engine answers that still show the old
   state are ignored for up to 1.5 s, until the new one arrives. */
let expected = null; // { status, until }

function togglePlay() {
  if (!player?.available) return;
  const shown = expected ? expected.status : player.status;
  const next = shown === "Playing" ? "Paused" : "Playing";
  expected = { status: next, until: performance.now() + 1500 };
  showPlayState(next, false);
  if (next === "Playing") startLoading(); else { loadingSince = 0; showLoading({ ...player, buffering: false }, false); }
  call("player_command", { action: "toggle" });
}

/* Next shows the next song in the player bar at once, from the queue the
   app already has, instead of after the engine has loaded it (half a second
   to a second). The engine's own report replaces it as soon as it comes;
   if none comes within 4 s, the bar goes back to what's really playing. */
let upcoming = null; // { id, until }

function showUpcoming(item) {
  if (!item?.title) return;
  upcoming = { id: item.play?.videoId || "", until: performance.now() + 4000 };
  motion($(".np-text"), [{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }],
    { duration: 320, easing: EASE });
  motion($("#np-art"), [{ opacity: 0, transform: "scale(.88)" }, { opacity: 1, transform: "none" }],
    { duration: 320, easing: EASE });
  $("#np-title").textContent = item.title;
  const npArtist = $("#np-artist");
  npArtist.dataset.key = ""; // drawn again from the engine's report
  npArtist.textContent = (item.subtitle || []).map((r) => r.text).join("");
  if (item.thumbnail) {
    showArtwork($("#np-art"), item.thumbnail);
    showArtwork($("#now-cover"), item.thumbnail);
  }
  cover.key = ""; // the engine's artwork is looked up again when it reports
}

/* Loading: a ring turns around the play button and in the middle of the big
   cover while a song is on its way: the engine says it's buffering, or
   next/previous/play was just pressed and the song hasn't started moving
   yet (up to 10 s). It shows only after 250 ms, so quick starts don't flash. */
let loadingSince = 0; // performance.now() of a skip or play click, 0 when none
let loadingTimer = 0;

function startLoading() {
  loadingSince = performance.now();
  if (player) showLoading(player, false);
}

function showLoading(s, songChanged) {
  const waited = loadingSince && performance.now() - loadingSince < 10000;
  // A song that's playing and moving has arrived.
  if (loadingSince && s.status === "Playing" && !s.buffering && s.position > 0.3 && !songChanged) loadingSince = 0;
  const loading = !!s.available && (s.buffering || (waited && loadingSince > 0));
  clearTimeout(loadingTimer);
  const apply = () => {
    $("#btn-play").classList.toggle("loading", loading);
    $("#now-cover").classList.toggle("loading", loading);
  };
  if (loading && !$("#btn-play").classList.contains("loading")) loadingTimer = setTimeout(apply, 250);
  else apply();
}

/** The play button, the current Up next row and the big cover, for a status. */
function showPlayState(status, quiet) {
  const playing = status === "Playing";
  const play = $("#btn-play");
  swapIcon(play, playing ? "pause" : "play");
  play.title = playing ? "Pause" : "Play";
  if (showPlayState.status === status) return;
  const was = showPlayState.status;
  showPlayState.status = status;
  const icon = $(".q-row.current .q-icon");
  if (icon) drawIcon(icon, playing ? "pause" : "play");
  // The big cover: it settles back a little while paused, and a play or
  // pause sign pops up in its middle and fades, as on a video.
  const cover = $("#now-cover");
  cover.classList.toggle("paused", !playing);
  if (was !== undefined && !quiet && nowOpen()) {
    const flash = $("#now-flash");
    drawIcon(flash, playing ? "play" : "pause");
    motion(flash, [
      { opacity: 0, transform: "translate(-50%, -50%) scale(.6)" },
      { opacity: 1, transform: "translate(-50%, -50%) scale(1)", offset: 0.3 },
      { opacity: 0, transform: "translate(-50%, -50%) scale(1.25)" },
    ], { duration: 650, easing: "ease-out" });
  }
}

// The volume slider is curved: hearing isn't linear, so quiet volumes get
// more of the slider (0-5% volume is its first third). Same curve as
// PipeWire's mixer. `position` is the handle's place, 0 to 1.
const toVolume = (position) => position ** 3;
const toPosition = (volume) => Math.cbrt(volume);

/** The speaker shows the level: muted (✕), one wave below half, two from
    half up. The waves grow and fade (CSS on data-level) instead of the
    icon being swapped. */
function drawVolumeIcon(position) {
  const mute = $("#btn-mute");
  if (mute.dataset.icon !== "volume-levels") drawIcon(mute, "volume-levels");
  const level = position <= 0 ? "0" : position < 0.5 ? "1" : "2";
  mute.dataset.level = level;
  mute.title = level === "0" ? "Unmute" : "Mute";
}

/* ------------------------------------------------ control animations
   Small, quick and alike, so the player bar feels like one thing: icons
   that change cross-fade and turn (play/pause, repeat once), switches
   that turn on pop or move (like, dislike, shuffle, repeat), prev/next
   nudge the way they go, and a new song's title and cover slide in. All
   of it is off with the system's "reduce motion". */
const EASE = "cubic-bezier(.2,.9,.25,1)";
const SPRING = "cubic-bezier(.3,1.6,.5,1)";
/** el.animate. With reduce motion, only its fade: the opacity of each
    frame, short and plain (an animation that doesn't fade isn't run). */
function motion(el, frames, options = {}) {
  if (!el) return null;
  if (!reduceMotion()) return el.animate(frames, options);
  if (!frames.some((f) => "opacity" in f)) return null;
  const fades = frames.map((f) => ("offset" in f ? { opacity: f.opacity ?? 1, offset: f.offset } : { opacity: f.opacity ?? 1 }));
  // The same length as the full animation (at least 300 ms), so it can be seen.
  return el.animate(fades, { duration: Math.max(options.duration ?? 300, 300), easing: "ease", fill: options.fill });
}

/** A plain fade in or out (dialogs and views with reduce motion). */
const fade = (el, show, duration = 300) =>
  el.animate([{ opacity: show ? 0 : 1 }, { opacity: show ? 1 : 0 }], { duration, easing: "ease", fill: show ? "none" : "forwards" });

/** Changes a button's icon with a cross-fade: the old one shrinks away
    while the new one grows in, in the same spot. `turn` adds a quarter turn. */
function swapIcon(el, name, turn = 0) {
  if (el.dataset.icon === name) return;
  // A swap can start before the last one's fade ends, with two icons in the
  // button: the newest is the current one, the rest are removed at once.
  const icons = [...el.querySelectorAll("svg")];
  const old = icons.pop();
  icons.forEach((icon) => icon.remove());
  if (!old) { drawIcon(el, name); return; }
  el.dataset.icon = name;
  el.insertAdjacentHTML("beforeend", svg(name));
  const fresh = el.lastElementChild;
  old.style.gridArea = fresh.style.gridArea = "1 / 1";
  // Reduce motion: the same cross-fade, without growing or turning.
  const still = reduceMotion();
  const away = still ? "none" : `scale(.4) rotate(${turn}deg)`;
  const from = still ? "none" : `scale(.4) rotate(${-turn}deg)`;
  old.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: away }],
    { duration: 160, easing: "ease-in", fill: "forwards" }).onfinish = () => old.remove();
  fresh.animate([{ opacity: 0, transform: from }, { opacity: 1, transform: "none" }],
    { duration: still ? 300 : 280, easing: still ? "ease" : SPRING });
}

/** A switch turned on: a quick grow and tilt. */
const pop = (el, tilt = 0) => motion(el?.querySelector("svg"),
  [{ transform: "none" }, { transform: `scale(1.35) rotate(${tilt}deg)`, offset: 0.4 }, { transform: "none" }],
  { duration: 420, easing: EASE });

/** prev/next: the arrow nudges the way it goes. */
const nudge = (el, dx) => motion(el?.querySelector("svg"),
  [{ transform: "none" }, { transform: `translateX(${dx}px)`, offset: 0.35 }, { transform: "none" }],
  { duration: 300, easing: EASE });

function renderPlayer(s) {
  const songChanged = (player?.id || "") !== (s.id || "");
  player = s;
  playerAt = performance.now();
  if (songChanged && nowOpen()) {
    if (nowTab === "comments") renderComments();
    if (nowTab === "lyrics") renderLyrics();
  }
  if (JSON.stringify(s.account ?? null) !== JSON.stringify(account)) {
    account = s.account ?? null;
    renderAccount();
  }
  const has = !!s.id;
  // Next was pressed and the next song is already shown (showUpcoming):
  // keep it until the engine reports a new song, without sliding it in twice.
  const announced = upcoming && songChanged && s.id === upcoming.id;
  if (upcoming && (songChanged || performance.now() > upcoming.until)) upcoming = null;
  const holding = !!upcoming;
  // A new song (or none): its title and cover slide in.
  if (songChanged && !announced) {
    motion($(".np-text"), [{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }],
      { duration: 320, easing: EASE });
    motion($("#np-art"), [{ opacity: 0, transform: "scale(.88)" }, { opacity: 1, transform: "none" }],
      { duration: 320, easing: EASE });
  }
  if (!holding) $("#np-title").textContent = has ? s.title || "Unknown title" : "Nothing playing";
  // Artist and album names open their pages, when the engine knows them.
  const byline = has ? JSON.stringify([s.artist, s.links]) : "";
  const npArtist = $("#np-artist");
  if (!holding && npArtist.dataset.key !== byline) {
    npArtist.dataset.key = byline;
    const links = has ? s.links || [] : [];
    npArtist.replaceChildren(...(links.length
      ? links.flatMap((l, i) => [i ? " • " : "", ...runs([{ text: l.text, browse: { browseId: l.browseId, params: null } }])])
      : [has ? s.artist || "" : ""]));
  }
  if (markPlaying.last !== s.id) { markPlaying.last = s.id; markPlaying(); }

  if (!holding) resolveArtwork(s);

  // Like/dislike: only for a song, signed in (YouTube Music asks to sign in otherwise).
  // They make room for Skip ad.
  $("#np-like").hidden = !(has && engine.signedIn === true) || !!s.adSkip;
  // Liking or disliking this song (not a new song that's already liked) pops.
  if (!songChanged && renderPlayer.like !== undefined && renderPlayer.like !== s.like) {
    if (s.like === "LIKE") pop($("#btn-like"), -14);
    if (s.like === "DISLIKE") pop($("#btn-dislike"), 14);
  }
  renderPlayer.like = s.like;
  $("#btn-like").classList.toggle("on", s.like === "LIKE");
  $("#btn-dislike").classList.toggle("on", s.like === "DISLIKE");
  $("#btn-like").title = s.like === "LIKE" ? "Remove like" : "Like";
  $("#btn-dislike").title = s.like === "DISLIKE" ? "Remove dislike" : "Dislike";

  // Repeat cycles off → all → one, as YouTube Music's own button does.
  const repeat = $("#btn-repeat");
  const repeatIcon = s.repeat === "ONE" ? "repeat-once" : "repeat";
  // Each step of repeat turns the arrows once around.
  if (renderPlayer.repeat !== undefined && renderPlayer.repeat !== s.repeat) {
    if (repeat.dataset.icon !== repeatIcon) swapIcon(repeat, repeatIcon, 180);
    else motion(repeat.querySelector("svg"), [{ transform: "rotate(-180deg)" }, { transform: "none" }], { duration: 420, easing: EASE });
  } else if (repeat.dataset.icon !== repeatIcon) drawIcon(repeat, repeatIcon);
  renderPlayer.repeat = s.repeat;
  repeat.classList.toggle("on", s.repeat === "ALL" || s.repeat === "ONE");
  repeat.title = { ALL: "Repeat all", ONE: "Repeat one" }[s.repeat] || "Repeat off";
  // Shuffle turned on or off: the arrows cross over each other.
  if (renderPlayer.shuffle !== undefined && renderPlayer.shuffle !== !!s.shuffle) {
    motion($("#btn-shuffle svg"), [{ transform: "none" }, { transform: "scaleY(-1)", offset: 0.5 }, { transform: "none" }],
      { duration: 420, easing: EASE });
  }
  renderPlayer.shuffle = !!s.shuffle;
  $("#btn-shuffle").classList.toggle("on", !!s.shuffle);
  ["#btn-repeat", "#btn-shuffle", "#btn-dismiss"].forEach((sel) => { $(sel).disabled = !s.available; });

  // While dragging, the slider already set the icon; the engine's answer lags.
  if (!$("#volume").matches(":active")) drawVolumeIcon(toPosition(s.volume ?? 1));

  renderNowCover();
  // Until the engine reports the state a click asked for, the button keeps
  // showing what was clicked (expectedStatus), so it doesn't flip back.
  if (expected && (s.status === expected.status || performance.now() > expected.until || songChanged)) expected = null;
  showPlayState(expected ? expected.status : s.status, songChanged);
  showLoading(s, songChanged);
  ["#btn-play", "#btn-prev", "#btn-next", "#seek"].forEach((sel) => { $(sel).disabled = !s.available; });
  // Ads are played, not skipped (as in YouTube Music without Premium): the
  // bar says "Ad", and seeking and skipping are off until it's over. Skip ad
  // is there only while YouTube shows its own Skip button.
  const ad = !!s.ad && s.available;
  $("#np-ad").hidden = !ad;
  $("#np-skip").hidden = !(ad && s.adSkip);
  $("#player").classList.toggle("ad", ad);
  if (ad) ["#btn-prev", "#btn-next", "#seek"].forEach((sel) => { $(sel).disabled = true; });

  const seek = $("#seek");
  if (!seeking) {
    seek.max = String(s.duration || 0);
    seek.value = String(s.position || 0);
    $("#time-pos").textContent = fmtTime(s.position);
    setFill(seek);
  }
  $("#time-dur").textContent = fmtTime(s.duration);

  const vol = $("#volume");
  if (document.activeElement !== vol) {
    vol.value = String(toPosition(s.volume ?? 1));
    setFill(vol);
  }
}

function wirePlayer() {
  $("#btn-play").addEventListener("click", togglePlay);
  $("#np-skip").addEventListener("click", () => call("player_command", { action: "skip_ad" }));
  $("#btn-dismiss").addEventListener("click", (e) => {
    motion(e.currentTarget.querySelector("svg"), [{ transform: "none" }, { transform: "rotate(90deg) scale(.7)" }, { transform: "none" }],
      { duration: 360, easing: EASE });
    closeNow();
    call("player_command", { action: "dismiss" });
  });
  for (const action of ["like", "dislike", "repeat", "shuffle"]) {
    $(`#btn-${action}`).addEventListener("click", () => call("player_command", { action }));
  }
  // The speaker mutes, and brings back the volume from before.
  let unmuted = 1;
  $("#btn-mute").addEventListener("click", () => {
    const now = player?.volume ?? 1;
    if (now > 0) unmuted = now;
    call("player_command", { action: "volume", value: now > 0 ? 0 : unmuted || 1 });
  });
  $("#btn-expand").addEventListener("click", () => (nowOpen() ? closeNow() : openNow()));
  $("#np-art").addEventListener("click", () => (nowOpen() ? closeNow() : openNow()));
  // The bar's empty space does what ⌃ does, as in YouTube Music. Buttons,
  // links, the seek row (a near miss of the thin slider shouldn't open it)
  // and the volume slider keep their own clicks.
  $("#player").addEventListener("click", (e) => {
    if (e.target.closest("button, input, a, .seek, .vol")) return;
    if (getSelection()?.toString()) return;
    nowOpen() ? closeNow() : openNow();
  });
  // Clicking the big cover in the Now playing view plays or pauses.
  $("#now-cover").addEventListener("click", togglePlay);
  $("#now-tabs").addEventListener("click", (e) => {
    const tab = e.target.closest("[data-tab]");
    if (tab) showNowTab(tab.dataset.tab);
  });
  window.addEventListener("resize", () => placeNowInd(false));
  $("#btn-prev").addEventListener("click", (e) => { nudge(e.currentTarget, -4); startLoading(); call("player_command", { action: "previous" }); });
  $("#btn-next").addEventListener("click", (e) => {
    nudge(e.currentTarget, 4);
    startLoading();
    if (!player?.ad) showUpcoming(queue.items?.[(queue.current ?? -1) + 1]);
    call("player_command", { action: "next" });
  });

  // Seek: follow the drag locally, send once on release.
  const seek = $("#seek");
  seek.addEventListener("input", () => {
    seeking = true;
    $("#time-pos").textContent = fmtTime(Number(seek.value));
    setFill(seek);
  });
  seek.addEventListener("change", () => {
    call("player_command", { action: "seek", value: Number(seek.value) });
    setTimeout(() => { seeking = false; }, 600);
  });

  // Volume: send while dragging, at most every 80 ms.
  const vol = $("#volume");
  let last = 0;
  vol.addEventListener("input", () => {
    setFill(vol);
    drawVolumeIcon(Number(vol.value));
    const now = Date.now();
    if (now - last > 80) { last = now; call("player_command", { action: "volume", value: toVolume(Number(vol.value)) }); }
  });
  vol.addEventListener("change", () => call("player_command", { action: "volume", value: toVolume(Number(vol.value)) }));

  // An app, not a web page: no browser shortcuts (reload, print, save,
  // find in page, view source, zoom, the inspector). The inspector
  // (Ctrl+Shift+I) is only in development builds (app.rs .devtools).
  document.addEventListener("keydown", (e) => {
    const key = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    const browser = key === "f5" || key === "f7" || key === "f12" || key === "f3"
      || (ctrl && ["r", "p", "s", "u", "g", "o", "n", "t", "w", "j", "+", "=", "-", "0"].includes(key))
      || (ctrl && e.shiftKey && ["i", "j", "c", "r", "delete"].includes(key))
      || (e.altKey && (key === "arrowright" || key === "home"));
    const inspector = key === "f12" || (ctrl && e.shiftKey && key === "i");
    if (browser && !(info.debug && inspector)) e.preventDefault();
  }, true);

  // Space plays/pauses unless you're typing; Ctrl+Q quits.
  document.addEventListener("keydown", (e) => {
    const typing = e.target instanceof HTMLInputElement && !["range", "checkbox", "radio"].includes(e.target.type);
    // A focused button already reacts to Space by itself.
    const onButton = e.target instanceof Element && e.target.closest("button, label");
    if (e.key === "Escape" && nowOpen()) {
      closeNow();
    } else if (e.code === "Space" && !typing && !onButton) {
      e.preventDefault();
      togglePlay();
    } else if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "q") {
      e.preventDefault();
      call("quit");
    }
  });
}

/* ================================================================ right-click menu
   An app, not a web page: the browser's own menu (Back, Reload, Open image
   in new window, Copy image address, Inspect…) never opens. Instead,
   right-clicking a song, album, playlist, artist or a page's header opens
   its menu as YouTube Music has it (music.rs `menu`), with only what the
   app can do: Shuffle play, Start mix, Play next, Add to queue, Go to
   artist/album, Save to library, Not interested, Remove from history,
   Pin to Speed dial, Subscribe, Copy link. Play next and the like are done
   by YouTube Music's own app in the engine (commands::menu_action). */
const MENU_ICONS = {
  MUSIC_SHUFFLE: "shuffle", MIX: "radio", QUEUE_PLAY_NEXT: "next", ADD_TO_REMOTE_QUEUE: "playlist-add",
  ARTIST: "user", ALBUM: "disc", BROADCAST: "radio", PEOPLE_GROUP: "user", SHARE: "link",
  KEEP: "pin", KEEP_OFF: "pin", BOOKMARK_BORDER: "bookmark", BOOKMARK: "bookmark", ADD_CIRCLE: "bookmark",
  FAVORITE: "heart", UNFAVORITE: "heart", NOT_INTERESTED: "ban", VISIBILITY_OFF: "ban",
  REMOVE_FROM_HISTORY: "history", SUBSCRIBE: "user-plus", CHECK: "check",
};
/** What to say once YouTube Music has it (by the entry's icon); else its own text. */
const MENU_DONE = {
  QUEUE_PLAY_NEXT: "Plays next", ADD_TO_REMOTE_QUEUE: "Added to the queue", KEEP: "Pinned to Speed dial",
  KEEP_OFF: "Unpinned from Speed dial", NOT_INTERESTED: "Got it: you'll see less like this",
  REMOVE_FROM_HISTORY: "Removed from history", FAVORITE: "Added to liked songs", UNFAVORITE: "Removed from liked songs",
};
let ctx = null; // the open menu: { panel, target }

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const ta = h("textarea", { style: "position:fixed;opacity:0" });
    ta.value = text;
    document.body.append(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
  }
}

function openMenu(target, x, y) {
  closeMenu();
  const data = target._menu;
  const entries = data?.menu || [];
  if (!entries.length) return;
  const panel = h("div", { class: "ctx-menu", role: "menu" },
    data.title ? h("div", { class: "ctx-title" }, data.title) : null,
    entries.map((entry) => h("button", {
      class: "ctx-item", role: "menuitem",
      onclick: () => { closeMenu(); runMenu(entry, target); },
    }, h("span", { class: "ctx-icon", icon: MENU_ICONS[entry.icon] || "music" }), entry.text)));
  document.body.append(panel);
  // At the pointer, kept inside the window; it grows from that corner.
  const r = panel.getBoundingClientRect();
  const left = Math.max(8, Math.min(x, innerWidth - r.width - 8));
  const top = Math.max(8, Math.min(y, innerHeight - r.height - 8));
  panel.style.left = `${left}px`;
  panel.style.top = `${top}px`;
  panel.style.transformOrigin = `${x - left}px ${y - top}px`;
  motion(panel, [{ opacity: 0, transform: "scale(.9)" }, { opacity: 1, transform: "none" }], { duration: 180, easing: EASE });
  target.classList.add("ctx-on");
  ctx = { panel, target };
}

/** A small menu of choices under a button (the Library's Sort by), drawn
    like the right-click menu. `choices`: [{ text, selected, pick }]. */
function openChoices(anchor, choices) {
  closeMenu();
  const panel = h("div", { class: "ctx-menu", role: "menu" },
    choices.map((c) => h("button", {
      class: `ctx-item${c.selected ? " selected" : ""}`, role: "menuitemradio", "aria-checked": c.selected ? "true" : "false",
      onclick: () => { closeMenu(); if (!c.selected) c.pick(); },
    }, h("span", { class: "ctx-icon", icon: c.selected ? "check" : null }), c.text)));
  document.body.append(panel);
  const a = anchor.getBoundingClientRect();
  const r = panel.getBoundingClientRect();
  panel.style.left = `${Math.max(8, Math.min(a.right - r.width, innerWidth - r.width - 8))}px`;
  panel.style.top = `${Math.min(a.bottom + 6, innerHeight - r.height - 8)}px`;
  panel.style.transformOrigin = "top right";
  motion(panel, [{ opacity: 0, transform: "translateY(-6px) scale(.96)" }, { opacity: 1, transform: "none" }], { duration: 180, easing: EASE });
  anchor.classList.add("ctx-on");
  ctx = { panel, target: anchor, anchor };
}

function closeMenu() {
  if (!ctx) return;
  const { panel, target } = ctx;
  ctx = null;
  target.classList.remove("ctx-on");
  const fade = motion(panel, [{ opacity: 1 }, { opacity: 0, transform: "scale(.96)" }], { duration: 120, easing: "ease-in" });
  if (fade) fade.onfinish = () => panel.remove(); else panel.remove();
}

async function runMenu(entry, target) {
  if (entry.action === "play") play(entry.play);
  else if (entry.action === "open") openView(entry.open);
  else if (entry.action === "link") { await copyText(entry.link); toast("Link copied"); }
  else if (entry.action === "service") {
    try {
      await invoke("menu_action", { endpoint: entry.endpoint });
    } catch (e) {
      toast(`Couldn't do that: ${e}`, true);
      return;
    }
    toast(MENU_DONE[entry.icon] || entry.text);
    // Gone from where it was shown: it leaves the list.
    if (entry.icon === "REMOVE_FROM_HISTORY" || entry.icon === "NOT_INTERESTED") {
      const away = motion(target, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.92)" }],
        { duration: 220, easing: "ease-in", fill: "forwards" });
      if (away) away.onfinish = () => target.remove(); else target.remove();
    }
    // Speed dial changed: Home loads it again next time.
    if (entry.icon === "KEEP" || entry.icon === "KEEP_OFF") FEEDS.home.loaded = false;
  }
}

function wireMenus() {
  document.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    let el = e.target;
    while (el && !el._menu) el = el.parentElement;
    if (el) openMenu(el, e.clientX, e.clientY);
    else closeMenu();
  }, true);
  // A click outside closes it; on the button that opened it, the button's
  // own click does (so it opens and closes like a dropdown).
  document.addEventListener("pointerdown", (e) => {
    if (ctx && !ctx.panel.contains(e.target) && !ctx.anchor?.contains(e.target)) closeMenu();
  }, true);
  document.addEventListener("keydown", (e) => {
    if (!ctx) return;
    const items = [...ctx.panel.querySelectorAll(".ctx-item")];
    const at = items.indexOf(document.activeElement);
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeMenu(); }
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      items[(at + step + items.length) % items.length]?.focus();
    }
  }, true);
  // Scrolling the page (not the menu), resizing or leaving the window closes it.
  window.addEventListener("wheel", (e) => { if (ctx && !ctx.panel.contains(e.target)) closeMenu(); }, { passive: true });
  for (const type of ["resize", "blur"]) window.addEventListener(type, closeMenu);
}

/* ================================================================ release notes
   Release notes (About) and the update dialog show GitHub's notes in the
   app instead of the browser, as the SmartHome app does. They're Markdown; renderNotes draws the common parts
   (headings, lists, bold, `code`, code blocks, links, rules). Everything is
   escaped first, so text in a release can never become HTML, and links only
   open http(s) addresses, in the browser. */
function inlineMd(text) {
  // Split out `code` first so nothing inside it is touched.
  return text.split(/(`[^`]+`)/).map((part) => {
    if (/^`[^`]+`$/.test(part)) return `<code>${esc(part.slice(1, -1))}</code>`;
    let out = esc(part);
    out = out.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, t, u) => `<a data-url="${u}">${t}</a>`);
    out = out.replace(/(^|[\s(])(https?:\/\/[^\s<)]+)/g, (_, pre, u) => `${pre}<a data-url="${u}">${u}</a>`);
    out = out.replace(/\*\*(.+?)\*\*/g, "<b>$1</b>");
    return out;
  }).join("");
}

function renderNotes(md) {
  const out = [];
  let para = [], list = null, code = null;
  const flushPara = () => { if (para.length) out.push(`<p>${inlineMd(para.join(" "))}</p>`); para = []; };
  const flushList = () => { if (list) out.push(`<ul>${list.map((li) => `<li>${inlineMd(li)}</li>`).join("")}</ul>`); list = null; };
  for (const line of md.replace(/\r\n?/g, "\n").split("\n")) {
    if (code) {
      if (/^\s*```/.test(line)) { out.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`); code = null; }
      else code.push(line);
      continue;
    }
    let m;
    if (/^\s*```/.test(line)) { flushPara(); flushList(); code = []; }
    else if (!line.trim()) { flushPara(); flushList(); }
    else if ((m = line.match(/^\s*(#{1,6})\s+(.*)$/))) {
      flushPara(); flushList();
      const tag = m[1].length <= 2 ? "h4" : "h5";
      out.push(`<${tag}>${inlineMd(m[2].replace(/\s*#+\s*$/, ""))}</${tag}>`);
    }
    else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) { flushPara(); flushList(); out.push("<hr>"); }
    else if ((m = line.match(/^\s*[-*+]\s+(.*)$/))) { flushPara(); (list ||= []).push(m[1]); }
    else if (list && /^\s+\S/.test(line)) list[list.length - 1] += " " + line.trim(); // wrapped list item
    else { flushList(); para.push(line.trim()); }
  }
  if (code) out.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`);
  flushPara(); flushList();
  return out.join("");
}

/* The pop-up grows out of the button it was opened from and shrinks back
   into it (the SmartHome app's morph): a ghost box travels between the
   two while the card fades in or out. The button is hidden meanwhile, so
   it looks lifted out of the page. */
const MORPH_OPEN_MS = 440;
const MORPH_CLOSE_MS = 360;
const MORPH_EASE = "cubic-bezier(.2,.9,.25,1)";

function setMorphHidden(sel) {
  let st = $("#morph-hide");
  if (!st) {
    st = document.createElement("style");
    st.id = "morph-hide";
    document.head.append(st);
  }
  st.textContent = sel ? `${sel} { visibility: hidden !important; }` : "";
}

/** The source's box and look, or null if it's gone or off screen. */
function morphSource(sel) {
  const el = sel && $(sel);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  if (!r.width || r.bottom < 0 || r.top > innerHeight) return null;
  const cs = getComputedStyle(el);
  const clear = cs.backgroundColor === "rgba(0, 0, 0, 0)" || cs.backgroundColor === "transparent";
  // Pill buttons use a 999px radius: clamp it to half the height so the
  // corners round off smoothly into the card's.
  const radius = `${Math.min(parseFloat(cs.borderRadius) || 0, r.height / 2, r.width / 2)}px`;
  return { r, bg: clear ? null : cs.backgroundColor, radius };
}

const ghostBox = (r) => ({ left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` });

/** Stops a morph that's still running (a quick open-close-open). */
function stopMorph(modal) {
  const m = modal._morph;
  if (!m) return null;
  m.anims.forEach((a) => a.cancel());
  m.ghost?.remove();
  modal._morph = null;
  return m.sel;
}

function morphOpen(modal, sel) {
  stopMorph(modal);
  modal._morphSel = sel;
  modal.hidden = false;
  if (reduceMotion()) { fade(modal, true); return; }
  const card = $(".modal-card", modal);
  const ccs = getComputedStyle(card);
  const src = morphSource(sel);
  const anims = [modal.animate(
    [{ backgroundColor: "rgba(0,0,0,0)" }, { backgroundColor: getComputedStyle(modal).backgroundColor }],
    { duration: MORPH_OPEN_MS, easing: "ease-out" })];
  modal._morph = { anims, ghost: null, sel };
  if (!src) {
    anims.push(card.animate([{ opacity: 0, transform: "scale(.96)" }, { opacity: 1, transform: "none" }],
      { duration: 260, easing: MORPH_EASE }));
    return;
  }
  setMorphHidden(sel);
  const ghost = h("div", { class: "morph-ghost" });
  modal.prepend(ghost);
  modal._morph.ghost = ghost;
  const g = ghost.animate([
    { ...ghostBox(src.r), borderRadius: src.radius, backgroundColor: src.bg || ccs.backgroundColor },
    { ...ghostBox(card.getBoundingClientRect()), borderRadius: ccs.borderRadius, backgroundColor: ccs.backgroundColor },
  ], { duration: MORPH_OPEN_MS, easing: MORPH_EASE, fill: "forwards" });
  // The card's content appears once the ghost is most of the way there.
  anims.push(g, card.animate([{ opacity: 0 }, { opacity: 0, offset: 0.5 }, { opacity: 1 }],
    { duration: MORPH_OPEN_MS, easing: "ease-out" }));
  g.onfinish = () => { ghost.remove(); modal._morph = null; };
}

function morphClose(modal) {
  const sel = stopMorph(modal) ?? modal._morphSel;
  modal._morphSel = null;
  const finish = () => { modal.hidden = true; setMorphHidden(null); stopMorph(modal); };
  if (modal.hidden) { finish(); return; }
  if (reduceMotion()) { const f = fade(modal, false, 250); modal._morph = { anims: [f], ghost: null, sel }; f.onfinish = finish; return; }
  const card = $(".modal-card", modal);
  const ccs = getComputedStyle(card);
  const dst = morphSource(sel);
  const anims = [modal.animate(
    [{ backgroundColor: getComputedStyle(modal).backgroundColor }, { backgroundColor: "rgba(0,0,0,0)" }],
    { duration: MORPH_CLOSE_MS, easing: "ease-in", fill: "forwards" })];
  modal._morph = { anims, ghost: null, sel };
  if (!dst) {
    const f = card.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.96)" }],
      { duration: 200, easing: "ease-in", fill: "forwards" });
    anims.push(f);
    f.onfinish = finish;
    return;
  }
  const ghost = h("div", { class: "morph-ghost" });
  modal.prepend(ghost);
  modal._morph.ghost = ghost;
  const g = ghost.animate([
    { ...ghostBox(card.getBoundingClientRect()), borderRadius: ccs.borderRadius, backgroundColor: ccs.backgroundColor },
    { ...ghostBox(dst.r), borderRadius: dst.radius, backgroundColor: dst.bg || ccs.backgroundColor },
  ], { duration: MORPH_CLOSE_MS, easing: MORPH_EASE, fill: "forwards" });
  // Content goes first, so only the shape travels back.
  anims.push(g, card.animate([{ opacity: 1 }, { opacity: 0, offset: 0.35 }, { opacity: 0 }],
    { duration: MORPH_CLOSE_MS, fill: "forwards" }));
  g.onfinish = finish;
}

/* ================================================================ updates
   As in the SmartHome app. Settings → General → "Pre-release updates" picks
   the channel (off = releases only, on = pre-releases too). On Linux the
   package manager updates the app, so the switch changes its repository
   instead (channel.rs). About has one button for it all, and it only ever
   targets the highest version of the channel:
     newest > running   Update
     otherwise          Check for updates (it never downgrades)
   The check runs at startup and every 24 hours (looked at hourly, so a
   computer that slept catches up). When it finds a newer version that can be
   installed here, the update dialog asks: Update, or Skip (that version
   isn't offered again; the next one is). Nothing installs on its own. */
let updInfo = null;   // last check_updates result
let updChecked = 0;   // Date.now() of the last successful check
let updPrompted = ""; // the version the dialog last asked about this run
let installing = false;
let channel = null;   // Linux: the package manager's repository (update_channel)
let switching = false; // Linux: the password prompt is open
let switchedNote = null; // Linux: [text, command] shown after switching
let toastTimer = 0;
const DAY_MS = 24 * 60 * 60 * 1000;

function toast(message, bad = false) {
  dlog(`Toast: ${message}`, bad ? "WARN" : "DEBUG");
  const t = $("#toast");
  t.textContent = message;
  t.classList.toggle("bad", bad);
  t.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove("show"), bad ? 5000 : 2600);
}

/** A spinner in the button while `fn` runs; the button's label comes back after. */
async function withSpinner(btn, fn) {
  const html = btn.innerHTML;
  btn.disabled = true;
  btn.innerHTML = `<span class="spin"></span>${html}`;
  try { return await fn(); }
  finally { btn.disabled = false; btn.innerHTML = html; }
}

const PLATFORM_NAMES = { linux: "Linux", windows: "Windows", macos: "macOS" };
const INSTALL_NAMES = { package: "system package", portable: "portable exe", debug: "debug build" };
const platformName = () => PLATFORM_NAMES[info.os] || info.os || "this platform";

/** Linux: the package manager's repository decides, elsewhere the setting. */
const wantsPrerelease = () => !!(channel ? channel.prerelease : settings.updatePrerelease);

/** Reads the repository again: add-repo.sh may have changed it meanwhile. */
async function loadChannel() {
  channel = await invoke("update_channel");
  renderChannel();
}

function renderChannel() {
  const box = $("#set-prerelease");
  if (!switching) box.checked = wantsPrerelease();
  box.disabled = installing || switching || (!!channel && !channel.canSwitch);
  const [text, command] = channel?.note ? [channel.note, channel.fix] : switchedNote || ["", ""];
  const note = $("#channel-note");
  note.innerHTML = esc(text) + (command ? `<code>${esc(command)}</code>` : "");
  note.hidden = !text;
}

/** Linux: the system asks for the password, then the repository is switched. */
async function switchChannel(prerelease) {
  switching = true;
  renderChannel();
  try {
    if (await invoke("set_update_channel", { prerelease })) {
      switchedNote = [prerelease
        ? "Switched to pre-releases. You get the newest one with your next system update, or with:"
        : `Switched to normal releases. You keep v${info.version} until a newer one is out. To update:`,
      channel.updateCommand];
    }
  } catch (e) {
    toast(`Couldn't switch: ${e}`, true);
  } finally {
    switching = false;
    await loadChannel(); // puts the switch back if nothing changed
  }
}

/** The release the button would install, or null when there's nothing to do. */
function installTarget() {
  return updInfo?.newer ? updInfo.releases[0] : null;
}

/** Why the target can't be installed here ("" if it can). */
function installBlocked(r) {
  if (!r) return "";
  if (!updInfo.can_install) return updInfo.install_note;
  if (!r.asset_url) return `${r.version} has no download for ${platformName()}.`;
  return "";
}

function lastCheckedText() {
  if (!updChecked) return "Never";
  const at = new Date(updChecked);
  const time = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(updChecked).setHours(0, 0, 0, 0)) / DAY_MS);
  return days === 0 ? `Today, ${time}` : days === 1 ? `Yesterday, ${time}` : `${at.toLocaleDateString()}, ${time}`;
}

/** `quiet`: no "you're up to date" message. `prompt`: show the update dialog if there's one to install. */
async function checkUpdates(quiet, prompt = false) {
  const pill = $("#update-pill");
  try {
    await loadChannel();
    const prerelease = wantsPrerelease();
    const kind = prerelease ? "pre-releases" : "releases";
    const u = await invoke("check_updates", { prerelease });
    if (prerelease !== wantsPrerelease()) return; // channel switched meanwhile
    updInfo = u;
    updChecked = Date.now();
    pill.classList.remove("ok", "warn", "bad");
    pill.classList.add(u.newer ? "warn" : "ok");
    $("#about-version").textContent = u.newer
      ? `Update available · ${u.newest}`
      : u.ahead ? `Newer than all ${kind} · v${u.current}` : `Up to date · v${u.current}`;
    $("#about-checked").textContent = lastCheckedText();
    renderUpdateButton();
    if (u.newer && !(prompt && promptUpdate()) && !quiet) toast(`YouTube Music Desktop ${u.newest} is available`);
    else if (!quiet && !u.newer) {
      toast(!u.releases.length ? `No ${kind} published yet`
        : u.ahead ? `You're on a newer version than all ${kind}` : "You're on the latest version");
    }
  } catch (e) {
    dlog(`update check failed: ${e}`, "WARN");
    if (!quiet) toast(`Couldn't check for updates: ${e}`, true);
  }
}

/** Startup, then hourly: check again once a day has passed. */
function scheduleUpdateChecks() {
  checkUpdates(true, true);
  setInterval(() => { if (Date.now() - updChecked >= DAY_MS && !installing) checkUpdates(true, true); }, 60 * 60 * 1000);
}

/** Shows the update dialog for a newer version; true if it did. */
function promptUpdate() {
  const r = installTarget();
  if (!r || r.relation !== "newer" || installBlocked(r)) return false;
  if (r.version === settings.updateSkipped || r.version === updPrompted) return false;
  updPrompted = r.version;
  fillUpdateDialog(r, false);
  dlog(`Update dialog: ${r.version} is available (running ${info.version})`);
  morphOpen($("#update-modal"), null);
  return true;
}

/** `confirm`: About's button opened it (Cancel instead of Skip, nothing remembered). */
function fillUpdateDialog(r, confirm) {
  const modal = $("#update-modal");
  modal.dataset.confirm = confirm ? "1" : "";
  const date = r.date ? new Date(r.date).toLocaleDateString([], { year: "numeric", month: "long", day: "numeric" }) : "";
  $("#upd-modal-title").textContent = `Update to ${r.version}?`;
  $("#upd-modal-meta").textContent = [r.name && r.name !== r.version ? r.name : "", date, `you have v${info.version}`].filter(Boolean).join(" · ");
  $("#upd-modal-body").innerHTML = r.body ? renderNotes(r.body) : `<p class="notes-empty">This release has no notes.</p>`;
  $("#upd-modal-body").scrollTop = 0;
  $("#upd-modal-after").textContent = `Downloads ${r.asset_name} from GitHub. The app restarts when it's done.`;
  $("#upd-modal-skip").textContent = confirm ? "Cancel" : "Skip";
}

function closeUpdateDialog(update) {
  const modal = $("#update-modal");
  const r = installTarget();
  const confirm = modal.dataset.confirm === "1";
  dlog(`Update dialog: ${update ? "Update" : confirm ? "Cancel" : "Skip"}${r ? ` (${r.version})` : ""}`);
  morphClose(modal);
  if (!update) {
    if (!confirm && r) saveSettings({ updateSkipped: r.version });
    return;
  }
  showPage("about"); // the download progress is shown there
  installUpdate();
}

/** "Update" when there's something installable, else "Check for updates". */
function renderUpdateButton() {
  if (installing) return; // the button is showing a spinner
  const r = installTarget();
  const why = installBlocked(r);
  const b = $("#btn-updates");
  const mode = !r || why ? "check" : "update";
  b.textContent = mode === "check" ? "Check for updates" : "Update";
  b.classList.toggle("primary", mode !== "check");
  b.classList.toggle("secondary", mode === "check");
  b.dataset.mode = mode;
  $("#upd-note").textContent = why;
  $("#upd-note").hidden = !why;
}

function showProgress(done, total) {
  $("#upd-progress").hidden = false;
  const mb = (n) => (n / 1048576).toFixed(1);
  $("#upd-bar").style.width = total ? `${Math.min(100, (done * 100) / total)}%` : "0";
  $("#upd-progress-text").textContent =
    total && done >= total ? "Installing and restarting…"
    : total ? `Downloading… ${mb(done)} of ${mb(total)} MB`
    : done ? `Downloading… ${mb(done)} MB` : "Starting download…";
}

async function installUpdate() {
  const r = installTarget();
  if (!r || installing || installBlocked(r)) return;
  installing = true;
  const btn = $("#btn-updates");
  btn.disabled = true;
  btn.innerHTML = `<span class="spin"></span>Installing`;
  renderChannel();
  showProgress(0, 0);
  try {
    // The app restarts and this never returns, unless it fails.
    toast(await invoke("install_update", { version: r.version, prerelease: updInfo.prerelease }));
  } catch (e) {
    toast(`Couldn't install ${r.version}: ${e}`, true);
  } finally {
    installing = false;
    btn.disabled = false;
    renderChannel();
    $("#upd-progress").hidden = true;
    renderUpdateButton();
  }
}

async function onUpdateButton() {
  const btn = $("#btn-updates");
  if (btn.dataset.mode === "update") {
    // The dialog shows what's coming and is the confirmation.
    fillUpdateDialog(installTarget(), true);
    morphOpen($("#update-modal"), "#btn-updates");
    return;
  }
  await withSpinner(btn, () => checkUpdates(false));
  renderUpdateButton();
}

/* Release notes on About: of what Update would install, else of the
   running version, else of the newest. Checks first if that hasn't
   happened yet. */
async function openReleaseNotes() {
  if (!updInfo) await withSpinner($("#btn-releases"), () => checkUpdates(true));
  const r = installTarget() || updInfo?.releases.find((x) => x.relation === "same") || updInfo?.releases[0];
  if (!r) { toast(updInfo ? "No releases to show notes for" : "Couldn't load the release notes", !updInfo); return; }
  $("#notes-title").textContent = r.name && r.name !== r.version ? r.name : `Version ${r.version}`;
  const date = r.date ? new Date(r.date).toLocaleDateString([], { year: "numeric", month: "long", day: "numeric" }) : "";
  $("#notes-meta").textContent = [`v${r.version}`, date, r.relation === "same" ? "installed" : ""].filter(Boolean).join(" · ");
  $("#notes-body").innerHTML = r.body ? renderNotes(r.body) : `<p class="notes-empty">This release has no notes.</p>`;
  $("#notes-body").scrollTop = 0;
  $("#notes-github").hidden = !r.url;
  $("#notes-github").dataset.url = r.url || "";
  morphOpen($("#notes-modal"), "#btn-releases");
}

const closeReleaseNotes = () => morphClose($("#notes-modal"));

function renderAbout() {
  $("#about-platform").textContent = info.install ? `${platformName()} (${INSTALL_NAMES[info.install] || info.install})` : platformName();
  if (!updInfo) $("#about-version").textContent = `v${info.version}`;
  $("#about-checked").textContent = lastCheckedText();
}

function wireReleaseNotes() {
  const notes = $("#notes-modal");
  const upd = $("#update-modal");
  $("#btn-releases").addEventListener("click", openReleaseNotes);
  $("#btn-updates").addEventListener("click", onUpdateButton);
  $("#notes-close").addEventListener("click", closeReleaseNotes);
  $("#notes-github").addEventListener("click", (e) => {
    const url = e.currentTarget.dataset.url;
    if (url) call("open_external", { url });
  });
  $("#upd-modal-skip").addEventListener("click", () => closeUpdateDialog(false));
  $("#upd-modal-update").addEventListener("click", () => closeUpdateDialog(true));
  $("#set-prerelease").addEventListener("change", async (e) => {
    const before = wantsPrerelease();
    if (channel) {
      await switchChannel(e.target.checked);
      if (wantsPrerelease() === before) return;
    } else {
      await saveSettings({ updatePrerelease: e.target.checked });
    }
    updInfo = null; // the result belongs to the other channel now
    updPrompted = "";
    checkUpdates(true);
  });
  for (const modal of [notes, upd]) {
    modal.addEventListener("click", (e) => {
      if (e.target === modal) (modal === notes ? closeReleaseNotes() : closeUpdateDialog(false));
      const link = e.target.closest("a[data-url]");
      if (link) call("open_external", { url: link.dataset.url });
    });
  }
  // Esc closes a dialog first, before anything behind it. Esc on the update
  // dialog is Skip (or Cancel), as clicking outside it is.
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (!notes.hidden) { e.preventDefault(); e.stopPropagation(); closeReleaseNotes(); }
    else if (!upd.hidden) { e.preventDefault(); e.stopPropagation(); closeUpdateDialog(false); }
  }, true);
  // The tray menu's Check for updates: About, and its button.
  listen("tray-check-updates", () => {
    if (nowOpen()) closeNow();
    showPage("about");
    onUpdateButton();
  });
  listen("update-progress", (e) => { if (installing) showProgress(e.payload.done, e.payload.total); });
}

/* ================================================================ now playing
   The ⌃ button's view: the cover large on the left, and YouTube Music's
   tabs on the right. Up next is the engine's own queue (the "queue"
   event); Related is a browse page named by the queue; Lyrics come from
   lyrics.rs ("lyrics" event) and Comments from the API (`comments`). */
let queue = { items: [], chips: [], current: null };
let nowTab = "upnext";
let related = { id: null, el: null };

const nowOpen = () => !$("#now").hidden;

function openNow() {
  const now = $("#now");
  now._closing?.cancel();
  now._closing = null;
  if (!now.hidden) return;
  now.hidden = false;
  $("#btn-expand").classList.add("open"); // the chevron turns over (CSS)
  $("#btn-expand").title = "Close the player";
  renderNowCover();
  showNowTab(nowTab);
  $(".q-row.current")?.scrollIntoView({ block: "center" });
  if (reduceMotion()) fade(now, true);
  else {
    now.animate([{ opacity: 0, transform: "translateY(28px)" }, { opacity: 1, transform: "none" }],
      { duration: 280, easing: "cubic-bezier(.2,.9,.25,1)" });
  }
}

function closeNow() {
  const now = $("#now");
  if (now.hidden || now._closing) return;
  $("#btn-expand").classList.remove("open");
  $("#btn-expand").title = "Open the player";
  setLyricsOpen(false);
  now._closing = reduceMotion()
    ? fade(now, false, 250)
    : now.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(28px)" }],
      { duration: 180, easing: "ease-in" });
  // Once hidden, the fade is cancelled: a finished fade-out that holds its
  // last frame (opacity 0) would otherwise keep the view invisible the next
  // time it opens (it stayed "open" but unseen).
  now._closing.onfinish = () => { now.hidden = true; now._closing?.cancel(); now._closing = null; };
}

/* The song's cover. js/player.js lists every picture it can find, best
   first: YouTube Music's own artwork, then guesses from the video ID
   (maxresdefault, which many videos don't have, then hqdefault, which they
   all do). The first one that actually loads is used, in the player bar and
   the Now playing view. Missing ones fail to load, or come back as
   YouTube's 120×90 grey placeholder: both are skipped. */
let cover = { key: "", src: "" };
const artTried = new Map(); // url -> true (loads) / false (doesn't)

function loadsAsArtwork(url) {
  if (artTried.has(url)) return Promise.resolve(artTried.get(url));
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => { const ok = img.naturalWidth > 120; artTried.set(url, ok); resolve(ok); };
    img.onerror = () => { artTried.set(url, false); resolve(false); };
    img.src = url;
  });
}

async function resolveArtwork(s) {
  const list = s.id ? s.artwork || [] : [];
  const key = `${s.id}|${list.join(" ")}`;
  if (key === cover.key) return;
  cover.key = key;
  let src = "";
  for (const url of list) {
    if (await loadsAsArtwork(url)) { src = url; break; }
    if (cover.key !== key) return; // another song meanwhile
  }
  if (cover.key !== key) return;
  // Nothing loaded: keep showing the last good picture of this same song.
  if (!src && cover.id === s.id && cover.src) return;
  cover.src = src;
  cover.id = s.id;
  showArtwork($("#np-art"), src);
  renderNowCover();
}

function showArtwork(el, src) {
  if (el.dataset.src === src) return;
  el.dataset.src = src;
  el.style.backgroundImage = src ? `url("${src.replace(/"/g, "%22")}")` : "";
  el.classList.toggle("has-art", !!src);
}

function renderNowCover() {
  showArtwork($("#now-cover"), player?.id ? cover.src : "");
}

/** The white line under the chosen tab slides to it. */
function placeNowInd(animate = true) {
  const tab = $(`.now-tab[data-tab="${nowTab}"]`);
  const ind = $("#now-tab-ind");
  if (!tab || !nowOpen()) return;
  if (!animate) ind.style.transition = "none";
  ind.style.left = `${tab.offsetLeft}px`;
  ind.style.width = `${tab.offsetWidth}px`;
  if (!animate) { ind.offsetHeight; ind.style.transition = ""; }
}

function showNowTab(name) {
  const changed = name !== nowTab;
  nowTab = name;
  $$(".now-tab").forEach((t) => t.classList.toggle("active", t.dataset.tab === name));
  placeNowInd(changed);
  const body = $("#now-body");
  if (changed) body.scrollTop = 0;
  // Lyrics are looked up only while their tab is on screen.
  setLyricsOpen(name === "lyrics");
  if (name === "upnext") renderQueue();
  else if (name === "related") renderRelated();
  else if (name === "lyrics") renderLyrics();
  else renderComments();
}

function nowNote(icon, title, text) {
  return h("div", { class: "empty" }, h("div", { class: "empty-icon", icon }), h("h3", {}, title), h("p", {}, text));
}

function onQueue(q) {
  queue = q || { items: [], chips: [], current: null };
  if (!nowOpen()) return;
  if (nowTab === "upnext") renderQueue();
  if (nowTab === "related" && (queue.related?.browseId || null) !== related.id) renderRelated();
}

function renderQueue() {
  const body = $("#now-body");
  if (!queue.items.length) {
    body.replaceChildren(nowNote("playlist", "Nothing in the queue", "Play a song, an album or a playlist."));
    return;
  }
  const head = h("div", { class: "q-head" },
    h("div", {}, h("div", { class: "q-from" }, queue.title || "Playing from"), h("div", { class: "q-src" }, queue.source || "")));
  const chips = queue.chips.length
    ? h("div", { class: "q-chips" }, queue.chips.map((c, i) => h("button", {
      class: `chip${c.selected ? " selected" : ""}`,
      onclick: () => call("player_command", { action: "queue_chip", value: i }),
    }, c.text)))
    : "";
  const keep = body.scrollTop;
  body.replaceChildren(head, chips, h("div", { class: "q-list" }, queue.items.map(qRow)));
  body.scrollTop = keep;
}

/** A queue row. Clicking it plays it in the engine's queue; the current
 * one plays or pauses. */
function qRow(item, i) {
  const current = i === queue.current;
  return h("div", {
    class: `q-row${current ? " current" : ""}`,
    onclick: () => (current ? togglePlay() : call("player_command", { action: "queue_play", value: i })),
  },
  h("div", { class: "q-thumb" }, picture(item.thumbnail, "music"),
    h("span", { class: "q-icon", icon: current && player?.status === "Playing" ? "pause" : "play" })),
  h("div", { class: "q-text" },
    h("div", { class: "q-title", title: item.title }, item.title),
    h("div", { class: "q-sub runs" }, runs(item.subtitle))),
  h("div", { class: "q-dur" }, item.duration || ""));
}

/** Related: the browse page the queue names for the current song, kept
 * until the song changes. */
async function renderRelated() {
  const body = $("#now-body");
  const target = queue.related;
  if (!target) {
    related = { id: null, el: null };
    body.replaceChildren(nowNote("playlist", "Nothing related yet", "Play a song to see music like it."));
    return;
  }
  if (related.id === target.browseId) {
    if (related.el) body.replaceChildren(related.el);
    return;
  }
  related = { id: target.browseId, el: null };
  body.replaceChildren(stateEl("loading"));
  try {
    const page = await invoke("browse", { browseId: target.browseId, params: target.params });
    if (related.id !== target.browseId) return;
    related.el = h("div", { class: "related" }, page.shelves.map(shelfEl));
    if (nowOpen() && nowTab === "related") body.replaceChildren(related.el);
  } catch (e) {
    if (related.id !== target.browseId) return;
    related = { id: null, el: null };
    if (nowOpen() && nowTab === "related") {
      body.replaceChildren(stateEl("error", `Couldn't load related music: ${e}`, renderRelated));
    }
  }
}

/* ------------------------------------------------ lyrics
   lyrics.rs asks LRCLIB, LastWave and YouTube Music at once and sends the
   best ("lyrics" event). The source is named in small text above them.
   Synced lyrics follow the song: the current line is lit and kept in the
   middle (unless you scrolled in the last few seconds), and clicking a line
   seeks there. The position comes every 500 ms; in between it's counted on
   from the clock, so the highlight moves on time. */
let lyrics = { view: null, open: false, lines: [], active: -1, frame: 0, userScroll: 0 };
let playerAt = 0; // performance.now() of the last player-state

function setLyricsOpen(open) {
  if (lyrics.open === open) return;
  lyrics.open = open;
  if (!open) cancelAnimationFrame(lyrics.frame);
  invoke("lyrics_panel", { open })
    .then((view) => { if (open) onLyrics(view); })
    .catch((e) => dlog(`lyrics_panel failed: ${e}`, "WARN"));
}

function onLyrics(view) {
  lyrics.view = view;
  if (nowOpen() && nowTab === "lyrics") renderLyrics();
}

function renderLyrics() {
  const body = $("#now-body");
  cancelAnimationFrame(lyrics.frame);
  lyrics.lines = [];
  lyrics.active = -1;
  const view = lyrics.view;
  if (!player?.id) {
    body.replaceChildren(nowNote("music", "No lyrics yet", "Play a song to see its lyrics."));
    return;
  }
  if (!view || view.videoId !== player.id || view.status === "idle" || view.status === "loading") {
    body.replaceChildren(stateEl("loading"));
    return;
  }
  if (view.status !== "found") {
    body.replaceChildren(nowNote("music", "No lyrics available", "None of the lyrics sources have this song."));
    return;
  }
  const name = view.providerUrl
    ? h("a", { class: "ly-provider", onclick: () => call("open_external", { url: view.providerUrl }) }, view.provider)
    : h("span", { class: "ly-provider" }, view.provider);
  const source = h("div", { class: "ly-source" }, "Lyrics from ", name, view.credit ? ` · ${view.credit}` : "");
  const lines = view.lines.map((l) => {
    if (!view.synced) return h("div", { class: `ly-line plain${l.text ? "" : " gap"}` }, l.text);
    return h("div", {
      class: `ly-line synced${l.text ? "" : " pause"}`,
      title: "Play from here",
      onclick: () => { lyrics.userScroll = 0; call("player_command", { action: "seek", value: l.time }); },
    }, l.text || "♪");
  });
  lyrics.lines = lines;
  body.replaceChildren(h("div", { class: `lyrics${view.synced ? " is-synced" : ""}` }, source, ...lines));
  if (view.synced) followLyrics(true);
}

/** The song's position now, counted on from the last report while playing. */
function songPosition() {
  if (!player) return 0;
  const moved = player.status === "Playing" ? (performance.now() - playerAt) / 1000 : 0;
  return (player.position || 0) + moved;
}

function followLyrics(first = false) {
  const view = lyrics.view;
  if (!view?.synced || !nowOpen() || nowTab !== "lyrics" || !lyrics.lines.length) return;
  // During an ad the position is the ad's: hold the lyrics where they are.
  if (player?.ad) { lyrics.frame = requestAnimationFrame(() => followLyrics()); return; }
  // A little early, so the line lights as it's sung rather than after.
  const pos = songPosition() + 0.2;
  let index = -1;
  for (let i = 0; i < view.lines.length; i++) {
    if (view.lines[i].time <= pos) index = i; else break;
  }
  if (index !== lyrics.active) {
    lyrics.lines.forEach((el, i) => {
      el.classList.toggle("active", i === index);
      el.classList.toggle("past", i < index);
    });
    lyrics.active = index;
    const el = lyrics.lines[Math.max(index, 0)];
    if (el && Date.now() - lyrics.userScroll > 3000) {
      el.scrollIntoView({ block: "center", behavior: first || reduceMotion() ? "auto" : "smooth" });
    }
  }
  lyrics.frame = requestAnimationFrame(() => followLyrics());
}

/* ------------------------------------------------ comments
   From the API, as YouTube Music's Comments tab shows them: the count,
   Top or Newest, 20 at a time (more as you scroll), and each comment's
   replies on request. Loaded once per song. */
let comments = { videoId: null, el: null, list: null, more: null, busy: false };

async function renderComments(force = false) {
  const body = $("#now-body");
  const id = player?.id;
  if (!id) {
    comments = { videoId: null, el: null, list: null, more: null, busy: false };
    body.replaceChildren(nowNote("message", "No comments yet", "Play a song to see its comments."));
    return;
  }
  if (!force && comments.videoId === id && comments.el) { body.replaceChildren(comments.el); return; }
  comments = { videoId: id, el: null, list: null, more: null, busy: true };
  body.replaceChildren(stateEl("loading"));
  try {
    const page = await invoke("comments", { videoId: id });
    if (comments.videoId !== id) return;
    comments.el = commentsEl(page);
    if (nowOpen() && nowTab === "comments") body.replaceChildren(comments.el);
  } catch (e) {
    if (comments.videoId !== id) return;
    comments.videoId = null;
    if (nowOpen() && nowTab === "comments") body.replaceChildren(stateEl("error", `Couldn't load the comments: ${e}`, () => renderComments(true)));
  } finally {
    if (comments.videoId === id) comments.busy = false;
  }
}

function commentsEl(page) {
  if (!page.comments.length) {
    return nowNote("message", "No comments", "This song has no comments, or they're turned off.");
  }
  const list = h("div", { class: "cm-list" }, page.comments.map(commentEl));
  comments.list = list;
  comments.more = page.continuation;
  const sorts = page.sorts.length
    ? h("div", { class: "q-chips" }, page.sorts.map((s) => h("button", {
      class: `chip${s.selected ? " selected" : ""}`,
      onclick: () => { if (!s.selected) sortComments(s.token); },
    }, s.title)))
    : null;
  return h("div", { class: "comments" },
    page.count ? h("div", { class: "cm-count" }, page.count) : null, sorts, list);
}

async function sortComments(token) {
  const id = comments.videoId;
  const body = $("#now-body");
  body.replaceChildren(stateEl("loading"));
  try {
    const page = await invoke("comments_more", { continuation: token });
    if (comments.videoId !== id) return;
    comments.el = commentsEl(page);
    if (nowOpen() && nowTab === "comments") { body.replaceChildren(comments.el); body.scrollTop = 0; }
  } catch (e) {
    if (nowOpen() && nowTab === "comments") body.replaceChildren(stateEl("error", `Couldn't load the comments: ${e}`, () => renderComments(true)));
  }
}

/** Scrolled near the end of the Comments tab: the next 20. */
async function moreComments() {
  const body = $("#now-body");
  if (nowTab !== "comments" || !comments.more || comments.busy || !comments.list) return;
  if (body.scrollTop + body.clientHeight < body.scrollHeight - 400) return;
  const id = comments.videoId;
  comments.busy = true;
  try {
    const page = await invoke("comments_more", { continuation: comments.more });
    if (comments.videoId !== id) return;
    page.comments.forEach((c) => comments.list.append(commentEl(c)));
    comments.more = page.continuation;
  } catch (e) {
    dlog(`more comments failed: ${e}`, "WARN");
    comments.more = null;
  } finally {
    comments.busy = false;
  }
}

function commentEl(c) {
  const author = c.channel
    ? h("button", { class: "link cm-author", onclick: () => openView(c.channel) }, c.author)
    : h("span", { class: "cm-author" }, c.author);
  const replies = h("div", { class: "cm-replies" });
  let token = c.replies;
  let shown = false;
  const loadReplies = async (button) => {
    button.disabled = true;
    try {
      const page = await invoke("comments_more", { continuation: token });
      replies.querySelector(":scope > .cm-more")?.remove();
      page.comments.forEach((r) => replies.append(commentEl(r)));
      token = page.continuation;
      if (token) replies.append(h("button", { class: "link cm-more", onclick: (e) => loadReplies(e.currentTarget) }, "Show more replies"));
      return true;
    } catch (e) {
      dlog(`comment replies failed: ${e}`, "WARN");
      button.disabled = false;
      return false;
    }
  };
  const toggle = c.replies && c.replyCount
    ? h("button", { class: "link cm-toggle", onclick: async (e) => {
      const button = e.currentTarget;
      if (!shown && !replies.childElementCount && !(await loadReplies(button))) return;
      shown = !shown;
      replies.hidden = !shown;
      button.disabled = false;
      button.textContent = shown ? "Hide replies" : `${c.replyCount} ${c.replyCount === "1" ? "reply" : "replies"}`;
    } }, `${c.replyCount} ${c.replyCount === "1" ? "reply" : "replies"}`)
    : null;
  replies.hidden = true;
  return h("div", { class: "cm" },
    h("div", { class: "cm-avatar" }, picture(c.avatar, "user")),
    h("div", { class: "cm-main" },
      h("div", { class: "cm-head" },
        author,
        c.verified || c.creator ? h("span", { class: "cm-badge", icon: "circle-check", title: c.creator ? "Artist" : "Verified" }) : null,
        h("span", { class: "cm-time" }, c.published)),
      h("div", { class: "cm-text" }, c.text),
      h("div", { class: "cm-tools" },
        h("span", { class: "cm-likes" }, h("span", { icon: "thumb-up" }), c.likes || ""),
        c.hearted ? h("span", { class: "cm-heart", icon: "heart", title: "Liked by the creator" }) : null,
        toggle),
      replies));
}

/* ================================================================ debug page */
/** The console only shows the end of the log; Copy all and Save log have all of it. */
const consoleLines = () => (info.debug ? 2000 : 100);

function consoleLine(text) {
  // "   12.345 INFO  message"
  const m = /^(\s*[\d.]+)\s+(\w+)\s+([\s\S]*)$/.exec(text);
  const div = document.createElement("div");
  if (m) {
    div.className = `l-${m[2]}`;
    const t = document.createElement("span"); t.className = "t"; t.textContent = `${m[1].trim()} `;
    const b = document.createElement("b"); b.textContent = `${m[2].padEnd(5)} `;
    div.append(t, b, document.createTextNode(m[3]));
  } else {
    div.textContent = text;
  }
  return div;
}

function appendConsole(lines) {
  const box = $("#console");
  const frag = document.createDocumentFragment();
  lines.forEach((l) => frag.append(consoleLine(l)));
  box.append(frag);
  while (box.childElementCount > consoleLines()) box.firstElementChild.remove();
  if ($("#console-follow").checked) box.scrollTop = box.scrollHeight;
}

/** Stands in for the first sample, which takes 5 s: drawn the same way with
    its text hidden (.perf.loading), so the page doesn't move when the real
    one comes. The numbers only give the boxes their usual size. */
const PERF_LOADING = {
  cpu: 10, ramMb: 1000, vramMb: 100, readKbs: 0, writeKbs: 0, threads: 100, uptime: 0, sysFreeMb: 20480, sysTotalMb: 32768,
  gpu: { name: "GPU", busy: 10, usedMb: 1024, totalMb: 8192 },
  procs: Array.from({ length: 4 }, () => ({ name: "WebKitWebProcess", pid: 1000, cpu: 1, ramMb: 100, vramMb: 100, readKbs: 0, writeKbs: 0, threads: 10 })),
};

/** The Debug page's Performance part: totals, and in debug builds also disk,
    threads, the GPU and each process. The log has those in every build. */
function renderPerf(p) {
  $("#perf").classList.toggle("loading", p === PERF_LOADING);
  $("#perf").setAttribute("aria-busy", String(p === PERF_LOADING));
  const n = (v, digits = 0) => (v === null || v === undefined ? "—" : v.toFixed(digits));
  const tile = (label, value, sub) => h("div", { class: "perf-tile" },
    h("div", { class: "perf-label" }, label), h("div", { class: "perf-value" }, value), sub ? h("div", { class: "perf-sub" }, sub) : null);
  const vram = p.vramMb === null || p.vramMb === undefined ? "—" : `${n(p.vramMb)} MB`;
  const free = `system ${n(p.sysFreeMb / 1024, 1)} of ${n(p.sysTotalMb / 1024, 1)} GB free`;
  if (!info.debug) {
    $("#perf").replaceChildren(h("div", { class: "perf-tiles" },
      tile("CPU", `${n(p.cpu, 1)}%`, "of one core"), tile("Memory", `${n(p.ramMb)} MB`, free), tile("Video memory", vram)));
    return;
  }
  const g = p.gpu;
  const tiles = h("div", { class: "perf-tiles" },
    tile("CPU", `${n(p.cpu, 1)}%`, "of one core"),
    tile("Memory", `${n(p.ramMb)} MB`, free),
    tile("Video memory", vram, g ? `GPU ${n(g.busy)}% busy` : "no GPU numbers"),
    tile("Disk", `${n(p.readKbs)} / ${n(p.writeKbs)}`, "KB/s read / write"),
    tile("Threads", String(p.threads), `up ${Math.floor(p.uptime / 60)} min`));
  const rows = p.procs.map((x) => h("tr", {},
    h("td", {}, x.name), h("td", {}, String(x.pid)), h("td", {}, `${n(x.cpu, 1)}%`), h("td", {}, `${n(x.ramMb)} MB`),
    h("td", {}, x.vramMb === null || x.vramMb === undefined ? "—" : `${n(x.vramMb)} MB`),
    h("td", {}, `${n(x.readKbs)} / ${n(x.writeKbs)}`), h("td", {}, String(x.threads))));
  const table = h("table", { class: "perf-table" },
    h("thead", {}, h("tr", {}, ...["Process", "PID", "CPU", "Memory", "Video memory", "Disk KB/s", "Threads"].map((t) => h("th", {}, t)))),
    h("tbody", {}, rows));
  const gpu = g ? h("p", { class: "perf-gpu" }, `${g.name || "GPU"}: ${n(g.busy)}% busy, ${n((g.usedMb || 0) / 1024, 1)} of ${n((g.totalMb || 0) / 1024, 1)} GB used by all apps`) : null;
  $("#perf").replaceChildren(...[tiles, gpu, table].filter(Boolean));
}

/** The Debug page's log file switch: on, every line also goes to a file. */
async function showLogFile() {
  $("#set-save-log").checked = !!settings.saveLog;
  const path = await invoke("log_file").catch(() => null);
  $("#log-path").textContent = path || "";
  $("#log-path").title = path || "";
}

/** There's a Debug page: always in debug builds, else once it's turned on. */
const debugOn = () => !!info.debug || !!settings.debugPage;

/** Shows the Debug page in the profile menu, and what it has in this build. */
async function showDebug() {
  $$("[data-dev]").forEach((el) => { el.hidden = !info.debug; });
  $$("[data-public]").forEach((el) => { el.hidden = !!info.debug; });
  $("#perf-part").hidden = info.os !== "linux"; // perf.rs has no numbers elsewhere
  renderPerf(PERF_LOADING);
  $('[data-page="debug"]').hidden = false;
  if (info.debug) showLogFile();
  $("#console").replaceChildren();
  appendConsole(await invoke("debug_logs", { limit: consoleLines() }));
}

function hideDebug() {
  $('[data-page="debug"]').hidden = true;
  $("#console").replaceChildren();
  $("#perf").replaceChildren();
  if (currentPage === "debug") showPage("about");
}

/** Release builds: turns the page on or off, and remembers it. */
async function setDebugPage(on) {
  try {
    await invoke("set_debug_page", { on });
  } catch (e) {
    toast(`Couldn't turn the Debug page ${on ? "on" : "off"}: ${e}`, true);
    return;
  }
  settings.debugPage = on;
  if (on) await showDebug(); else hideDebug();
  toast(on ? "The Debug page is on. Click your profile picture to open it." : "The Debug page is off");
}

/** Seven clicks on About's logo turn the Debug page on, as Android does it. */
function wireLogo() {
  const CLICKS = 7;
  let clicks = 0, timer = 0;
  $(".about-icon").addEventListener("click", () => {
    clearTimeout(timer);
    timer = setTimeout(() => { clicks = 0; }, 2000);
    clicks++;
    const left = CLICKS - clicks;
    if (left > 0) {
      if (left <= 3 && !debugOn()) toast(`${left} more ${left === 1 ? "click" : "clicks"} for the Debug page`);
      return;
    }
    clicks = 0;
    if (debugOn()) toast("No need, the Debug page is already on.");
    else setDebugPage(true);
  });
}

async function wireDebug() {
  wireLogo();
  $("#debug-off").addEventListener("click", () => setDebugPage(false));
  $("#set-save-log").addEventListener("change", async (e) => {
    await saveSettings({ saveLog: e.target.checked });
    showLogFile();
  });
  $("#open-logs").addEventListener("click", () => call("open_logs"));
  $$("[data-engine]").forEach((b) => b.addEventListener("click", () => call("debug_engine", { action: b.dataset.engine })));
  $("#console-clear").addEventListener("click", () => { $("#console").innerHTML = ""; });
  $("#console-copy").addEventListener("click", async () => {
    const text = (await invoke("debug_logs")).join("\n");
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Older WebKitGTK: fall back to a hidden text area.
      const ta = document.createElement("textarea");
      ta.value = text; document.body.append(ta); ta.select();
      document.execCommand("copy"); ta.remove();
    }
    const btn = $("#console-copy");
    btn.textContent = "Copied"; setTimeout(() => { btn.textContent = "Copy all"; }, 1200);
  });
  // Asks where to save it; the button waits for the answer.
  $("#save-log").addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      if (await invoke("save_log")) toast("Log saved");
    } catch (err) {
      toast(`Couldn't save the log: ${err}`, true);
    } finally {
      btn.disabled = false;
    }
  });
  if (debugOn()) await showDebug();
  await listen("perf", (e) => { if (debugOn()) renderPerf(e.payload); });
  await listen("log-line", (e) => { if (debugOn()) appendConsole([e.payload]); });
}

/* ================================================================ start */
async function start() {
  drawIcons();
  wireSidebar();
  buildThemeGrid();

  // Commands fail until the backend's setup is done, and on Windows this
  // page can be running before that.
  await invoke("wait_ready");
  dlog(`backend ready at ${ms()} ms`);

  $$("[data-page]").forEach((b) => b.addEventListener("click", () => showPage(b.dataset.page)));
  window.addEventListener("resize", () => placeIndicator(false));
  wireAccount();
  $$("[data-link]").forEach((b) => b.addEventListener("click", () => call("open_external", { url: b.dataset.link })));
  wireSettings();
  wirePlugins();
  wireYtSettings();
  wirePlayer();
  wireMusic();
  wireSearch();
  wireChips();
  wireMenus();
  wireReleaseNotes();
  // Before anything else is awaited: Home doesn't depend on it.
  loadFeed("home");

  info = await invoke("app_info");
  dlog(`app_info answered at ${ms()} ms`);
  renderAbout();
  settings = await invoke("get_settings");
  applySettings();
  // The update channel is a setting, so this waits for settings.
  scheduleUpdateChecks();
  await wireDebug();

  await listen("player-state", (e) => renderPlayer(e.payload));
  await listen("queue", (e) => onQueue(e.payload));
  await listen("lyrics", (e) => onLyrics(e.payload));
  // Scrolling the lyrics yourself pauses following the song for a moment.
  const nowBody = $("#now-body");
  ["wheel", "touchmove"].forEach((type) => nowBody.addEventListener(type, () => { lyrics.userScroll = Date.now(); }, { passive: true }));
  nowBody.addEventListener("scroll", moreComments, { passive: true });
  onQueue(await invoke("get_queue"));
  const setEngine = (status) => {
    dlog(`engine status ${status.status}, signed in ${status.signedIn} (at ${ms()} ms)`, "DEBUG");
    const previous = engine; engine = status; renderAccount(); engineChanged(previous);
    if (previous.signedIn !== engine.signedIn) resetYtSettings();
  };
  await listen("engine-status", (e) => setEngine(e.payload));
  await listen("account-changed", () => { reloadFeeds(); resetYtSettings(); });
  setEngine(await invoke("engine_status"));
  placeIndicator(false);
  dlog(`start-up done at ${ms()} ms`);
}

start().catch((e) => console.error("Start-up failed", e));
