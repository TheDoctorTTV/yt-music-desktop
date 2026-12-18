//! Lyrics lookups for js/lyrics.js. Runs as one async task: page updates and
//! finished downloads arrive as messages, results go to the page with
//! `window.__ytmdLyrics.receive(...)`.
//!
//! Text comes from the chosen provider. Timestamps come separately from
//! LRCLIB, SimpMusic or KuGou, and are used only when their lines match.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use base64::Engine as _;
use regex::Regex;
use reqwest::header::{ACCEPT, USER_AGENT};
use reqwest::Url;
use serde_json::{json, Map, Value};
use tauri::async_runtime::JoinHandle;
use tauri::WebviewWindow;
use tokio::sync::mpsc;
use unicode_normalization::UnicodeNormalization;

use crate::debug;
use crate::player::PlayerState;

const PROVIDERS: [&str; 5] = ["lrclib", "simpmusic", "kugou", "lyricsovh", "genius"];
const TIMING_PROVIDERS: [&str; 3] = ["lrclib", "simpmusic", "kugou"];
const APP_UA: &str = concat!(
    "YouTube Music Desktop/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/thedoctorttv/yt-music-desktop)"
);
const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

re!(TITLE_SUFFIX, r"(?i)\s*[\[(](?:official (?:music )?video|official audio|lyrics?|visualizer)[\])]$");
re!(OST_TAIL, r"(?i)\s*[-|]\s*(?:Honkai\s*:\s*Star Rail|.*\bOST\b).*$");
re!(JP_LABELS, r"(?i)【[^】]*(?:OST|BGM)[^】]*】|「[^」]*(?:主題歌|BGM)[^」]*」");
re!(SUBTITLED, r"\s*字幕付き\s*$");
re!(CREDIT_SPLIT, r"\s+[-–—|]\s+");
re!(NON_WORD, r"[^\p{L}\p{N}]+");
re!(STAMP, r"^\[\d+:\d+(?:\.\d+)?\]");
re!(ANY_STAMP, r"\[\d+:\d+(?:\.\d+)?\]");
re!(WORD_STAMP, r"<\d+:\d+(?:\.\d+)?>");
re!(HEADING, r"^\[[^\]]+\]$");
re!(VIDEO_ID, r"^[A-Za-z0-9_-]{11}$");
re!(DIGITS, r"^\d+$");
re!(ACCESS_KEY, r"^[A-Za-z0-9]{1,128}$");
re!(GENIUS_CONTAINER, r#"(?i)<div\b[^>]*\bdata-lyrics-container\s*=\s*["']true["'][^>]*>"#);
re!(DIV_TAG, r"(?i)<\s*/?\s*div\b[^>]*>");
re!(HTML_SPACE, r"\s+");
re!(HTML_BREAK, r"(?i)<br\s*/?>");
re!(HTML_BLOCK, r"(?i)</?(?:div|p)\b[^>]*>");
re!(HTML_TAG, r"<[^>]*>");
re!(BLANK_LINES, r"\n{3,}");

// ------------------------------------------------------------------ text helpers

/// Lowercase, accents split off, and everything but letters and digits
/// turned into single spaces. Used to compare titles and lyric lines.
fn normalized(value: &str) -> String {
    let value = TITLE_SUFFIX.replace(value, "");
    let value = value.nfkd().collect::<String>().to_lowercase();
    let value = NON_WORD.replace_all(&value, " ");
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn similar(actual: &str, wanted: &str) -> bool {
    if wanted.is_empty() || actual.is_empty() {
        return false;
    }
    actual == wanted
        || actual.starts_with(&format!("{wanted} "))
        || wanted.starts_with(&format!("{actual} "))
}

fn title_similar(actual: &str, wanted: &str) -> bool {
    similar(actual, wanted) || (wanted.chars().count() >= 12 && actual.contains(wanted))
}

fn provider_name(provider: &str) -> &'static str {
    match provider {
        "lrclib" => "LRCLIB",
        "simpmusic" => "SimpMusic",
        "kugou" => "KuGou",
        "genius" => "Genius",
        _ => "Lyrics.ovh",
    }
}

fn static_provider(choice: &str) -> Option<&'static str> {
    PROVIDERS.iter().copied().find(|p| *p == choice)
}

