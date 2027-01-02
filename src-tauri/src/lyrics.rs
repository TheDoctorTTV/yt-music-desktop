//! Lyrics for the Now playing view's Lyrics tab.
//!
//!   track changes / Lyrics tab opens
//!     └─► one lookup, all at once:  LRCLIB ─┐
//!                                   LastWave ┼─► choose ─► "lyrics" event ─► UI
//!                    YouTube Music (fallback) ┘
//!
//! LRCLIB and LastWave give time-synced lyrics; YouTube Music's own lyrics
//! (licensed, from LyricFind) are plain text. Every source is asked at the
//! same time, then each synced candidate is scored: its length against the
//! song's, whether its title and artist match, and how well its lines agree
//! with the other sources (YouTube Music's text is the reference when it's
//! there). The best synced one is shown; YouTube Music only when neither has
//! the song. Comparing a few dozen lines is instant; the network is the wait.
//!
//! Only free sources that let other apps use them: SimpMusic answers "only
//! available to SimpMusic clients", Genius, KuGou and Lyrics.ovh were
//! dropped (wiki/Features.md, Lyrics).
//!
//! Runs as one async task: player updates and finished lookups arrive as
//! messages. Lookups run only while the Lyrics tab is open, and results are
//! kept for the last few songs.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use regex::Regex;
use reqwest::header::USER_AGENT;
use reqwest::Url;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::async_runtime::JoinHandle;
use tauri::{Emitter, WebviewWindow};
use tokio::sync::mpsc;
use unicode_normalization::UnicodeNormalization;

use crate::api::Api;
use crate::player::PlayerState;
use crate::{debug, music};

/// LRCLIB and LastWave both ask apps to name themselves.
const APP_UA: &str = concat!(
    "YouTube Music Desktop/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/thedoctorttv/yt-music-desktop)"
);
/// Each source gets this long; a slow one is left out of the comparison.
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BODY: usize = 1024 * 1024;
const CACHED_SONGS: usize = 40;
/// A candidate this much longer or shorter than the song is another version.
const MAX_DURATION_GAP: f64 = 15.0;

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
re!(LRC_STAMP, r"^\[(\d+):(\d+(?:\.\d+)?)\]");
re!(WORD_STAMP, r"<\d+:\d+(?:\.\d+)?>");
re!(LRC_TAG, r"^\[[a-zA-Z]+:.*\]$");
re!(HEADING, r"^\[[^\]]+\]$");

// ------------------------------------------------------------------ what the UI gets

/// One line. `time` is in seconds; None for plain (unsynced) lyrics. An
/// empty `text` is a pause (drawn as ♪ when synced, a gap when plain).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Line {
    pub time: Option<f64>,
    pub text: String,
}

/// The Lyrics tab's contents (the "lyrics" event and the `lyrics_panel` command).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsView {
    pub video_id: String,
    /// "idle" (nothing asked yet), "loading", "found" or "none".
    pub status: String,
    /// "LRCLIB", "LastWave Lyrics" or "YouTube Music".
    pub provider: String,
    /// The provider's site, linked from its name (LastWave asks for that credit).
    pub provider_url: String,
    /// Where the provider got them, if it says ("LyricFind").
    pub credit: String,
    pub synced: bool,
    pub lines: Vec<Line>,
}

impl LyricsView {
    fn status(video_id: &str, status: &str) -> Self {
        Self { video_id: video_id.into(), status: status.into(), ..Self::default() }
    }
}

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
    actual == wanted || actual.starts_with(&format!("{wanted} ")) || wanted.starts_with(&format!("{actual} "))
}

fn title_similar(actual: &str, wanted: &str) -> bool {
    similar(actual, wanted) || (wanted.chars().count() >= 12 && actual.contains(wanted))
}

