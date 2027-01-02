//! YouTube Music's internal API ("InnerTube"), called straight from Rust.
//!
//!   UI ─invoke─► commands.rs ─► Api::call ─► POST music.youtube.com/youtubei/v1/<endpoint>
//!                                  ├─ Config: ytcfg from the music.youtube.com HTML (API key,
//!                                  │  client context, visitor ID, signed in). Fetched at startup,
//!                                  │  again after sign-in/out, when it's old or a request is refused.
//!                                  └─ Cookies: the engine web view's own, read for every request,
//!                                     so signed-in requests act as the signed-in account.
//!
//! Requests used to run inside the hidden engine page, but that page is busy
//! starting YouTube Music's own app for seconds and answers waited behind it.
//! The engine is now only used to play (`play`, js/play.js).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use tauri::{Url, WebviewWindow};

use crate::music::Play;
use crate::{debug, player, warn};

const ORIGIN: &str = "https://music.youtube.com";
const PLAY_JS: &str = include_str!("../js/play.js");
const TIMEOUT: Duration = Duration::from_secs(20);
/// Fetch the config again after this long (new client version, visitor ID).
const CONFIG_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);

/// A desktop browser like the web view the engine runs in.
#[cfg(target_os = "windows")]
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
#[cfg(not(target_os = "windows"))]
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 \
    (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// What a request needs from the page's ytcfg.
struct Config {
    api_key: String,
    context: Value,
    visitor: String,
    client_name: String,
    client_version: String,
    session_index: String,
    /// The brand account in use; empty for the main account.
    page_id: String,
    signed_in: bool,
    fetched: Instant,
}

pub struct Api {
    engine: WebviewWindow,
    http: reqwest::Client,
    /// Held while fetching, so requests that arrive meanwhile wait for the
    /// same fetch instead of starting their own.
    config: tokio::sync::Mutex<Option<Arc<Config>>>,
}

impl Api {
    pub fn new(engine: WebviewWindow) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .gzip(true)
            .timeout(TIMEOUT)
            .build()
            .expect("HTTP client");
        Self { engine, http, config: tokio::sync::Mutex::new(None) }
    }

    /// Fetch the config now (at startup), so the first page doesn't wait
    /// for it. Returns whether the cookies are signed in.
    pub async fn warm(&self) -> Option<bool> {
        match self.config().await {
            Ok(config) => Some(config.signed_in),
            Err(e) => {
                warn!("API config: {e}");
                None
            }
        }
    }

    /// Forget the config: sign-in changed, or YouTube refused a request.
    pub fn invalidate(&self, why: &str) {
        if let Ok(mut config) = self.config.try_lock() {
            if config.take().is_some() {
                crate::note!("API config dropped ({why}); fetching again on the next request");
            }
        } else {
            // A fetch is running; it reads the cookies as they are now.
            debug!("API config being fetched while dropping it ({why})");
        }
    }

    /// Fetch the config again now: another account is in use. Waits for a
    /// running fetch, which may still have read the last account's cookies.
    pub async fn refresh(&self) -> Result<(String, String), String> {
        self.config.lock().await.take();
        self.identity().await
    }

    /// Who requests act as: the Google login's number and the brand
    /// account's page ID (empty for the main account).
    pub async fn identity(&self) -> Result<(String, String), String> {
        let config = self.config().await?;
        Ok((config.session_index.clone(), config.page_id.clone()))
    }

    /// The accounts to choose from: the main one and its brand accounts.
    /// YouTube Music's own "Switch account" asks this address, which is
    /// outside /youtubei/v1. Sent without the page ID, as the main account:
    /// the whole list is only sure to come back that way.
    pub async fn account_switcher(&self) -> Result<Value, String> {
        let config = self.config().await?;
        let cookies = self.cookies().await;
        let auth = cookies.authorization().ok_or("no sign-in cookies")?;
        let response = self
            .http
            .get(format!("{ORIGIN}/getAccountSwitcherEndpoint"))
            .header("X-Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .header("Accept-Language", accept_language())
            .header("X-Goog-AuthUser", config.session_index.as_str())
            .header("Cookie", cookies.header.as_str())
            .header("Authorization", auth)
            .send()
            .await
            .map_err(|e| format!("couldn't reach YouTube Music: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("YouTube Music answered HTTP {status}"));
        }
        let text = response.text().await.map_err(|e| format!("the answer broke off: {e}"))?;
        serde_json::from_str(without_guard(&text)).map_err(|e| format!("not JSON: {e}"))
    }

    /// POST /youtubei/v1/<endpoint>. `endpoint` is always one of ours
    /// (browse, account/account_menu…), never from the UI; `body` is merged
    /// with the client context.
    pub async fn call(&self, endpoint: &'static str, body: Value) -> Result<Value, String> {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        debug!("API {endpoint} #{id} {}", short(&body));
        for attempt in 0..2 {
            match self.send(id, endpoint, &body).await {
                Ok(data) => return Ok(data),
                // An old visitor ID or client version: fetch the config again once.
                Err(Failure::Refused(status)) if attempt == 0 => {
                    self.invalidate(&format!("HTTP {status} on {endpoint}"));
                }
                Err(Failure::Refused(status)) => {
                    return Err(format!("YouTube Music refused the request (HTTP {status})"))
                }
                Err(Failure::Other(e)) => return Err(e),
            }
        }
        unreachable!("the loop returns")
    }

    async fn send(&self, id: u64, endpoint: &str, body: &Value) -> Result<Value, Failure> {
        let started = Instant::now();
        let config = self.config().await.map_err(Failure::Other)?;
        let config_ms = started.elapsed().as_millis();

        let lap = Instant::now();
        let cookies = self.cookies().await;
        let cookies_ms = lap.elapsed().as_millis();

        let mut payload = Map::new();
        payload.insert("context".into(), config.context.clone());
        if let Value::Object(fields) = body {
            payload.extend(fields.clone());
        }
        let mut url = format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false");
        if !config.api_key.is_empty() {
            url.push_str(&format!("&key={}", config.api_key));
        }
        let mut request = self
            .http
            .post(url)
            .header("Content-Type", "application/json")
            .header("Origin", ORIGIN)
            .header("X-Origin", ORIGIN)
            .header("Referer", format!("{ORIGIN}/"))
            .header("Accept-Language", accept_language())
            .header("X-Goog-AuthUser", config.session_index.as_str())
            .header("X-Youtube-Client-Name", config.client_name.as_str())
            .header("X-Youtube-Client-Version", config.client_version.as_str());
        if !config.visitor.is_empty() {
            request = request.header("X-Goog-Visitor-Id", config.visitor.as_str());
        }
        // Without this YouTube answers as the main account, whichever brand
        // account the cookies are switched to.
        if !config.page_id.is_empty() {
            request = request.header("X-Goog-PageId", config.page_id.as_str());
        }
        if !cookies.header.is_empty() {
            request = request.header("Cookie", cookies.header.as_str());
        }
        if let Some(auth) = cookies.authorization() {
            request = request.header("Authorization", auth);
        }

        let lap = Instant::now();
        let response = request
            .body(serde_json::to_vec(&Value::Object(payload)).unwrap_or_default())
            .send()
            .await
            .map_err(|e| Failure::Other(format!("couldn't reach YouTube Music: {e}")))?;
        let server_ms = lap.elapsed().as_millis();
        let status = response.status();
        let lap = Instant::now();
        let text = response
            .text()
            .await
            .map_err(|e| Failure::Other(format!("the answer broke off: {e}")))?;
        let download_ms = lap.elapsed().as_millis();
        if matches!(status.as_u16(), 400 | 401 | 403) {
            warn!("API {endpoint} #{id} HTTP {status} after {} ms: {}", started.elapsed().as_millis(), snippet(&text));
            return Err(Failure::Refused(status.as_u16()));
        }
        if !status.is_success() {
            warn!("API {endpoint} #{id} HTTP {status} after {} ms: {}", started.elapsed().as_millis(), snippet(&text));
            return Err(Failure::Other(format!("YouTube Music answered HTTP {status}")));
        }
        let lap = Instant::now();
        let data: Value = serde_json::from_str(&text).map_err(|e| Failure::Other(format!("not JSON: {e}")))?;
        let answered = answered_signed_in(&data);
        debug!(
            "API {endpoint} #{id} done in {} ms: config {config_ms} ms, cookies {cookies_ms} ms ({} cookies, \
             SAPISID {}), server {server_ms} ms, download {download_ms} ms, JSON {} ms, {} KB, HTTP {}, \
             config signed in {}, answered signed in {}",
            started.elapsed().as_millis(),
            cookies.count,
            cookies.sapisid.is_some(),
            lap.elapsed().as_millis(),
            text.len() / 1024,
            status.as_u16(),
            config.signed_in,
            answered.map_or("unknown".into(), |a| a.to_string())
        );
        if cookies.sapisid.is_some() && answered == Some(false) {
            // The cookies say signed in but YouTube didn't accept them:
            // the names (never the values) show what was sent.
            warn!(
                "API {endpoint} #{id}: sent sign-in cookies but YouTube answered as signed out. Cookies sent: {}",
                cookies.names.join(", ")
            );
        }
        Ok(data)
    }

    /// The cached config, or a fresh one.
    async fn config(&self) -> Result<Arc<Config>, String> {
        let mut slot = self.config.lock().await;
        if let Some(config) = slot.as_ref().filter(|c| c.fetched.elapsed() < CONFIG_MAX_AGE) {
            return Ok(config.clone());
        }
        let config = Arc::new(self.fetch_config().await?);
        *slot = Some(config.clone());
        Ok(config)
    }

    /// Reads ytcfg from the music.youtube.com HTML, fetched with the engine's
    /// cookies so it describes the signed-in account (or a signed-out visitor).
    async fn fetch_config(&self) -> Result<Config, String> {
        let started = Instant::now();
        let cookies = self.cookies().await;
        let mut request = self.http.get(format!("{ORIGIN}/")).header("Accept-Language", accept_language());
        if !cookies.header.is_empty() {
            request = request.header("Cookie", cookies.header.as_str());
        }
        let mut response = request.send().await.map_err(|e| format!("couldn't reach YouTube Music: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("YouTube Music's page answered HTTP {status}"));
        }
        // The config is in the page's first ~100 KB; signed in, the rest
        // (over 1 MB) is YouTube's own copy of Home. Read only until the
        // config is complete, then drop the connection.
        let mut bytes = Vec::new();
        let mut cfg = Map::new();
        let mut whole = true;
        while let Some(chunk) = response.chunk().await.map_err(|e| format!("the page broke off: {e}"))? {
            bytes.extend_from_slice(&chunk);
            cfg = ytcfg(&String::from_utf8_lossy(&bytes));
            if cfg.contains_key("INNERTUBE_CONTEXT") {
                whole = false;
                break;
            }
        }
        let html_kb = bytes.len() / 1024;
        let text = |key: &str| cfg.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        // Some values are numbers in one version and strings in another.
        let number_or_text = |key: &str, default: &str| {
            cfg.get(key)
                .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
                .unwrap_or_else(|| default.to_string())
        };
        let Some(mut context) = cfg.get("INNERTUBE_CONTEXT").cloned() else {
            return Err("no client context in YouTube Music's page".into());
        };
        let page_id = valid_page_id(number_or_text("DELEGATED_SESSION_ID", ""));
        act_as(&mut context, &page_id);
        let config = Config {
            api_key: text("INNERTUBE_API_KEY"),
            visitor: text("VISITOR_DATA"),
            client_name: number_or_text("INNERTUBE_CONTEXT_CLIENT_NAME", "67"),
            client_version: text("INNERTUBE_CLIENT_VERSION"),
            session_index: number_or_text("SESSION_INDEX", "0"),
            page_id,
            signed_in: cfg.get("LOGGED_IN").and_then(Value::as_bool).unwrap_or(false),
            context,
            fetched: Instant::now(),
        };
        crate::note!(
            "API config fetched in {} ms (read {} KB of the page{}, {} cookies): client {} {}, signed in {}, brand account {}, visitor ID {}",
            started.elapsed().as_millis(),
            html_kb,
            if whole { ", all of it" } else { ", stopped once the config was in" },
            cookies.count,
            text("INNERTUBE_CLIENT_NAME"),
            config.client_version,
            config.signed_in,
            !config.page_id.is_empty(),
            !config.visitor.is_empty()
        );
        if config.client_version.is_empty() {
            warn!("API config: no client version in YouTube Music's page");
        }
        Ok(config)
    }

    /// The engine web view's cookies for music.youtube.com. Read on a
    /// blocking thread: Tauri answers from the main thread (and WebView2
    /// deadlocks if asked from it).
    async fn cookies(&self) -> Cookies {
        let engine = self.engine.clone();
        let read = tauri::async_runtime::spawn_blocking(move || {
            engine.cookies_for_url(Url::parse(ORIGIN).expect("valid URL"))
        })
        .await;
        match read {
            Ok(Ok(list)) => {
                let cookies = Cookies::new(list.iter().map(|c| (c.name().to_string(), c.value().to_string())).collect());
                if cookies.sapisid.is_some() {
                    return cookies;
                }
                // No sign-in cookie for the URL: check the whole store, in
                // case the URL lookup missed the .youtube.com ones.
                match self.all_cookies().await {
                    Some(all) if all.sapisid.is_some() => {
                        warn!(
                            "The engine's cookies for {ORIGIN} had no SAPISID but the cookie store does; \
                             using the store's ({} cookies)",
                            all.count
                        );
                        all
                    }
                    _ => cookies,
                }
            }
            Ok(Err(e)) => {
                warn!("Couldn't read the engine's cookies: {e}");
                Cookies::new(Vec::new())
            }
            Err(e) => {
                warn!("Couldn't read the engine's cookies: {e}");
                Cookies::new(Vec::new())
            }
        }
    }
}

impl Api {
    /// Every cookie in the engine's store that music.youtube.com would get.
    async fn all_cookies(&self) -> Option<Cookies> {
        let engine = self.engine.clone();
        let list = tauri::async_runtime::spawn_blocking(move || engine.cookies()).await.ok()?.ok()?;
        let host = Url::parse(ORIGIN).ok()?.host_str()?.to_string();
        // The most specific domain wins when a name is set on several.
        let mut matching: Vec<_> = list
            .iter()
            .filter(|c| c.domain().is_some_and(|d| domain_matches(&host, d)))
            .map(|c| (c.domain().unwrap_or_default().len(), c.name().to_string(), c.value().to_string()))
            .collect();
        matching.sort_by(|a, b| b.0.cmp(&a.0));
        let mut seen = std::collections::HashSet::new();
        let pairs = matching.into_iter().filter(|(_, n, _)| seen.insert(n.clone())).map(|(_, n, v)| (n, v)).collect();
        Some(Cookies::new(pairs))
    }
}

/// A page ID is only digits; anything else counts as none.
fn valid_page_id(id: String) -> String {
    if id.chars().all(|c| c.is_ascii_digit()) { id } else { String::new() }
}

/// Names the brand account in the client context, as YouTube Music's page
/// does next to the X-Goog-PageId header.
fn act_as(context: &mut Value, page_id: &str) {
    if page_id.is_empty() {
        return;
    }
    if let Some(context) = context.as_object_mut() {
        let user = context.entry("user").or_insert_with(|| Value::Object(Map::new()));
        if let Some(user) = user.as_object_mut() {
            user.insert("onBehalfOfUser".into(), page_id.into());
        }
    }
}

/// Some of YouTube's JSON starts with `)]}'`, so it can't run as a script.
fn without_guard(text: &str) -> &str {
    text.trim_start().strip_prefix(")]}'").unwrap_or(text)
}

/// Whether a cookie set for `domain` (".youtube.com" or "music.youtube.com")
/// is sent to `host`.
fn domain_matches(host: &str, domain: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// YouTube's own note of whether it treated a request as signed in
/// (`responseContext.serviceTrackingParams[].params[]`, key `logged_in`).
pub fn answered_signed_in(data: &Value) -> Option<bool> {
    data.pointer("/responseContext/serviceTrackingParams")?
        .as_array()?
        .iter()
        .filter_map(|service| service.get("params")?.as_array())
        .flatten()
        .find(|param| param.get("key").and_then(Value::as_str) == Some("logged_in"))
        .and_then(|param| param.get("value")?.as_str())
        .map(|value| value == "1")
}

enum Failure {
    /// 400/401/403: the config may be out of date.
    Refused(u16),
    Other(String),
}

struct Cookies {
    header: String,
    count: usize,
    /// Names only, for the log.
    names: Vec<String>,
    sapisid: Option<String>,
}

impl Cookies {
    fn new(list: Vec<(String, String)>) -> Self {
        let find = |name: &str| list.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
        let sapisid = find("SAPISID").or_else(|| find("__Secure-3PAPISID"));
        let header = list.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; ");
        let names = list.iter().map(|(n, _)| n.clone()).collect();
        Self { header, count: list.len(), names, sapisid }
    }

    /// Signed-in requests are signed: SHA-1 of "<time> <SAPISID> <origin>",
    /// the same header YouTube Music's own page sends.
    fn authorization(&self) -> Option<String> {
        let sapisid = self.sapisid.as_ref()?;
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let hash = sha1_smol::Sha1::from(format!("{time} {sapisid} {ORIGIN}")).digest();
        Some(format!("SAPISIDHASH {time}_{hash}"))
    }
}

/// Every `ytcfg.set({...})` object in the page, merged. Calls with other
/// arguments (`ytcfg.set("KEY", value)`) are skipped.
fn ytcfg(html: &str) -> Map<String, Value> {
    const CALL: &str = "ytcfg.set(";
    let mut cfg = Map::new();
    for (start, _) in html.match_indices(CALL) {
        let rest = &html[start + CALL.len()..];
        if !rest.starts_with('{') {
            continue;
        }
        // Reads exactly one JSON value and ignores what follows it.
        if let Some(Ok(Value::Object(fields))) = serde_json::Deserializer::from_str(rest).into_iter::<Value>().next() {
            cfg.extend(fields);
        }
    }
    cfg
}

/// The user's language, like the web view would send it: en_US.UTF-8 → "en-US,en;q=0.9".
fn accept_language() -> String {
    let lang = std::env::var("LANG").unwrap_or_default();
    let tag = lang.split(['.', '@']).next().unwrap_or("").replace('_', "-");
    let base = tag.split('-').next().unwrap_or("").to_string();
    if base.is_empty() || base == "C" || base == "POSIX" {
        "en-US,en;q=0.9".into()
    } else if tag == base {
        base
    } else {
        format!("{tag},{base};q=0.9")
    }
}

/// Start playing in the engine's own player, without reloading the page.
pub fn play(engine: &WebviewWindow, what: &Play) -> Result<(), String> {
    match engine.url() {
        Ok(url) if player::is_player_page(&url) => {}
        _ => return Err("YouTube Music is still loading".into()),
    }
    if !what.is_valid() {
        return Err("Nothing to play".into());
    }
    crate::note!("Play {}", what.describe());
    engine
        .eval(format!("{PLAY_JS}\n__ytmdPlay({})", what.endpoint()))
        .map_err(|e| e.to_string())
}

/// The request body, shortened for the log (continuation tokens are long).
fn short(body: &Value) -> String {
    cut(&body.to_string(), 120)
}

/// The start of an error reply, for the log.
fn snippet(text: &str) -> String {
    cut(&text.split_whitespace().collect::<Vec<_>>().join(" "), 300)
}

fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_domains_match_the_host_and_its_parents() {
        assert!(domain_matches("music.youtube.com", ".youtube.com"));
        assert!(domain_matches("music.youtube.com", "music.youtube.com"));
        assert!(!domain_matches("music.youtube.com", ".google.com"));
        assert!(!domain_matches("music.youtube.com", "notyoutube.com"));
    }

    #[test]
    fn reads_whether_youtube_answered_signed_in() {
        let reply = |v: &str| {
            serde_json::json!({"responseContext": {"serviceTrackingParams": [
                {"service": "CSI", "params": [{"key": "c", "value": "WEB_REMIX"}]},
                {"service": "GFEEDBACK", "params": [{"key": "logged_in", "value": v}]}
            ]}})
        };
        assert_eq!(answered_signed_in(&reply("1")), Some(true));
        assert_eq!(answered_signed_in(&reply("0")), Some(false));
        assert_eq!(answered_signed_in(&serde_json::json!({})), None);
    }

    #[test]
    fn ytcfg_objects_are_merged_and_other_calls_skipped() {
        let html = r#"<script>ytcfg.set({"A":1,"B":"x});"});ytcfg.set("C", 3);
            window.ytcfg.set({"INNERTUBE_API_KEY":"k","INNERTUBE_CONTEXT":{"client":{"clientName":"WEB_REMIX"}}}) ;</script>"#;
        let cfg = ytcfg(html);
        assert_eq!(cfg["A"], 1);
        assert_eq!(cfg["B"], "x});");
        assert_eq!(cfg["INNERTUBE_API_KEY"], "k");
        assert!(cfg.get("C").is_none());
    }

    #[test]
    fn a_brand_account_is_named_in_the_context() {
        let mut context = serde_json::json!({ "client": {}, "user": { "lockedSafetyMode": false } });
        act_as(&mut context, "123");
        assert_eq!(context["user"], serde_json::json!({ "lockedSafetyMode": false, "onBehalfOfUser": "123" }));
        let mut main = serde_json::json!({ "client": {} });
        act_as(&mut main, "");
        assert_eq!(main, serde_json::json!({ "client": {} }));
        assert_eq!(valid_page_id("123".into()), "123");
        assert_eq!(valid_page_id("null".into()), "");
    }

    #[test]
    fn the_guard_before_json_is_dropped() {
        assert_eq!(without_guard(")]}'\n{}").trim(), "{}");
        assert_eq!(without_guard("{}"), "{}");
    }

    #[test]
    fn signed_requests_use_sapisid() {
        let cookies = Cookies::new(vec![("__Secure-3PAPISID".into(), "abc".into()), ("PREF".into(), "f6=8".into())]);
        assert_eq!(cookies.header, "__Secure-3PAPISID=abc; PREF=f6=8");
        let auth = cookies.authorization().unwrap();
        let (_, hash) = auth.trim_start_matches("SAPISIDHASH ").split_once('_').unwrap();
        assert_eq!(hash.len(), 40);
        assert!(Cookies::new(vec![]).authorization().is_none());
    }

    #[test]
    fn shortening_keeps_whole_characters() {
        assert_eq!(cut("héllo", 2), "hé…");
        assert_eq!(cut("hi", 5), "hi");
    }
}