/// Normalized lyric lines without timestamps or [Section] headings.
fn lyric_lines(value: &str, timed_only: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for line in value.split('\n') {
        let mut line = line.trim().to_string();
        let timed = STAMP.is_match(&line);
        if timed_only && !timed {
            continue;
        }
        while STAMP.is_match(&line) {
            line = STAMP.replace(&line, "").into_owned();
        }
        line = WORD_STAMP.replace_all(&line, "").into_owned();
        if HEADING.is_match(&line) {
            continue;
        }
        let clean = normalized(&line);
        if !clean.is_empty() {
            lines.push(clean);
        }
    }
    lines
}

/// Plain text of an HTML fragment: <br> and block tags become line breaks.
fn html_to_text(html: &str) -> String {
    let text = HTML_SPACE.replace_all(html, " ");
    let text = HTML_BREAK.replace_all(&text, "\n");
    let text = HTML_BLOCK.replace_all(&text, "\n");
    let text = HTML_TAG.replace_all(&text, "");
    let text = html_escape::decode_html_entities(&text);
    let text = text.lines().map(str::trim).collect::<Vec<_>>().join("\n");
    BLANK_LINES.replace_all(text.trim(), "\n\n").into_owned()
}

// ------------------------------------------------------------------ results

/// What one provider returned. Empty means "checked, nothing found".
#[derive(Clone, Debug, Default, PartialEq)]
struct Found {
    source: String,
    plain: String,
    synced: String,
}

impl Found {
    fn new(source: &str, plain: &str, synced: &str) -> Self {
        Self {
            source: source.into(),
            plain: plain.into(),
            synced: synced.into(),
        }
    }

    fn has_text(&self) -> bool {
        !self.plain.is_empty() || !self.synced.is_empty()
    }

    fn to_json(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("source".into(), json!(self.source));
        map.insert("plain".into(), json!(self.plain));
        map.insert("synced".into(), json!(self.synced));
        map
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

// ------------------------------------------------------------------ network

struct Response {
    status: u16,
    ok: bool,
    body: Vec<u8>,
    too_large: bool,
    error: String,
}

enum Msg {
    Update(PlayerState),
    Reset,
    Fetched {
        provider: &'static str,
        stage: u8,
        token: u64,
        response: Response,
    },
}

async fn attempt(http: &reqwest::Client, provider: &str, stage: u8, url: &Url) -> Response {
    let genius = provider == "genius";
    let mut request = http
        .get(url.clone())
        .header(USER_AGENT, if genius { BROWSER_UA } else { APP_UA });
    if genius {
        request = request.header(ACCEPT, if stage == 1 { "text/html" } else { "application/json" });
    }
    let limit = if genius && stage == 1 { 4 * 1024 * 1024 } else { 512 * 1024 };
    let mut response = match request.send().await {
        Ok(r) => r,
        Err(e) => {
            return Response { status: 0, ok: false, body: Vec::new(), too_large: false, error: e.to_string() }
        }
    };
    let status = response.status().as_u16();
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                body.extend_from_slice(&chunk);
                if body.len() > limit {
                    return Response { status, ok: false, body: Vec::new(), too_large: true, error: "response too large".into() };
                }
            }
            Ok(None) => break,
            Err(e) => return Response { status, ok: false, body, too_large: false, error: e.to_string() },
        }
    }
    Response { status, ok: status == 200, body, too_large: false, error: String::new() }
}