/// The title to search for: upload labels, video suffixes and a repeated
/// artist credit ("Artist - Song") removed.
fn search_title(title: &str, artist: &str) -> String {
    let cleaned = OST_TAIL.replace(title, "");
    let cleaned = TITLE_SUFFIX.replace(&cleaned, "");
    // Strip upload labels while keeping quoted Japanese song names.
    let cleaned = JP_LABELS.replace_all(&cleaned, "");
    let cleaned = SUBTITLED.replace(&cleaned, "");
    let cleaned = cleaned.trim();
    let parts: Vec<&str> = CREDIT_SPLIT.split(cleaned).collect();
    let mut result = cleaned;
    if parts.len() == 2 {
        let credit = normalized(artist);
        if similar(&normalized(parts[1]), &credit) {
            result = parts[0];
        } else if similar(&normalized(parts[0]), &credit) {
            result = parts[1];
        }
    }
    let result = result.trim();
    if result.is_empty() { title.trim().to_string() } else { result.to_string() }
}

/// LRC text ("[01:23.45]words") as timed lines, in time order. A line with
/// several stamps appears once for each; word stamps and tags are dropped.
fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        if LRC_TAG.is_match(rest) {
            continue;
        }
        let mut times = Vec::new();
        while let Some(c) = LRC_STAMP.captures(rest) {
            let minutes: f64 = c[1].parse().unwrap_or(0.0);
            let seconds: f64 = c[2].parse().unwrap_or(0.0);
            times.push(minutes * 60.0 + seconds);
            rest = rest[c[0].len()..].trim_start();
        }
        let text = WORD_STAMP.replace_all(rest, "").trim().to_string();
        for time in times {
            lines.push(Line { time: Some(time), text: text.clone() });
        }
    }
    lines.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

/// Plain lyrics as lines; one empty line between verses, none at the ends.
fn parse_plain(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let text = raw.trim().to_string();
        if text.is_empty() && lines.last().is_none_or(|l| l.text.is_empty()) {
            continue;
        }
        lines.push(Line { time: None, text });
    }
    while lines.last().is_some_and(|l| l.text.is_empty()) {
        lines.pop();
    }
    lines
}

/// Drops a credit line some sources put first ("Song (Radio Edit) - Artist").
fn drop_credit_lines(lines: &mut Vec<Line>, title: &str, artist: &str) {
    let (title, artist) = (normalized(title), normalized(artist));
    if title.is_empty() || artist.is_empty() {
        return;
    }
    let is_credit = |l: &Line| {
        let n = normalized(&l.text);
        n.contains(&title) && n.contains(&artist)
    };
    let keep_from = lines.iter().take(3).position(|l| !l.text.is_empty() && !is_credit(l)).unwrap_or(0);
    if lines.iter().take(keep_from).any(is_credit) {
        lines.drain(..keep_from);
    }
}

/// Normalized words of each line, for comparing sources; headings
/// ("[Chorus]") and pauses left out.
fn comparable(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| !HEADING.is_match(l.text.trim()))
        .map(|l| normalized(&l.text))
        .filter(|l| !l.is_empty())
        .collect()
}

/// How alike two lyrics are, 0 to 1: lines in common, in order (longest
/// common subsequence), against the lines of both.
fn agreement(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut previous = vec![0usize; b.len() + 1];
    let mut row = vec![0usize; b.len() + 1];
    for line in a {
        for j in 1..=b.len() {
            row[j] = if *line == b[j - 1] { previous[j - 1] + 1 } else { previous[j].max(row[j - 1]) };
        }
        std::mem::swap(&mut previous, &mut row);
        row.fill(0);
    }
    (2 * previous[b.len()]) as f64 / (a.len() + b.len()) as f64
}

// ------------------------------------------------------------------ sources

#[derive(Debug, Clone, Default)]
struct Track {
    id: String,
    title: String,
    artist: String,
    /// Seconds; 0 if not known yet.
    duration: f64,
}

/// What one source found.
#[derive(Debug, Clone, Default)]
struct Candidate {
    provider: &'static str,
    title: String,
    artist: String,
    /// Seconds; 0 if the source doesn't say.
    duration: f64,
    synced: bool,
    word_synced: bool,
    credit: String,
    lines: Vec<Line>,
}

fn provider_name(provider: &str) -> &'static str {
    match provider {
        "lrclib" => "LRCLIB",
        "lastwave" => "LastWave Lyrics",
        _ => "YouTube Music",
    }
}