/// One download, retried once after a temporary failure.
async fn download(http: reqwest::Client, provider: &'static str, stage: u8, url: Url) -> Response {
    let mut tries = 0;
    loop {
        let response = attempt(&http, provider, stage, &url).await;
        if response.ok {
            debug!("Lyrics: {provider} stage {stage} HTTP {} bytes {}", response.status, response.body.len());
        } else {
            debug!("Lyrics: {provider} stage {stage} HTTP {} error {}", response.status, response.error);
            if provider == "genius" && stage != 1 {
                let text = String::from_utf8_lossy(&response.body);
                let text: String = text.chars().take(300).collect();
                debug!("Lyrics: Genius search error body: {}", text.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        let temporary = response.status == 0 || response.status >= 500;
        if !response.ok && temporary && tries == 0 && !response.too_large {
            debug!("Lyrics: {provider} retrying once after temporary failure");
            tries += 1;
            tokio::time::sleep(Duration::from_millis(1500)).await;
            continue;
        }
        return response;
    }
}

// ------------------------------------------------------------------ actor

pub struct Lyrics {
    tx: mpsc::UnboundedSender<Msg>,
}

impl Lyrics {
    pub fn start(window: WebviewWindow) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let state = State::new(window, tx.clone());
        tauri::async_runtime::spawn(state.run(rx));
        Self { tx }
    }

    pub fn update(&self, state: PlayerState) {
        let _ = self.tx.send(Msg::Update(state));
    }

    pub fn reset(&self) {
        let _ = self.tx.send(Msg::Reset);
    }
}

struct State {
    window: Option<WebviewWindow>,
    http: reqwest::Client,
    tx: mpsc::UnboundedSender<Msg>,
    inflight: Option<(&'static str, u8, JoinHandle<()>)>,
    cache: HashMap<&'static str, Found>,
    provider_errors: HashMap<&'static str, String>,
    failed_until: HashMap<&'static str, Instant>,
    id: String,
    title: String,
    artist: String,
    choice: String,
    duration: f64,
    open: bool,
    generation: u64,
    /// Results sent to the page, kept for tests (no window there).
    #[cfg(test)]
    shown: Vec<Value>,
}

impl State {
    fn new(window: WebviewWindow, tx: mpsc::UnboundedSender<Msg>) -> Self {
        Self::with_window(Some(window), tx)
    }

    fn with_window(window: Option<WebviewWindow>, tx: mpsc::UnboundedSender<Msg>) -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(9))
            .build()
            .unwrap_or_default();
        Self {
            window,
            http,
            tx,
            inflight: None,
            cache: HashMap::new(),
            provider_errors: HashMap::new(),
            failed_until: HashMap::new(),
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            choice: "auto".into(),
            duration: 0.0,
            open: false,
            generation: 0,
            #[cfg(test)]
            shown: Vec::new(),
        }
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        while let Some(msg) = rx.recv().await {
            match msg {
                Msg::Update(state) => self.update(state),
                Msg::Reset => self.reset(),
                Msg::Fetched { provider, stage, token, response } => {
                    self.on_fetched(provider, stage, token, response)
                }
            }
        }
    }

    fn show(&mut self, value: Value) {
        if let Some(window) = &self.window {
            let _ = window.eval(format!("window.__ytmdLyrics?.receive({value});"));
        }
        #[cfg(test)]
        self.shown.push(value);
    }

    fn cancel(&mut self) {
        self.generation += 1;
        if let Some((_, _, handle)) = self.inflight.take() {
            handle.abort();
        }
    }

    fn clear_results(&mut self) {
        self.cancel();
        self.cache.clear();
        self.provider_errors.clear();
        self.failed_until.clear();
    }

    fn reset(&mut self) {
        self.clear_results();
        self.id.clear();
        self.title.clear();
        self.artist.clear();
        self.open = false;
    }

    /// Title with upload labels, video suffixes and a repeated artist credit removed.
    fn search_title(&self) -> String {
        let cleaned = OST_TAIL.replace(&self.title, "");
        let cleaned = TITLE_SUFFIX.replace(&cleaned, "");
        // Strip upload labels while keeping quoted Japanese song names.
        let cleaned = JP_LABELS.replace_all(&cleaned, "");
        let cleaned = SUBTITLED.replace(&cleaned, "");
        let cleaned = cleaned.trim();
        let parts: Vec<&str> = CREDIT_SPLIT.split(cleaned).collect();
        let mut result = cleaned;
        if parts.len() == 2 {
            let credit = normalized(&self.artist);
            if similar(&normalized(parts[1]), &credit) {
                result = parts[0];
            } else if similar(&normalized(parts[0]), &credit) {
                result = parts[1];
            }
        }
        let result = result.trim();
        if result.is_empty() {
            self.title.trim().to_string()
        } else {
            result.to_string()
        }
    }

    fn update(&mut self, state: PlayerState) {
        let next_title = state.lyrics_title.trim().to_string();
        let next_artist = state.lyrics_artist.trim().to_string();
        let mut next_choice = state.lyrics_source;
        if static_provider(&next_choice).is_none() && next_choice != "youtube" {
            next_choice = "auto".into();
        }
        // YouTube Music can briefly clear the player ID near the end of a
        // track. Keep the current lyrics until another ID arrives or the page resets.
        if state.id.is_empty() && !self.id.is_empty() {
            return;
        }
        let id_changed = state.id != self.id;
        let track_changed = id_changed
            || (!next_title.is_empty() && next_title != self.title)
            || (!next_artist.is_empty() && next_artist != self.artist);
        let preference_changed = next_choice != self.choice;
        let opened = state.lyrics_open && !self.open;
        if track_changed {
            self.clear_results();
            self.id = state.id;
            if id_changed {
                self.title.clear();
                self.artist.clear();
                self.duration = 0.0;
            }
            if !next_title.is_empty() {
                self.title = next_title;
            }
            if !next_artist.is_empty() {
                self.artist = next_artist;
            }
            if !self.id.is_empty() {
                debug!(
                    "Lyrics: track {} title: {} artist: {} search: {}",
                    self.id,
                    self.title,
                    self.artist,
                    self.search_title()
                );
            }
        }
        // Duration can briefly become zero as playback ends. It helps
        // matching but must not invalidate lyrics for the same video.
        if state.duration > 0.0 {
            self.duration = state.duration;
        }
        self.choice = next_choice;
        self.open = state.lyrics_open;
        if preference_changed || opened {
            debug!("Lyrics: source {} panel open: {}", self.choice, self.open);
            // A failed service is not a permanent no-match: allow a fresh try
            // on reopening the panel or reselecting after the cooldown.
            let now = Instant::now();
            let cache = &mut self.cache;
            let errors = &mut self.provider_errors;
            self.failed_until.retain(|provider, until| {
                if *until <= now {
                    cache.remove(provider);
                    errors.remove(provider);
                    false
                } else {
                    true
                }
            });
        }
        if self.open && (track_changed || preference_changed || opened) {
            self.resolve();
        }
    }

    fn resolve(&mut self) {
        let auto = self.choice == "auto";
        if self.choice == "youtube" {
            self.show(json!({ "source": "youtube" }));
            return;
        }
        if self.id.is_empty() || self.title.is_empty() {
            let message = if auto {
                json!({ "source": "youtube" })
            } else {
                json!({ "source": self.choice, "message": "Track details are unavailable." })
            };
            self.show(message);
            return;
        }
        let order: Vec<&'static str> = if auto {
            PROVIDERS.to_vec()
        } else {
            static_provider(&self.choice).into_iter().collect()
        };
        let mut text: Option<Found> = None;
        for provider in order {
            match self.cache.get(provider).cloned() {
                None => {
                    let message = if auto {
                        json!({ "source": "youtube", "checking": provider_name(provider) })
                    } else {
                        json!({ "source": provider, "message": "Finding lyrics…" })
                    };
                    self.show(message);
                    self.request(provider, 0);
                    return;
                }
                Some(found) if found.has_text() => {
                    text = Some(found);
                    break;
                }
                Some(_) => {}
            }
        }
        let Some(text) = text else {
            let message = if auto {
                json!({ "source": "youtube" })
            } else {
                let error = static_provider(&self.choice)
                    .and_then(|p| self.provider_errors.get(p).cloned())
                    .unwrap_or_else(|| "Lyrics were not found.".into());
                json!({ "source": self.choice, "message": error })
            };
            self.show(message);
            return;
        };
        // The text provider's own timestamps first, then the others.
        let mut timing_order: Vec<&'static str> =
            TIMING_PROVIDERS.iter().copied().filter(|p| *p == text.source).collect();
        timing_order.extend(TIMING_PROVIDERS.iter().copied().filter(|p| *p != text.source));
        let mut result = text.to_json();
        for provider in timing_order {
            let Some(candidate) = self.cache.get(provider).cloned() else {
                let mut loading = result.clone();
                loading.insert("timingChecking".into(), json!(provider_name(provider)));
                self.show(Value::Object(loading));
                self.request(provider, 0);
                return;
            };
            if candidate.synced.is_empty() || !self.timing_compatible(&text, &candidate) {
                continue;
            }
            result.insert("timing".into(), json!(candidate.synced));
            result.insert("timingSource".into(), json!(provider));
            debug!("Lyrics: text from {} timing from {provider}", text.source);
            self.show(Value::Object(result));
            return;
        }
        result.insert("timingMessage".into(), json!("No matching timestamps"));
        debug!("Lyrics: no matching timestamps for {}", text.source);
        self.show(Value::Object(result));
    }

    /// Whether `timing`'s timed lines are the same song as `text`: at least
    /// 60% of both sides' lines match in order (longest common subsequence).
    fn timing_compatible(&self, text: &Found, timing: &Found) -> bool {
        let words = if text.plain.is_empty() { &text.synced } else { &text.plain };
        let a = lyric_lines(words, false);
        let b = lyric_lines(&timing.synced, true);
        if a.is_empty() || b.is_empty() {
            return false;
        }
        let mut previous = vec![0usize; b.len() + 1];
        let mut row = vec![0usize; b.len() + 1];
        for line in &a {
            for j in 1..=b.len() {
                row[j] = if *line == b[j - 1] {
                    previous[j - 1] + 1
                } else {
                    previous[j].max(row[j - 1])
                };
            }
            std::mem::swap(&mut previous, &mut row);
            row.fill(0);
        }
        let matches = previous[b.len()];
        let compatible = matches >= a.len().min(3)
            && matches * 100 >= a.len() * 60
            && matches * 100 >= b.len() * 60;
        debug!(
            "Lyrics: timing match {} with {} {matches} / {} text lines, {} timed lines; accepted: {compatible}",
            text.source,
            timing.source,
            a.len(),
            b.len()
        );
        compatible
    }

    fn request(&mut self, provider: &'static str, stage: u8) {
        let stage = if provider == "lrclib" && self.artist.is_empty() { 1 } else { stage };
        let search = self.search_title();
        let url = match provider {
            "lrclib" => {
                let mut url = Url::parse("https://lrclib.net/api/search").unwrap();
                {
                    let mut query = url.query_pairs_mut();
                    query.append_pair("track_name", &search);
                    if stage == 0 && !self.artist.is_empty() {
                        query.append_pair("artist_name", &self.artist);
                    }
                }
                url
            }
            "simpmusic" => {
                if !VIDEO_ID.is_match(&self.id) {
                    self.cache.insert(provider, Found::default());
                    self.resolve();
                    return;
                }
                Url::parse(&format!("https://api-lyrics.simpmusic.org/v1/{}", self.id)).unwrap()
            }
            "kugou" => {
                let mut url = Url::parse("https://lyrics.kugou.com/search").unwrap();
                {
                    let mut query = url.query_pairs_mut();
                    query.append_pair("ver", "1");
                    query.append_pair("client", "pc");
                    query.append_pair("man", "yes");
                    query.append_pair("keyword", &search);
                    if self.duration > 0.0 {
                        query.append_pair("duration", &((self.duration * 1000.0).round() as i64).to_string());
                    }
                }
                url
            }
            "genius" => {
                let mut url = Url::parse("https://genius.com/api/search/multi").unwrap();
                url.query_pairs_mut()
                    .append_pair("q", &search)
                    .append_pair("page", "1")
                    .append_pair("per_page", "5");
                url
            }
            _ => {
                if self.artist.is_empty() {
                    self.cache.insert(provider, Found::default());
                    self.resolve();
                    return;
                }
                let mut url = Url::parse("https://api.lyrics.ovh/v1/").unwrap();
                if let Ok(mut segments) = url.path_segments_mut() {
                    segments.pop_if_empty().push(&self.artist).push(&search);
                }
                url
            }
        };
        self.fetch(provider, url, stage);
    }

    fn fetch(&mut self, provider: &'static str, url: Url, stage: u8) {
        if let Some((p, s, _)) = &self.inflight {
            if *p == provider && *s == stage {
                return;
            }
        }
        if self.inflight.is_some() {
            self.cancel();
        }
        let token = self.generation;
        let tx = self.tx.clone();
        let http = self.http.clone();
        let handle = tauri::async_runtime::spawn(async move {
            let response = download(http, provider, stage, url).await;
            let _ = tx.send(Msg::Fetched { provider, stage, token, response });
        });
        self.inflight = Some((provider, stage, handle));
    }

    fn on_fetched(&mut self, provider: &'static str, stage: u8, token: u64, response: Response) {
        match &self.inflight {
            Some((p, s, _)) if token == self.generation && *p == provider && *s == stage => {}
            _ => return,
        }
        self.inflight = None;
        if !response.ok && !(provider == "lyricsovh" && response.status == 404) {
            let status = if response.status > 0 {
                format!(" (HTTP {})", response.status)
            } else {
                String::new()
            };
            self.provider_errors.insert(
                provider,
                format!(
                    "{} is unavailable{status}. Reopen the panel or reselect the source in 30 seconds to retry.",
                    provider_name(provider)
                ),
            );
            self.failed_until.insert(provider, Instant::now() + Duration::from_secs(30));
        } else {
            self.provider_errors.remove(provider);
            self.failed_until.remove(provider);
        }
        self.finish(provider, stage, &response.body, response.ok);
    }

    fn finish(&mut self, provider: &'static str, stage: u8, body: &[u8], ok: bool) {
        if provider == "genius" && (stage == 0 || stage == 2) {
            if let Some(url) = ok.then(|| self.genius_search(body)).flatten() {
                self.fetch(provider, url, 1);
                return;
            }
            if stage == 0 {
                let mut url = Url::parse("https://genius.com/api/search/song").unwrap();
                url.query_pairs_mut().append_pair("q", &self.search_title());
                self.fetch(provider, url, 2);
                return;
            }
        }
        if provider == "lrclib" && stage == 0 {
            match ok.then(|| self.lrclib(body, false)).flatten() {
                Some(found) => {
                    self.cache.insert(provider, found);
                    if self.open {
                        self.resolve();
                    }
                }
                // Nothing with this artist: try the title alone.
                None if ok => self.request(provider, 1),
                None => {
                    self.cache.insert(provider, Found::default());
                    if self.open {
                        self.resolve();
                    }
                }
            }
            return;
        }
        if provider == "kugou" && stage == 0 && ok {
            if let Some(url) = self.kugou_candidate(body) {
                self.fetch(provider, url, 1);
                return;
            }
        }
        let found = if ok {
            match (provider, stage) {
                ("lrclib", _) => self.lrclib(body, true),
                ("lyricsovh", _) => lyrics_ovh(body),
                ("simpmusic", _) => self.simp_music(body),
                ("kugou", 1) => kugou_download(body),
                ("genius", 1) => genius_lyrics(body),
                _ => None,
            }
        } else {
            None
        };
        self.cache.insert(provider, found.unwrap_or_default());
        if self.open {
            self.resolve();
        }
    }

    // -------------------------------------------------------------- parsers

    fn lrclib(&self, body: &[u8], title_only: bool) -> Option<Found> {
        let entries: Value = serde_json::from_slice(body).ok()?;
        let entries = entries.as_array()?;
        let wanted_title = normalized(&self.search_title());
        let wanted_artist = normalized(&self.artist);
        let mut best = None;
        let mut best_score = -1;
        for item in entries {
            let found_title = normalized(str_of(item, "trackName"));
            let found_artist = normalized(str_of(item, "artistName"));
            let artist_match = similar(&found_artist, &wanted_artist);
            let instrumental = item.get("instrumental").and_then(Value::as_bool).unwrap_or(false);
            if !title_similar(&found_title, &wanted_title) || (!title_only && !artist_match) || instrumental {
                continue;
            }
            let plain = str_of(item, "plainLyrics").trim();
            let synced = str_of(item, "syncedLyrics").trim();
            if plain.is_empty() && synced.is_empty() {
                continue;
            }
            let found_duration = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            let both_durations = self.duration > 0.0 && found_duration > 0.0;
            if both_durations && (found_duration - self.duration).abs() > 15.0 {
                continue;
            }
            // A title-only match must at least have a close duration.
            if !artist_match && !both_durations {
                continue;
            }
            let mut score = (if found_title == wanted_title { 4 } else { 0 })
                + (if found_artist == wanted_artist { 2 } else { 0 })
                + (if synced.is_empty() { 0 } else { 2 });
            if both_durations {
                score += (3 - ((found_duration - self.duration).abs() / 5.0) as i32).max(0);
            }
            if score > best_score {
                best_score = score;
                best = Some(Found::new("lrclib", plain, synced));
            }
        }
        best
    }

    fn simp_music(&self, body: &[u8]) -> Option<Found> {
        let doc: Value = serde_json::from_slice(body).ok()?;
        if doc.get("success").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        for item in doc.get("data")?.as_array()? {
            if str_of(item, "videoId") != self.id {
                continue;
            }
            let plain = str_of(item, "plainLyric").trim();
            let synced = str_of(item, "syncedLyrics").trim();
            if !plain.is_empty() || !synced.is_empty() {
                return Some(Found::new("simpmusic", plain, synced));
            }
        }
        None
    }

    fn kugou_candidate(&self, body: &[u8]) -> Option<Url> {
        let doc: Value = serde_json::from_slice(body).ok()?;
        let wanted = normalized(&self.search_title());
        for item in doc.get("candidates")?.as_array()? {
            let song = normalized(str_of(item, "song"));
            let milliseconds = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            let lyric_id = match item.get("id") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            let access_key = str_of(item, "accesskey");
            if !title_similar(&song, &wanted)
                || (self.duration > 0.0
                    && milliseconds > 0.0
                    && (milliseconds / 1000.0 - self.duration).abs() > 15.0)
                || !DIGITS.is_match(&lyric_id)
                || !ACCESS_KEY.is_match(access_key)
            {
                continue;
            }
            let mut url = Url::parse("https://lyrics.kugou.com/download").unwrap();
            url.query_pairs_mut()
                .append_pair("ver", "1")
                .append_pair("client", "pc")
                .append_pair("id", &lyric_id)
                .append_pair("accesskey", access_key)
                .append_pair("fmt", "lrc")
                .append_pair("charset", "utf8");
            return Some(url);
        }
        None
    }

    fn genius_search(&self, body: &[u8]) -> Option<Url> {
        let Ok(doc) = serde_json::from_slice::<Value>(body) else {
            debug!("Lyrics: Genius search returned invalid JSON");
            return None;
        };
        let response = doc.get("response")?;
        let mut sections: Vec<Value> = Vec::new();
        if let Some(hits) = response.get("hits").and_then(Value::as_array).filter(|h| !h.is_empty()) {
            sections.push(json!({ "hits": hits }));
        }
        if let Some(more) = response.get("sections").and_then(Value::as_array) {
            sections.extend(more.iter().cloned());
        }
        let wanted = normalized(&self.search_title());
        let wanted_artist = normalized(&self.artist);
        let mut best = None;
        let mut best_score = -1;
        let mut hits = 0;
        for section in &sections {
            let Some(list) = section.get("hits").and_then(Value::as_array) else { continue };
            for hit in list {
                hits += 1;
                let Some(item) = hit.get("result") else { continue };
                let found = normalized(str_of(item, "title"));
                if !title_similar(&found, &wanted) {
                    continue;
                }
                let Ok(url) = Url::parse(str_of(item, "url")) else { continue };
                if url.scheme() != "https" || url.host_str() != Some("genius.com") || !url.path().ends_with("-lyrics") {
                    continue;
                }
                let artist = item
                    .get("primary_artist")
                    .map(|a| normalized(str_of(a, "name")))
                    .unwrap_or_default();
                let score = (if found == wanted { 4 } else { 0 })
                    + (if similar(&artist, &wanted_artist) { 1 } else { 0 });
                if score > best_score {
                    best_score = score;
                    best = Some(url);
                }
            }
        }
        debug!("Lyrics: Genius search hits: {hits} matched page: {}", best.is_some());
        best
    }
}

fn lyrics_ovh(body: &[u8]) -> Option<Found> {
    let doc: Value = serde_json::from_slice(body).ok()?;
    let plain = str_of(&doc, "lyrics").trim();
    (!plain.is_empty()).then(|| Found::new("lyricsovh", plain, ""))
}

fn kugou_download(body: &[u8]) -> Option<Found> {
    let doc: Value = serde_json::from_slice(body).ok()?;
    let content: String = str_of(&doc, "content").chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = base64::engine::general_purpose::STANDARD.decode(content).ok()?;
    let synced = String::from_utf8_lossy(&decoded).trim().to_string();
    ANY_STAMP.is_match(&synced).then(|| Found::new("kugou", "", &synced))
}

/// Lyrics from a Genius song page: the text of each data-lyrics-container div.
fn genius_lyrics(body: &[u8]) -> Option<Found> {
    let html = String::from_utf8_lossy(body);
    let mut parts = Vec::new();
    for container in GENIUS_CONTAINER.find_iter(&html) {
        let begin = container.end();
        let mut depth = 1;
        let mut end = None;
        for tag in DIV_TAG.find_iter(&html[begin..]) {
            if tag.as_str().starts_with("</") {
                depth -= 1;
            } else {
                depth += 1;
            }
            if depth == 0 {
                end = Some(begin + tag.start());
                break;
            }
        }
        let Some(end) = end else { continue };
        let part = html_to_text(&html[begin..end]);
        if !part.is_empty() {
            parts.push(part);
        }
    }
    let plain = parts.join("\n\n").trim().to_string();
    debug!("Lyrics: Genius lyric sections: {} characters: {}", parts.len(), plain.chars().count());
    (!plain.is_empty()).then(|| Found::new("genius", &plain, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(title: &str, artist: &str) -> State {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut s = State::with_window(None, tx);
        s.title = title.into();
        s.artist = artist.into();
        s
    }

    #[test]
    fn normalizes() {
        assert_eq!(normalized("Hello, World! (Official Video)"), "hello world");
        assert_eq!(normalized("  Café   Song "), "cafe song");
    }

    #[test]
    fn search_titles() {
        assert_eq!(state("Song - Artist", "Artist").search_title(), "Song");
        assert_eq!(state("Artist - Song", "Artist").search_title(), "Song");
        assert_eq!(state("Theme | Some Game OST", "x").search_title(), "Theme");
        assert_eq!(state("曲名【ゲームOST】", "x").search_title(), "曲名");
    }

    #[test]
    fn timing_needs_matching_lines() {
        let s = state("t", "a");
        let text = Found::new("genius", "one line\ntwo lines\nthree lines\nfour", "");
        let good = Found::new("lrclib", "", "[00:01.00] One line\n[00:02.00] Two lines\n[00:03.00] Three lines\n[00:04.00] Four");
        let bad = Found::new("lrclib", "", "[00:01.00] Other\n[00:02.00] Words\n[00:03.00] Entirely");
        assert!(s.timing_compatible(&text, &good));
        assert!(!s.timing_compatible(&text, &bad));
    }

    #[test]
    fn genius_html() {
        let html = br#"<div data-lyrics-container="true">First &amp; line<br/>Second <i>line</i></div><div>skip</div>"#;
        assert_eq!(genius_lyrics(html).unwrap().plain, "First & line\nSecond line");
    }
}