fn provider_url(provider: &str) -> &'static str {
    match provider {
        "lrclib" => "https://lrclib.net",
        "lastwave" => "https://clashgram.org",
        _ => "",
    }
}

/// GET a JSON answer. None for "not found" and for failures (logged).
async fn get_json(http: &reqwest::Client, provider: &str, url: Url) -> Option<Value> {
    let response = match http.get(url).header(USER_AGENT, APP_UA).send().await {
        Ok(r) => r,
        Err(e) => {
            debug!("Lyrics: {provider} unreachable: {e}");
            return None;
        }
    };
    let status = response.status();
    if status.as_u16() == 404 {
        debug!("Lyrics: {provider} has no match");
        return None;
    }
    if !status.is_success() {
        debug!("Lyrics: {provider} answered HTTP {status}");
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.len() > MAX_BODY {
        debug!("Lyrics: {provider} answer too large ({} bytes)", bytes.len());
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn str_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// An LRCLIB record as a candidate (synced if it has timestamps).
fn lrclib_record(item: &Value) -> Option<Candidate> {
    if item.get("instrumental").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let synced = parse_lrc(str_of(item, "syncedLyrics"));
    let (lines, is_synced) = if synced.len() >= 3 { (synced, true) } else { (parse_plain(str_of(item, "plainLyrics")), false) };
    if lines.is_empty() {
        return None;
    }
    Some(Candidate {
        provider: "lrclib",
        title: str_of(item, "trackName").to_string(),
        artist: str_of(item, "artistName").to_string(),
        duration: item.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
        synced: is_synced,
        word_synced: item.get("hasWordSync").and_then(Value::as_bool).unwrap_or(false) && is_synced,
        credit: String::new(),
        lines,
    })
}

/// LRCLIB: the exact match first (/api/get, by title, artist and length),
/// then a search when there's no exact one.
async fn lrclib(http: &reqwest::Client, track: &Track) -> Option<Candidate> {
    if !track.artist.is_empty() {
        let mut url = Url::parse("https://lrclib.net/api/get").unwrap();
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("track_name", &track.title).append_pair("artist_name", &track.artist);
            if track.duration > 0.0 {
                q.append_pair("duration", &(track.duration.round() as i64).to_string());
            }
        }
        if let Some(found) = get_json(http, "LRCLIB", url).await.as_ref().and_then(lrclib_record) {
            return Some(found);
        }
    }
    let mut url = Url::parse("https://lrclib.net/api/search").unwrap();
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("track_name", &track.title);
        if !track.artist.is_empty() {
            q.append_pair("artist_name", &track.artist);
        }
    }
    let list = get_json(http, "LRCLIB search", url).await?;
    let wanted_title = normalized(&track.title);
    let wanted_artist = normalized(&track.artist);
    list.as_array()?
        .iter()
        .filter(|item| {
            title_similar(&normalized(str_of(item, "trackName")), &wanted_title)
                && (wanted_artist.is_empty() || similar(&normalized(str_of(item, "artistName")), &wanted_artist))
        })
        .filter_map(lrclib_record)
        // Closest in length first, synced before plain.
        .min_by(|a, b| {
            let gap = |c: &Candidate| if track.duration > 0.0 && c.duration > 0.0 { (c.duration - track.duration).abs() } else { 30.0 };
            (!a.synced, gap(a)).partial_cmp(&(!b.synced, gap(b))).unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// LastWave Lyrics (clashgram.org): by title, artist and length.
async fn lastwave(http: &reqwest::Client, track: &Track) -> Option<Candidate> {
    if track.artist.is_empty() {
        return None;
    }
    let mut url = Url::parse("https://clashgram.org/v1/lyrics").unwrap();
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("title", &track.title).append_pair("artist", &track.artist);
        if track.duration > 0.0 {
            q.append_pair("duration", &(track.duration.round() as i64).to_string());
        }
    }
    lastwave_record(&get_json(http, "LastWave", url).await?)
}

fn lastwave_record(doc: &Value) -> Option<Candidate> {
    let sync = str_of(doc, "syncType");
    let synced = sync == "line" || sync == "word";
    let lines: Vec<Line> = doc
        .get("lines")?
        .as_array()?
        .iter()
        // Background vocals are drawn by apps that do karaoke; one line each here.
        .filter(|l| !l.get("isBg").and_then(Value::as_bool).unwrap_or(false))
        .map(|l| Line {
            time: synced.then(|| l.get("start").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0),
            text: str_of(l, "text").trim().to_string(),
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(Candidate {
        provider: "lastwave",
        title: str_of(doc, "title").to_string(),
        artist: str_of(doc, "artist").to_string(),
        duration: doc.get("durationMs").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0,
        synced,
        word_synced: sync == "word",
        credit: String::new(),
        lines,
    })
}

/// YouTube Music's own lyrics: the song's Lyrics tab, through the API.
async fn youtube(api: &Api, track: &Track) -> Option<Candidate> {
    let next = api.call("next", json!({ "videoId": track.id })).await.map_err(|e| debug!("Lyrics: YouTube Music next: {e}")).ok()?;
    let Some(id) = music::watch_tabs(&next).lyrics else {
        debug!("Lyrics: YouTube Music has no Lyrics tab for {}", track.id);
        return None;
    };
    let page = api.call("browse", json!({ "browseId": id })).await.map_err(|e| debug!("Lyrics: YouTube Music browse: {e}")).ok()?;
    let found = music::youtube_lyrics(&page)?;
    Some(Candidate {
        provider: "youtube",
        lines: parse_plain(&found.text),
        credit: found.credit,
        ..Candidate::default()
    })
}

// ------------------------------------------------------------------ choosing

/// A synced source's score, or None if it's the wrong song or version.
fn score(track: &Track, c: &Candidate, others: &[&Candidate]) -> Option<f64> {
    if c.lines.iter().filter(|l| !l.text.is_empty()).count() < 3 {
        return None;
    }
    let mut points = 0.0;
    if track.duration > 0.0 && c.duration > 0.0 {
        let gap = (c.duration - track.duration).abs();
        if gap > MAX_DURATION_GAP {
            return None;
        }
        points += (3.0 - gap / 5.0).max(0.0);
    }
    // Timestamps past the end of the song belong to a longer version.
    if track.duration > 0.0 {
        if let Some(last) = c.lines.iter().filter_map(|l| l.time).reduce(f64::max) {
            if last > track.duration + 5.0 {
                return None;
            }
        }
    }
    if c.synced {
        points += 4.0;
    }
    if c.word_synced {
        points += 0.5;
    }
    if !c.title.is_empty() && normalized(&c.title) == normalized(&track.title) {
        points += 2.0;
    }
    if !c.artist.is_empty() && similar(&normalized(&c.artist), &normalized(&track.artist)) {
        points += 1.0;
    }
    // Agreement with the other sources: up to 6 points.
    let mine = comparable(&c.lines);
    let scores: Vec<f64> = others.iter().map(|o| agreement(&mine, &comparable(&o.lines))).collect();
    if !scores.is_empty() {
        let best = scores.iter().copied().fold(0.0, f64::max);
        // Nothing like any other source: most likely another song.
        if best < 0.2 {
            return None;
        }
        points += 6.0 * scores.iter().sum::<f64>() / scores.len() as f64;
    }
    Some(points)
}

/// The best of what the sources found: the highest-scoring of LRCLIB and
/// LastWave, else YouTube Music's own, else nothing.
fn choose(track: &Track, found: Vec<Candidate>) -> LyricsView {
    let mut found = found;
    for c in &mut found {
        drop_credit_lines(&mut c.lines, &track.title, &track.artist);
    }
    let mut best: Option<(f64, &Candidate)> = None;
    for c in found.iter().filter(|c| c.provider != "youtube") {
        let others: Vec<&Candidate> = found.iter().filter(|o| o.provider != c.provider).collect();
        let result = score(track, c, &others);
        debug!(
            "Lyrics: {} {} lines, synced {}, word {}, length {:.0}s (song {:.0}s), score {}",
            provider_name(c.provider),
            c.lines.len(),
            c.synced,
            c.word_synced,
            c.duration,
            track.duration,
            result.map_or("rejected".into(), |s| format!("{s:.2}"))
        );
        if let Some(points) = result {
            if best.is_none_or(|(b, _)| points > b) {
                best = Some((points, c));
            }
        }
    }
    let chosen = best.map(|(_, c)| c).or_else(|| found.iter().find(|c| c.provider == "youtube" && !c.lines.is_empty()));
    match chosen {
        Some(c) => LyricsView {
            video_id: track.id.clone(),
            status: "found".into(),
            provider: provider_name(c.provider).into(),
            provider_url: provider_url(c.provider).into(),
            credit: c.credit.clone(),
            synced: c.synced,
            lines: c.lines.clone(),
        },
        None => LyricsView::status(&track.id, "none"),
    }
}

/// A source that takes longer than TIMEOUT counts as "nothing found".
async fn within(source: impl std::future::Future<Output = Option<Candidate>>) -> Option<Candidate> {
    tokio::time::timeout(TIMEOUT, source).await.ok().flatten()
}

/// Asks every source at once and picks the best.
async fn lookup(http: reqwest::Client, api: Arc<Api>, track: Track) -> LyricsView {
    let started = std::time::Instant::now();
    let (a, b, c) = tokio::join!(
        within(lrclib(&http, &track)),
        within(lastwave(&http, &track)),
        within(youtube(&api, &track)),
    );
    let found: Vec<Candidate> = [a, b, c].into_iter().flatten().collect();
    let view = choose(&track, found);
    crate::note!(
        "Lyrics for {}: {} in {} ms",
        crate::log::private("song", &track.id),
        if view.status == "found" { format!("{} ({} lines, synced {})", view.provider, view.lines.len(), view.synced) } else { "none found".into() },
        started.elapsed().as_millis()
    );
    view
}

// ------------------------------------------------------------------ the task

enum Msg {
    Update(PlayerState),
    Open(bool),
    Reset,
    Done { generation: u64, view: LyricsView },
}

pub struct Lyrics {
    tx: mpsc::UnboundedSender<Msg>,
    current: Arc<Mutex<LyricsView>>,
}

impl Lyrics {
    pub fn start(window: WebviewWindow, api: Arc<Api>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let current = Arc::new(Mutex::new(LyricsView::status("", "idle")));
        let state = State::new(Some(window), api, tx.clone(), current.clone());
        tauri::async_runtime::spawn(state.run(rx));
        Self { tx, current }
    }

    pub fn update(&self, state: PlayerState) {
        let _ = self.tx.send(Msg::Update(state));
    }

    /// The Lyrics tab opened or closed: lookups run only while it's open.
    pub fn set_open(&self, open: bool) {
        let _ = self.tx.send(Msg::Open(open));
    }

    pub fn reset(&self) {
        let _ = self.tx.send(Msg::Reset);
    }

    /// What the Lyrics tab shows now.
    pub fn current(&self) -> LyricsView {
        self.current.lock().unwrap().clone()
    }
}

struct State {
    window: Option<WebviewWindow>,
    api: Arc<Api>,
    http: reqwest::Client,
    tx: mpsc::UnboundedSender<Msg>,
    current: Arc<Mutex<LyricsView>>,
    cache: HashMap<String, LyricsView>,
    order: VecDeque<String>,
    track: Option<Track>,
    /// A lookup ran (or is running) for the current track.
    started: bool,
    open: bool,
    generation: u64,
    inflight: Option<JoinHandle<()>>,
}

impl State {
    fn new(window: Option<WebviewWindow>, api: Arc<Api>, tx: mpsc::UnboundedSender<Msg>, current: Arc<Mutex<LyricsView>>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(3))
            .gzip(true)
            .build()
            .unwrap_or_default();
        Self {
            window,
            api,
            http,
            tx,
            current,
            cache: HashMap::new(),
            order: VecDeque::new(),
            track: None,
            started: false,
            open: false,
            generation: 0,
            inflight: None,
        }
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        while let Some(msg) = rx.recv().await {
            match msg {
                Msg::Update(state) => self.update(state),
                Msg::Open(open) => {
                    self.open = open;
                    debug!("Lyrics: tab open {open}");
                    self.maybe_start();
                }
                Msg::Reset => self.reset(),
                Msg::Done { generation, view } => {
                    if generation == self.generation {
                        self.inflight = None;
                        self.remember(view.clone());
                        self.show(view);
                    }
                }
            }
        }
    }

    fn show(&self, view: LyricsView) {
        *self.current.lock().unwrap() = view.clone();
        if let Some(window) = &self.window {
            let _ = window.emit_to("main", "lyrics", view);
        }
    }

    fn remember(&mut self, view: LyricsView) {
        if view.video_id.is_empty() {
            return;
        }
        if self.cache.insert(view.video_id.clone(), view.clone()).is_none() {
            self.order.push_back(view.video_id);
            while self.order.len() > CACHED_SONGS {
                if let Some(old) = self.order.pop_front() {
                    self.cache.remove(&old);
                }
            }
        }
    }

    fn cancel(&mut self) {
        self.generation += 1;
        if let Some(handle) = self.inflight.take() {
            handle.abort();
        }
    }

    fn reset(&mut self) {
        self.cancel();
        self.track = None;
        self.started = false;
        self.show(LyricsView::status("", "idle"));
    }

    fn update(&mut self, state: PlayerState) {
        // YouTube Music can briefly clear the ID near the end of a song:
        // keep the lyrics until another ID arrives.
        if state.id.is_empty() {
            return;
        }
        // The lookup names come from the same player data as the ID, so
        // they never describe the previous song.
        let title = if state.lyrics_title.trim().is_empty() { state.title.trim() } else { state.lyrics_title.trim() };
        let artist = if state.lyrics_artist.trim().is_empty() { state.artist.trim() } else { state.lyrics_artist.trim() };
        let same = self.track.as_ref().is_some_and(|t| t.id == state.id);
        if !same {
            self.cancel();
            self.started = false;
            self.track = Some(Track { id: state.id.clone(), ..Track::default() });
            self.show(LyricsView::status(&state.id, "idle"));
        }
        let Some(track) = self.track.as_mut() else { return };
        if !self.started {
            if !title.is_empty() {
                track.title = search_title(title, artist);
                track.artist = artist.to_string();
            }
            if state.duration > 0.0 {
                track.duration = state.duration;
            }
            // The length helps pick the right version; it's known a moment
            // after the song starts. Don't wait for it forever.
            if track.duration > 0.0 || state.position > 2.0 {
                self.maybe_start();
            }
        }
    }

    fn maybe_start(&mut self) {
        let Some(track) = self.track.clone() else { return };
        if !self.open || self.started || track.title.is_empty() {
            return;
        }
        self.started = true;
        if let Some(view) = self.cache.get(&track.id).cloned() {
            self.show(view);
            return;
        }
        debug!("Lyrics: looking up {} \"{}\" by \"{}\", {:.0}s", track.id, track.title, track.artist, track.duration);
        self.show(LyricsView::status(&track.id, "loading"));
        let generation = self.generation;
        let (http, api, tx) = (self.http.clone(), self.api.clone(), self.tx.clone());
        self.inflight = Some(tauri::async_runtime::spawn(async move {
            let view = lookup(http, api, track).await;
            let _ = tx.send(Msg::Done { generation, view });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(duration: f64) -> Track {
        Track { id: "FGBhQbmPwH8".into(), title: "One More Time".into(), artist: "Daft Punk".into(), duration }
    }

    fn synced(provider: &'static str, duration: f64, words: &[&str]) -> Candidate {
        Candidate {
            provider,
            title: "One More Time".into(),
            artist: "Daft Punk".into(),
            duration,
            synced: true,
            lines: words.iter().enumerate().map(|(i, w)| Line { time: Some(i as f64 * 5.0), text: (*w).into() }).collect(),
            ..Candidate::default()
        }
    }

    fn plain(words: &[&str]) -> Candidate {
        Candidate {
            provider: "youtube",
            lines: words.iter().map(|w| Line { time: None, text: (*w).into() }).collect(),
            credit: "LyricFind".into(),
            ..Candidate::default()
        }
    }

    const SONG: [&str; 5] = ["One more time", "We're gonna celebrate", "Oh yeah, all right", "Don't stop the dancing", "One more time"];

    #[test]
    fn normalizes_and_cleans_titles() {
        assert_eq!(normalized("Hello, World! (Official Video)"), "hello world");
        assert_eq!(normalized("  Café   Song "), "cafe song");
        assert_eq!(search_title("Song - Artist", "Artist"), "Song");
        assert_eq!(search_title("Artist - Song", "Artist"), "Song");
        assert_eq!(search_title("Theme | Some Game OST", "x"), "Theme");
        assert_eq!(search_title("曲名【ゲームOST】", "x"), "曲名");
    }

    #[test]
    fn parses_lrc_and_plain() {
        let lines = parse_lrc("[ar:Daft Punk]\n[00:10.50]Second\n[00:01.00][01:00.00]First <00:01.20>word\n[00:20.00]");
        let times: Vec<f64> = lines.iter().filter_map(|l| l.time).collect();
        assert_eq!(times, vec![1.0, 10.5, 20.0, 60.0]);
        assert_eq!(lines[0].text, "First word");
        assert_eq!(lines[2].text, "");
        let p = parse_plain("\n\nOne\n\n\n\nTwo\nThree\n\n");
        assert_eq!(p.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["One", "", "Two", "Three"]);
    }

    #[test]
    fn drops_a_leading_credit_line() {
        let mut lines = vec![
            Line { time: Some(0.0), text: "One More Time (Radio Edit) - Daft Punk".into() },
            Line { time: Some(1.0), text: "One more time".into() },
        ];
        drop_credit_lines(&mut lines, "One More Time", "Daft Punk");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "One more time");
    }

    #[test]
    fn picks_the_source_that_agrees_with_the_others() {
        let wrong = synced("lastwave", 320.0, &["Other words", "Entirely", "A different song", "Still not it", "Nope"]);
        let right = synced("lrclib", 320.0, &SONG);
        let view = choose(&track(320.0), vec![wrong, right, plain(&SONG)]);
        assert_eq!((view.status.as_str(), view.provider.as_str(), view.synced), ("found", "LRCLIB", true));
    }

    #[test]
    fn rejects_another_version_by_length() {
        let radio_edit = synced("lastwave", 236.0, &SONG);
        let view = choose(&track(320.0), vec![radio_edit, plain(&SONG)]);
        assert_eq!(view.provider, "YouTube Music");
        assert_eq!(view.credit, "LyricFind");
        assert!(!view.synced);
    }

    #[test]
    fn closer_length_wins_when_both_agree() {
        let close = synced("lastwave", 321.0, &SONG);
        let far = synced("lrclib", 332.0, &SONG);
        assert_eq!(choose(&track(320.0), vec![far, close]).provider, "LastWave Lyrics");
    }

    #[test]
    fn nothing_found() {
        let view = choose(&track(320.0), vec![]);
        assert_eq!(view.status, "none");
        assert!(view.lines.is_empty());
    }

    #[test]
    fn reads_records() {
        let lw = json!({ "title": "One More Time", "artist": "Daft Punk", "durationMs": 320000, "syncType": "word",
            "lines": [{ "start": 1171, "text": "One more time", "isBg": false }, { "start": 2000, "text": "(bg)", "isBg": true }] });
        let c = lastwave_record(&lw).unwrap();
        assert_eq!((c.duration, c.word_synced, c.lines.len()), (320.0, true, 1));
        assert_eq!(c.lines[0].time, Some(1.171));
        let lr = json!({ "trackName": "One More Time", "artistName": "Daft Punk", "duration": 320.0,
            "syncedLyrics": "[00:01.00]a\n[00:02.00]b\n[00:03.00]c", "plainLyrics": "a\nb\nc" });
        assert!(lrclib_record(&lr).unwrap().synced);
        assert!(lrclib_record(&json!({ "instrumental": true })).is_none());
    }
}
