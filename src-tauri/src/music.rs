//! Turns YouTube Music's internal API replies (large, nested, changing JSON)
//! into the small shapes the custom UI draws: a page with an optional header
//! and a list of shelves of items. All knowledge of YouTube's JSON layout is
//! in this file, so when YouTube changes it, this is the one place to fix.
//!
//!   browse reply ─► Page { header, chips, shelves[ Shelf { items[ Item ] } ], continuation }
//!   continuation reply ─► More { shelves | items, continuation }
//!   search reply ─► SearchResults { filters, top, shelves, continuation }
//!   suggestions reply ─► Suggestions { queries, items }
//!   next reply ─► WatchTabs { lyrics, comments } (the player page's tabs)
//!   lyrics browse reply ─► YoutubeLyrics { text, credit }
//!   comments reply ─► Comments { count, sorts, comments, continuation }
//!
//! Everything here is untrusted page data: image URLs are filtered through
//! player::allowed_image_url, and IDs are checked before they're sent back.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::player;

/// What clicking a title or cover opens: a browse page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Browse {
    pub browse_id: String,
    #[serde(default)]
    pub params: Option<String>,
    /// album, playlist, artist, podcast, page
    #[serde(default)]
    pub kind: String,
}

/// What a Play button plays: a song (video ID), optionally inside a list, or
/// a whole list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Play {
    #[serde(default)]
    pub video_id: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub params: Option<String>,
}

/// A piece of text that may link to a page (artist and album names).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browse: Option<Browse>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// song, video, album, playlist, artist, podcast, category, other
    pub kind: String,
    pub title: String,
    pub subtitle: Vec<Run>,
    pub thumbnail: String,
    /// Round picture (artists).
    pub round: bool,
    /// 16:9 picture (videos).
    pub wide: bool,
    pub open: Option<Browse>,
    pub play: Option<Play>,
    /// Track length, for track lists.
    pub duration: String,
    /// Track number or chart position.
    pub index: String,
    /// Greyed out by YouTube Music (not playable here).
    pub unavailable: bool,
    /// Category buttons: their stripe colour, "#rrggbb".
    pub color: String,
    /// Its ⋮ menu, as YouTube Music has it, for the right-click menu.
    pub menu: Vec<MenuItem>,
}

/// One entry of an item's menu that the app can do. YouTube Music's
/// entries for things the app doesn't have (download, save to playlist,
/// edit or delete a playlist, report…) are left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItem {
    pub text: String,
    /// YouTube's icon name (QUEUE_PLAY_NEXT, MIX…); the UI picks its own icon.
    pub icon: String,
    /// "play", "open", "service" (sent to the engine) or "link" (copy it).
    pub action: String,
    pub play: Option<Play>,
    pub open: Option<Browse>,
    /// For "service": `{ <one of SERVICE_ENDPOINTS>: {…} }`, exactly as
    /// YouTube Music's own menu sends it (commands::menu_action).
    pub endpoint: Option<Value>,
    /// For "link": the item's music.youtube.com address.
    pub link: String,
}

/// The menu actions the engine is asked to do, as YouTube Music's own menu
/// does them: play next / add to queue, feedback (not interested, remove
/// from history, pin to Speed dial, save to library…), like, subscribe.
pub const SERVICE_ENDPOINTS: [&str; 5] =
    ["queueAddEndpoint", "feedbackEndpoint", "likeEndpoint", "subscribeEndpoint", "unsubscribeEndpoint"];

/// The entries of an item's or a header's menu (menuRenderer, or the newer
/// menuPopupRenderer in view-model cards).
fn menu(r: &Value, link: &str) -> Vec<MenuItem> {
    let list = r
        .pointer("/menu/menuRenderer/items")
        .or_else(|| find_key(r, "menuPopupRenderer").and_then(|p| p.get("items")))
        .or_else(|| find_key(r, "menuRenderer").and_then(|p| p.get("items")))
        .and_then(Value::as_array);
    let mut out = Vec::new();
    for entry in list.into_iter().flatten() {
        let Some((kind, e)) = entry.as_object().and_then(|o| o.iter().next()) else { continue };
        let (label, icon, endpoint) = match kind.as_str() {
            "menuNavigationItemRenderer" => ("text", "icon", "navigationEndpoint"),
            "menuServiceItemRenderer" => ("text", "icon", "serviceEndpoint"),
            "toggleMenuServiceItemRenderer" => ("defaultText", "defaultIcon", "defaultServiceEndpoint"),
            _ => continue,
        };
        let text = e.get(label).map(text).unwrap_or_default();
        let ep = e.get(endpoint).unwrap_or(&Value::Null);
        if text.is_empty() {
            continue;
        }
        let mut item = MenuItem {
            text,
            icon: str_at(e, &format!("/{icon}/iconType")).unwrap_or_default().to_string(),
            ..MenuItem::default()
        };
        if let Some(p) = play(ep) {
            item.action = "play".into();
            item.play = Some(p);
        } else if let Some(b) = browse(ep) {
            item.action = "open".into();
            item.open = Some(b);
        } else if ep.get("shareEntityEndpoint").is_some() || ep.get("showDialogCommand").is_some() && item.icon == "SHARE" {
            if link.is_empty() {
                continue;
            }
            item.action = "link".into();
            item.text = "Copy link".into();
            item.link = link.to_string();
        } else if let Some(key) = SERVICE_ENDPOINTS.iter().find(|k| ep.get(**k).is_some()) {
            item.action = "service".into();
            let mut only = serde_json::Map::new();
            only.insert((*key).to_string(), ep[*key].clone());
            item.endpoint = Some(Value::Object(only));
        } else {
            continue;
        }
        out.push(item);
    }
    out
}

/// The music.youtube.com address of what an item plays or opens.
fn link_of(play: Option<&Play>, open: Option<&Browse>) -> String {
    let base = "https://music.youtube.com";
    if let Some(id) = play.and_then(|p| p.video_id.as_deref()) {
        return format!("{base}/watch?v={id}");
    }
    if let Some(b) = open {
        let id = b.browse_id.as_str();
        return match id.strip_prefix("VL") {
            Some(list) => format!("{base}/playlist?list={list}"),
            None if id.starts_with("UC") => format!("{base}/channel/{id}"),
            None => format!("{base}/browse/{id}"),
        };
    }
    play.and_then(|p| p.playlist_id.as_deref()).map(|id| format!("{base}/playlist?list={id}")).unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub title: String,
    pub strapline: String,
    /// The shelf's "More" page.
    pub more: Option<Browse>,
    /// The button's text when it isn't "More" (Speed dial: "History").
    pub more_label: String,
    /// carousel (cover row), list (song rows), grid (covers that wrap),
    /// categories (coloured buttons), tracks (album or playlist track list),
    /// speed-dial (two rows of covers with the title on the picture)
    pub layout: String,
    pub items: Vec<Item>,
    /// More tracks of a long playlist.
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    /// album, playlist, artist, page
    pub kind: String,
    pub title: String,
    /// "Album • 2023"
    pub subtitle: Vec<Run>,
    /// The album's or playlist's artists, with links.
    pub artists: Vec<Run>,
    /// "12 songs • 45 minutes", "15.9M subscribers"
    pub details: String,
    pub description: String,
    pub thumbnail: String,
    pub play: Option<Play>,
    /// Artists: start a radio.
    pub radio: Option<Play>,
    /// Albums and playlists: play them shuffled (the Shuffle button).
    pub shuffle: Option<Play>,
    /// The page's ⋮ menu (right-click the header).
    pub menu: Vec<MenuItem>,
}

/// A filter chip above Home ("Relax", "Workout"…).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chip {
    pub text: String,
    pub browse: Browse,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub header: Option<Header>,
    pub chips: Vec<Chip>,
    pub shelves: Vec<Shelf>,
    /// More shelves (Home scrolls on).
    pub continuation: Option<String>,
    /// The Library's "Sort by" (Recently played, A to Z…).
    pub sort: Option<Sort>,
}

/// A page's sort menu: what it's sorted by now, and the other choices.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    pub label: String,
    pub options: Vec<SortOption>,
}

/// One sort choice: loading `continuation` (through browse) gives the same
/// page sorted that way.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortOption {
    pub text: String,
    pub continuation: String,
    pub selected: bool,
}

/// The browse page a chip opens: its own endpoint, or (Library) the first
/// browse inside the commands it runs.
fn chip_target(nav: &Value) -> Option<Browse> {
    browse(nav).or_else(|| {
        nav.pointer("/commandExecutorCommand/commands")?.as_array()?.iter().find_map(|c| c.get("browseEndpoint").and(browse(c)))
    })
}

/// The Library's sort menu (musicSortFilterButtonRenderer).
fn sort_menu(header: &Value) -> Option<Sort> {
    let button = find_key(header, "musicSortFilterButtonRenderer")?;
    let label = button.get("title").map(text).unwrap_or_default();
    let options = button
        .pointer("/menu/musicMultiSelectMenuRenderer/options")?
        .as_array()?
        .iter()
        .filter_map(|o| o.get("musicMultiSelectMenuItemRenderer"))
        .filter_map(|o| {
            let text = o.get("title").map(text)?;
            let continuation = o
                .pointer("/selectedCommand/commandExecutorCommand/commands")?
                .as_array()?
                .iter()
                .find_map(|c| str_at(c, "/browseSectionListReloadEndpoint/continuation/reloadContinuationData/continuation"))
                .filter(|t| valid_id(t))?;
            Some(SortOption { selected: text == label, text, continuation: continuation.to_string() })
        })
        .collect::<Vec<_>>();
    (!options.is_empty()).then_some(Sort { label, options })
}

/// The answer to a continuation: more shelves for a page, or more tracks for
/// a track list.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    pub shelves: Vec<Shelf>,
    pub items: Vec<Item>,
    pub continuation: Option<String>,
}

// ------------------------------------------------------------------ IDs

/// IDs and tokens from YouTube go back into scripts and requests: only
/// accept the characters they're made of.
pub fn valid_id(id: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_\-%=.]{1,2000}$").unwrap());
    re.is_match(id)
}

impl Play {
    pub fn is_valid(&self) -> bool {
        let ok = |v: &Option<String>| v.as_deref().map_or(true, valid_id);
        (self.video_id.is_some() || self.playlist_id.is_some())
            && ok(&self.video_id)
            && ok(&self.playlist_id)
            && ok(&self.params)
    }

    /// For the log: "song X, playlist Y, params Z", what there is of it.
    pub fn describe(&self) -> String {
        let id = |kind, id: &Option<String>| id.as_ref().map(|id| crate::log::private(kind, id));
        [
            id("song", &self.video_id),
            id("playlist", &self.playlist_id),
            self.params.as_ref().map(|p| format!("params {p}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }

    /// The endpoint YouTube Music's own player understands.
    pub fn endpoint(&self) -> Value {
        let mut inner = serde_json::Map::new();
        if let Some(v) = &self.video_id {
            inner.insert("videoId".into(), v.clone().into());
        }
        if let Some(v) = &self.playlist_id {
            inner.insert("playlistId".into(), v.clone().into());
        }
        if let Some(v) = &self.params {
            inner.insert("params".into(), v.clone().into());
        }
        let key = if self.video_id.is_some() { "watchEndpoint" } else { "watchPlaylistEndpoint" };
        serde_json::json!({ key: inner })
    }
}

impl Browse {
    pub fn is_valid(&self) -> bool {
        valid_id(&self.browse_id) && self.params.as_deref().map_or(true, valid_id)
    }
}

// ------------------------------------------------------------------ small helpers

/// Plain text of a YouTube text object: { simpleText } or { runs: [{ text }] }.
pub fn text(v: &Value) -> String {
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return s.to_string();
    }
    if let Some(s) = v.get("content").and_then(Value::as_str) {
        return s.to_string();
    }
    v.get("runs")
        .and_then(Value::as_array)
        .map(|runs| runs.iter().filter_map(|r| r.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default()
}

fn str_at<'a>(v: &'a Value, pointer: &str) -> Option<&'a str> {
    v.pointer(pointer).and_then(Value::as_str)
}

fn kind_of(page_type: &str) -> &'static str {
    match page_type {
        "MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK" => "album",
        "MUSIC_PAGE_TYPE_PLAYLIST" => "playlist",
        "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_USER_CHANNEL" | "MUSIC_PAGE_TYPE_LIBRARY_ARTIST" => "artist",
        "MUSIC_PAGE_TYPE_PODCAST_SHOW_DETAIL_PAGE" => "podcast",
        _ => "page",
    }
}

/// The kind of page a browse ID opens, from its prefix.
pub fn kind_of_id(browse_id: &str) -> &'static str {
    if browse_id.starts_with("MPRE") {
        "album"
    } else if browse_id.starts_with("VL") {
        "playlist"
    } else if browse_id.starts_with("UC") {
        "artist"
    } else if browse_id.starts_with("MPSP") {
        "podcast"
    } else {
        "page"
    }
}

/// A browseEndpoint (found directly or inside a navigation endpoint).
fn browse(endpoint: &Value) -> Option<Browse> {
    let b = endpoint.get("browseEndpoint").unwrap_or(endpoint);
    let browse_id = b.get("browseId")?.as_str()?.to_string();
    let page_type = str_at(b, "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType");
    let kind = page_type.map(kind_of).unwrap_or_else(|| kind_of_id(&browse_id));
    let found = Browse {
        params: b.get("params").and_then(Value::as_str).map(String::from),
        browse_id,
        kind: kind.into(),
    };
    found.is_valid().then_some(found)
}

/// A watchEndpoint or watchPlaylistEndpoint (found directly or inside a
/// navigation endpoint).
fn play(endpoint: &Value) -> Option<Play> {
    let w = endpoint.get("watchEndpoint").or_else(|| endpoint.get("watchPlaylistEndpoint"))?;
    let get = |k: &str| w.get(k).and_then(Value::as_str).map(String::from);
    let found = Play { video_id: get("videoId"), playlist_id: get("playlistId"), params: get("params") };
    found.is_valid().then_some(found)
}

/// Text runs, keeping links to artist, album and playlist pages.
fn runs(v: &Value) -> Vec<Run> {
    v.get("runs")
        .and_then(Value::as_array)
        .map(|runs| {
            runs.iter()
                .filter_map(|r| {
                    let text = r.get("text")?.as_str()?.to_string();
                    let browse = r.get("navigationEndpoint").and_then(browse).filter(|b| b.kind != "page");
                    Some(Run { text, browse })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The first "thumbnails" list anywhere inside `v`.
fn find_thumbnails(v: &Value) -> Option<&Vec<Value>> {
    match v {
        Value::Object(map) => {
            if let Some(list) = map.get("thumbnails").and_then(Value::as_array) {
                if !list.is_empty() {
                    return Some(list);
                }
            }
            map.values().find_map(find_thumbnails)
        }
        Value::Array(list) => list.iter().find_map(find_thumbnails),
        _ => None,
    }
}

/// The largest picture in `v`, asked for at `size`×`size` pixels where the
/// image server allows it (0 keeps it as it is). Empty if there is none or
/// it isn't from an allowed image host.
fn thumbnail(v: &Value, size: u32) -> String {
    let Some(list) = find_thumbnails(v) else { return String::new() };
    best_image(list, size)
}

/// The widest of `list` ([{url, width}…]), checked and resized as for `thumbnail`.
fn best_image(list: &[Value], size: u32) -> String {
    let best = list
        .iter()
        .max_by_key(|t| t.get("width").and_then(Value::as_u64).unwrap_or(0))
        .and_then(|t| t.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let url = if best.starts_with("//") { format!("https:{best}") } else { best.to_string() };
    match player::allowed_image_url(&url) {
        Some(_) if size > 0 => resize(&url, size),
        Some(_) => url,
        None => String::new(),
    }
}

/// Google's image servers take the size in the URL ("=w120-h120-…").
fn resize(url: &str, size: u32) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"=w\d+-h\d+").unwrap());
    if url.contains("googleusercontent.com") || url.contains("ggpht.com") {
        re.replace(url, format!("=w{size}-h{size}").as_str()).into_owned()
    } else {
        url.to_string()
    }
}

/// 0xAARRGGBB as "#rrggbb".
fn color(argb: u64) -> String {
    format!("#{:06x}", argb & 0xff_ffff)
}

/// The first value under `key` anywhere inside `v`.
fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(map) => map.get(key).or_else(|| map.values().find_map(|x| find_key(x, key))),
        Value::Array(list) => list.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}

/// Every value under `key` inside `v`, without looking inside the found ones.
fn find_all<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                if k == key {
                    out.push(x);
                } else {
                    find_all(x, key, out);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|x| find_all(x, key, out)),
        _ => {}
    }
}

/// A continuation token worth asking for. YouTube sometimes ends a list with
/// a placeholder ("CONTENT_RELOAD_CONTINUATION_TOKEN_DEFAULT") that it then
/// refuses (HTTP 400): that's the end of the list, not more to load.
fn real_token(token: &str) -> bool {
    valid_id(token) && !token.chars().all(|c| c.is_ascii_uppercase() || c == '_')
}

fn next_continuation(v: &Value) -> Option<String> {
    let token = str_at(v, "/continuations/0/nextContinuationData/continuation")
        .or_else(|| str_at(v, "/continuations/0/reloadContinuationData/continuation"))?;
    real_token(token).then(|| token.to_string())
}

fn continuation_item(v: &Value) -> Option<String> {
    let c = v.get("continuationItemRenderer")?;
    let token = str_at(c, "/continuationEndpoint/continuationCommand/token")
        .or_else(|| str_at(c, "/button/buttonRenderer/command/continuationCommand/token"))?;
    real_token(token).then(|| token.to_string())
}

// ------------------------------------------------------------------ items

fn two_row_item(r: &Value) -> Item {
    let nav = r.get("navigationEndpoint").cloned().unwrap_or_default();
    let open = browse(&nav);
    let direct = play(&nav);
    let overlay = r
        .pointer("/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint")
        .and_then(play);
    let video_type = str_at(&nav, "/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType");
    let kind = match (&open, video_type) {
        (Some(b), _) => b.kind.clone(),
        (None, Some("MUSIC_VIDEO_TYPE_ATV" | "MUSIC_VIDEO_TYPE_OMV")) => "song".into(),
        (None, Some(_)) => "video".into(),
        _ => "other".into(),
    };
    let crop = str_at(r, "/thumbnailRenderer/musicThumbnailRenderer/thumbnailCrop").unwrap_or("");
    let aspect = r.get("aspectRatio").and_then(Value::as_str).unwrap_or("");
    let wide = aspect.contains("16_9");
    Item {
        title: r.get("title").map(text).unwrap_or_default(),
        subtitle: r.get("subtitle").map(runs).unwrap_or_default(),
        thumbnail: thumbnail(r.get("thumbnailRenderer").unwrap_or(&Value::Null), if wide { 480 } else { 400 }),
        round: crop == "MUSIC_THUMBNAIL_CROP_CIRCLE" || kind == "artist",
        wide,
        play: direct.or(overlay),
        open,
        kind,
        ..Item::default()
    }
}

/// The newer "view model" card (Speed dial): a lockupViewModel with the
/// picture, the title, and what a tap does.
fn lockup_item(r: &Value) -> Item {
    let tap = r.pointer("/rendererContext/commandContext/onTap/innertubeCommand").cloned().unwrap_or_default();
    let open = browse(&tap);
    let direct = play(&tap);
    let picture = r.pointer("/contentImage/thumbnailViewModel").unwrap_or(&Value::Null);
    let overlay = picture
        .get("overlays")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| o.pointer("/thumbnailHoverOverlayViewModel/rendererContext/commandContext/onTap/innertubeCommand"))
        .find_map(play);
    let video_type = str_at(&tap, "/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType");
    let kind = match (&open, video_type) {
        (Some(b), _) => b.kind.clone(),
        (None, Some("MUSIC_VIDEO_TYPE_ATV" | "MUSIC_VIDEO_TYPE_OMV")) => "song".into(),
        (None, Some(_)) => "video".into(),
        _ => "other".into(),
    };
    let meta = r.pointer("/metadata/lockupMetadataViewModel").unwrap_or(&Value::Null);
    // Lines under the title, when there are any: "Song • Artist".
    let subtitle = meta
        .pointer("/metadata/contentMetadataViewModel/metadataRows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|row| row.get("metadataParts").and_then(Value::as_array).into_iter().flatten())
        .filter_map(|part| str_at(part, "/text/content"))
        .filter(|t| !t.trim().is_empty())
        .map(String::from)
        .collect::<Vec<_>>()
        .join(" • ");
    let sources = picture.pointer("/image/sources").and_then(Value::as_array);
    Item {
        title: str_at(meta, "/title/content").unwrap_or_default().to_string(),
        subtitle: if subtitle.is_empty() { Vec::new() } else { vec![Run { text: subtitle, browse: None }] },
        thumbnail: sources.map(|list| best_image(list, 400)).unwrap_or_default(),
        round: kind == "artist",
        play: direct.or(overlay),
        open,
        kind,
        ..Item::default()
    }
}

fn list_item(r: &Value) -> Item {
    let columns: Vec<&Value> = r
        .get("flexColumns")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text")).collect())
        .unwrap_or_default();
    let title_run = columns.first().and_then(|c| c.pointer("/runs/0"));
    let mut subtitle: Vec<Run> = Vec::new();
    for column in columns.iter().skip(1) {
        let parts = runs(column);
        if parts.iter().all(|r| r.text.trim().is_empty()) {
            continue;
        }
        if !subtitle.is_empty() {
            subtitle.push(Run { text: " • ".into(), browse: None });
        }
        subtitle.extend(parts);
    }

    let open = r.get("navigationEndpoint").and_then(browse);
    let play = r
        .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint")
        .and_then(play)
        .or_else(|| title_run.and_then(|t| t.get("navigationEndpoint")).and_then(play))
        .or_else(|| {
            let id = str_at(r, "/playlistItemData/videoId")?;
            let p = Play { video_id: Some(id.into()), playlist_id: None, params: None };
            p.is_valid().then_some(p)
        });
    let video_type = title_run
        .and_then(|t| str_at(t, "/navigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType"));
    let kind = match (&open, video_type) {
        (Some(b), _) => b.kind.clone(),
        (None, Some(t)) if t != "MUSIC_VIDEO_TYPE_ATV" && t != "MUSIC_VIDEO_TYPE_OMV" => "video".into(),
        _ => "song".into(),
    };
    let duration = r
        .pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text")
        .map(text)
        .unwrap_or_default();
    let index = r
        .get("index")
        .or_else(|| r.pointer("/customIndexColumn/musicCustomIndexColumnRenderer/text"))
        .map(text)
        .unwrap_or_default();
    let crop = str_at(r, "/thumbnail/musicThumbnailRenderer/thumbnailCrop").unwrap_or("");
    Item {
        title: title_run.and_then(|t| t.get("text")).and_then(Value::as_str).unwrap_or_default().to_string(),
        subtitle,
        thumbnail: thumbnail(r.get("thumbnail").unwrap_or(&Value::Null), 120),
        round: crop == "MUSIC_THUMBNAIL_CROP_CIRCLE" || kind == "artist",
        open,
        play,
        kind,
        duration,
        index,
        unavailable: r.get("musicItemRendererDisplayPolicy").and_then(Value::as_str)
            == Some("MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT"),
        ..Item::default()
    }
}

fn category_item(r: &Value) -> Option<Item> {
    let open = r.get("clickCommand").and_then(browse)?;
    Some(Item {
        kind: "category".into(),
        title: r.get("buttonText").map(text).unwrap_or_default(),
        color: r.pointer("/solid/leftStripeColor").and_then(Value::as_u64).map(color).unwrap_or_default(),
        open: Some(open),
        ..Item::default()
    })
}

/// One entry of a shelf, or None for kinds the UI doesn't show.
fn item(v: &Value) -> Option<Item> {
    let (mut item, r) = if let Some(r) = v.get("musicTwoRowItemRenderer") {
        (two_row_item(r), r)
    } else if let Some(r) = v.get("musicResponsiveListItemRenderer") {
        (list_item(r), r)
    } else if let Some(r) = v.get("musicNavigationButtonRenderer") {
        return category_item(r);
    } else if let Some(r) = v.get("lockupViewModel") {
        (lockup_item(r), r)
    } else {
        crate::debug!("Parser: skipped an item of an unknown kind: {}", keys(v));
        return None;
    };
    item.menu = menu(r, &link_of(item.play.as_ref(), item.open.as_ref()));
    (!item.title.is_empty() && (item.open.is_some() || item.play.is_some())).then_some(item)
}

fn items(list: Option<&Value>) -> (Vec<Item>, Option<String>) {
    let mut out = Vec::new();
    let mut continuation = None;
    for v in list.and_then(Value::as_array).into_iter().flatten() {
        if let Some(token) = continuation_item(v) {
            continuation = Some(token);
        } else if let Some(item) = item(v) {
            out.push(item);
        }
    }
    (out, continuation)
}

// ------------------------------------------------------------------ shelves

fn shelf(v: &Value) -> Option<Shelf> {
    let (key, r) = v.as_object()?.iter().next()?;
    let mut shelf = match key.as_str() {
        "musicCarouselShelfRenderer" | "musicImmersiveCarouselShelfRenderer" => {
            let h = r.pointer("/header/musicCarouselShelfBasicHeaderRenderer").unwrap_or(&Value::Null);
            let (items, _) = items(r.get("contents"));
            let rows = r.pointer("/contents/0/musicResponsiveListItemRenderer").is_some();
            Shelf {
                title: h.get("title").map(text).unwrap_or_default(),
                strapline: h.get("strapline").map(text).unwrap_or_default(),
                more: h
                    .pointer("/moreContentButton/buttonRenderer/navigationEndpoint")
                    .and_then(browse)
                    .or_else(|| h.pointer("/title/runs/0/navigationEndpoint").and_then(browse)),
                more_label: String::new(),
                layout: if rows { "list".into() } else { "carousel".into() },
                items,
                continuation: None,
            }
        }
        "musicShelfRenderer" => {
            let (items, token) = items(r.get("contents"));
            Shelf {
                title: r.get("title").map(text).unwrap_or_default(),
                strapline: String::new(),
                more: r.get("bottomEndpoint").and_then(browse)
                    .or_else(|| r.pointer("/title/runs/0/navigationEndpoint").and_then(browse)),
                more_label: String::new(),
                layout: "list".into(),
                items,
                continuation: token.or_else(|| next_continuation(r)),
            }
        }
        "musicPlaylistShelfRenderer" => {
            let (items, token) = items(r.get("contents"));
            Shelf {
                layout: "tracks".into(),
                items,
                continuation: token.or_else(|| next_continuation(r)),
                ..Shelf::default()
            }
        }
        // Speed dial: the newer "view model" format.
        "musicGridCarouselShelfViewModel" => {
            let (items, _) = items(r.get("contents"));
            let button = r.pointer("/headerTrailingButton/buttonViewModel");
            Shelf {
                title: str_at(r, "/header/sectionHeaderViewModel/headline/content").unwrap_or_default().to_string(),
                more: button.and_then(|b| b.pointer("/onTap/innertubeCommand")).and_then(browse),
                more_label: button.and_then(|b| str_at(b, "/title")).unwrap_or_default().to_string(),
                layout: "speed-dial".into(),
                items,
                ..Shelf::default()
            }
        }
        "gridRenderer" => {
            let (items, token) = items(r.get("items"));
            Shelf {
                title: r.pointer("/header/gridHeaderRenderer/title").map(text).unwrap_or_default(),
                layout: "grid".into(),
                items,
                continuation: token.or_else(|| next_continuation(r)),
                ..Shelf::default()
            }
        }
        _ => {
            crate::debug!("Parser: skipped a section of an unknown kind: {key} ({})", keys(r));
            return None;
        }
    };
    if shelf.items.is_empty() {
        crate::debug!("Parser: skipped an empty {key} \"{}\"", shelf.title);
        return None;
    }
    if shelf.items.iter().all(|i| i.kind == "category") {
        shelf.layout = "categories".into();
    }
    Some(shelf)
}

/// An object's keys, for the debug log ("a, b, c").
fn keys(v: &Value) -> String {
    v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

fn shelves(list: Option<&Value>) -> Vec<Shelf> {
    list.and_then(Value::as_array).map(|l| l.iter().filter_map(shelf).collect()).unwrap_or_default()
}

// ------------------------------------------------------------------ headers

fn header(data: &Value, browse_id: &str) -> Option<Header> {
    const KEYS: [&str; 5] = [
        "musicResponsiveHeaderRenderer",
        "musicImmersiveHeaderRenderer",
        "musicVisualHeaderRenderer",
        "musicDetailHeaderRenderer",
        "musicHeaderRenderer",
    ];
    let (key, h) = KEYS.iter().find_map(|k| find_key(data, k).map(|h| (*k, h)))?;
    let kind = match key {
        "musicImmersiveHeaderRenderer" | "musicVisualHeaderRenderer" => "artist",
        "musicHeaderRenderer" => "page",
        _ => match kind_of_id(browse_id) {
            "page" => "playlist",
            k => k,
        },
    };
    let mut header = Header {
        kind: kind.into(),
        title: h.get("title").map(text).unwrap_or_default(),
        subtitle: h.get("subtitle").map(runs).unwrap_or_default(),
        artists: h.get("straplineTextOne").map(runs).unwrap_or_default(),
        details: h.get("secondSubtitle").map(text).unwrap_or_default(),
        description: h
            .pointer("/description/musicDescriptionShelfRenderer/description")
            .or_else(|| h.get("description"))
            .map(text)
            .unwrap_or_default(),
        // Artists have a wide banner: keep its own size.
        thumbnail: h
            .get("thumbnail")
            .or_else(|| h.get("foregroundThumbnail"))
            .map(|t| thumbnail(t, if kind == "artist" { 0 } else { 544 }))
            .unwrap_or_default(),
        ..Header::default()
    };
    // Album and playlist: the big Play button, and "Shuffle play" from the
    // header's ⋮ menu (found by its icon, so any language works).
    if let Some(buttons) = h.get("buttons").and_then(Value::as_array) {
        header.play = buttons
            .iter()
            .find_map(|b| b.pointer("/musicPlayButtonRenderer/playNavigationEndpoint"))
            .and_then(play);
        header.shuffle = buttons
            .iter()
            .filter_map(|b| b.pointer("/menuRenderer/items").and_then(Value::as_array))
            .flatten()
            .filter_map(|i| i.get("menuNavigationItemRenderer"))
            .find(|i| str_at(i, "/icon/iconType") == Some("MUSIC_SHUFFLE"))
            .and_then(|i| i.get("navigationEndpoint"))
            .and_then(play)
            .or_else(|| shuffle_button(data, buttons));
    }
    // Artist: Play (shuffle) and Radio, subscriber and listener counts.
    if kind == "artist" {
        header.play = h.pointer("/playButton/buttonRenderer/navigationEndpoint").and_then(play);
        header.radio = h.pointer("/startRadioButton/buttonRenderer/navigationEndpoint").and_then(play);
        let subscribers = h
            .pointer("/subscriptionButton/subscribeButtonRenderer/longSubscriberCountText")
            .map(text)
            .unwrap_or_default();
        let listeners = h.get("monthlyListenerCount").map(text).unwrap_or_default();
        header.details = [subscribers, listeners].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" • ");
    }
    let target = Browse { browse_id: browse_id.to_string(), params: None, kind: header.kind.clone() };
    header.menu = menu(h, &link_of(None, Some(&target)));
    // Trailing " • " left over from YouTube's separators.
    while header.subtitle.last().is_some_and(|r| r.text.trim() == "•" || r.text.trim().is_empty()) {
        header.subtitle.pop();
    }
    while header.artists.last().is_some_and(|r| r.browse.is_none() && r.text.trim().chars().all(|c| "•&,".contains(c))) {
        header.artists.pop();
    }
    header.details = header.details.trim_end_matches([' ', '•']).to_string();
    Some(header)
}

/// What a playlist page's own shuffle button plays. The button only names a
/// command by its key; the command itself (a watchPlaylistEndpoint with the
/// shuffle params) is in the reply's entity updates.
fn shuffle_button(data: &Value, buttons: &[Value]) -> Option<Play> {
    let button = buttons
        .iter()
        .filter_map(|b| b.get("toggleButtonRenderer"))
        .find(|b| str_at(b, "/defaultIcon/iconType") == Some("MUSIC_SHUFFLE"))?;
    // "default" switches shuffle on, "toggled" switches it off again.
    let key = find_key(button.get("defaultServiceEndpoint")?, "commandEntityKey")?.as_str()?;
    let command = data
        .pointer("/frameworkUpdates/entityBatchUpdate/mutations")?
        .as_array()?
        .iter()
        .find(|m| str_at(m, "/entityKey") == Some(key))?;
    let endpoint = find_key(command, "watchPlaylistEndpoint")?;
    let get = |k: &str| endpoint.get(k).and_then(Value::as_str).map(String::from);
    // Without params it would play in order.
    let found = Play { video_id: None, playlist_id: Some(get("playlistId")?), params: Some(get("params")?) };
    found.is_valid().then_some(found)
}

// ------------------------------------------------------------------ pages

/// A watchPlaylistEndpoint's params for "Shuffle play" (what YouTube
/// Music's own menu items send), for pages that don't have them: people's
/// playlists and albums, and the ones YouTube makes (IDs starting with RD).
/// With the first, YouTube answers an RD playlist with an empty queue.
const SHUFFLE_PARAMS: &str = "wAEB8gECKAE%3D";
const SHUFFLE_PARAMS_RD: &str = "wAEB8gECGAE%3D";

/// A browse reply as a page: Home, Explore, a category, an album, a playlist
/// or an artist.
pub fn page(data: &Value, browse_id: &str) -> Page {
    let mut page = Page { header: header(data, browse_id), ..Page::default() };
    let mut lists = Vec::new();
    find_all(data, "sectionListRenderer", &mut lists);
    for list in lists {
        page.shelves.extend(shelves(list.get("contents")));
        if page.continuation.is_none() {
            page.continuation = next_continuation(list);
        }
        // Home has its chips in the header; the Library has them beside its
        // sort button (musicSideAlignedItemRenderer), each running commands.
        // Its icon-only "Clear filters" chip has no text and is left out.
        let header = list.get("header").unwrap_or(&Value::Null);
        let chips = header.pointer("/chipCloudRenderer/chips").or_else(|| find_key(header, "chipCloudRenderer").and_then(|c| c.get("chips")));
        if let Some(chips) = chips.and_then(Value::as_array) {
            page.chips = chips
                .iter()
                .filter_map(|c| {
                    let c = c.get("chipCloudChipRenderer")?;
                    Some(Chip {
                        text: c.get("text").map(text).filter(|t| !t.is_empty())?,
                        browse: c.get("navigationEndpoint").and_then(chip_target)?,
                        selected: c.get("isSelected").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect();
        }
        if page.sort.is_none() {
            page.sort = sort_menu(header);
        }
    }
    // An album or playlist without its own Play button plays its tracks.
    if let Some(header) = page.header.as_mut() {
        if header.play.is_none() && matches!(header.kind.as_str(), "album" | "playlist") {
            header.play = page
                .shelves
                .iter()
                .filter(|s| s.layout == "tracks" || s.layout == "list")
                .flat_map(|s| s.items.iter())
                .find_map(|i| i.play.as_ref().and_then(|p| p.playlist_id.clone()))
                .or_else(|| browse_id.strip_prefix("VL").map(String::from))
                .map(|id| Play { video_id: None, playlist_id: Some(id), params: None })
                .filter(Play::is_valid);
        }
    }
    // Neither a Shuffle play menu item nor a shuffle button: YouTube
    // Music's shuffle is the same playlist with these params.
    if let Some(header) = page.header.as_mut() {
        if header.shuffle.is_none() && matches!(header.kind.as_str(), "album" | "playlist") {
            header.shuffle = header
                .play
                .as_ref()
                .and_then(|p| p.playlist_id.clone())
                .map(|id| {
                    let params = if id.starts_with("RD") { SHUFFLE_PARAMS_RD } else { SHUFFLE_PARAMS };
                    crate::note!("Shuffle: {} doesn't say how, using {params}", crate::log::private("page", browse_id));
                    Play { video_id: None, playlist_id: Some(id), params: Some(params.into()) }
                })
                .filter(Play::is_valid);
        }
    }
    // Album tracks come in a plain musicShelfRenderer; draw them as tracks.
    if page.header.as_ref().is_some_and(|h| h.kind == "album" || h.kind == "playlist") {
        if let Some(first) = page.shelves.iter_mut().find(|s| s.layout == "list" || s.layout == "tracks") {
            first.layout = "tracks".into();
        }
    }
    page
}

/// A continuation reply: more shelves (sectionListContinuation) or more
/// tracks (appendContinuationItemsAction / musicPlaylistShelfContinuation).
pub fn more(data: &Value) -> More {
    let mut out = More::default();
    if let Some(c) = data.pointer("/continuationContents/sectionListContinuation") {
        out.shelves = shelves(c.get("contents"));
        out.continuation = next_continuation(c);
    }
    for key in ["musicPlaylistShelfContinuation", "musicShelfContinuation", "gridContinuation"] {
        if let Some(c) = data.pointer(&format!("/continuationContents/{key}")) {
            let (items, token) = items(c.get("contents").or_else(|| c.get("items")));
            out.items = items;
            out.continuation = token.or_else(|| next_continuation(c));
        }
    }
    let mut appended = Vec::new();
    find_all(data, "continuationItems", &mut appended);
    for list in appended {
        let (items, token) = items(Some(list));
        out.items.extend(items);
        if token.is_some() {
            out.continuation = token;
        }
    }
    out
}

// ------------------------------------------------------------------ search

/// The longest search the UI may send; YouTube Music's own box allows ~150.
pub const MAX_QUERY: usize = 200;

/// A search filter chip (Songs, Albums…). `params` None is "All".
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchFilter {
    pub text: String,
    pub params: Option<String>,
    pub selected: bool,
}

/// The top result card: the best match, a Play/Shuffle button, and a few of
/// its songs beside it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopResult {
    pub item: Item,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub filters: Vec<SearchFilter>,
    pub top: Option<TopResult>,
    pub shelves: Vec<Shelf>,
    /// More results of a filtered search (Songs…), loaded on scroll.
    pub continuation: Option<String>,
}

/// While typing: suggested searches and direct matches.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestions {
    pub queries: Vec<String>,
    pub items: Vec<Item>,
}

/// The top result (musicCardShelfRenderer).
fn top_result(c: &Value) -> Option<TopResult> {
    let title = c.pointer("/title/runs/0")?;
    let nav = title.get("navigationEndpoint").unwrap_or(&Value::Null);
    let open = browse(nav);
    // A song plays from its title; an artist, album or playlist from its
    // Play/Shuffle button.
    let play = play(nav).or_else(|| {
        c.get("buttons")?
            .as_array()?
            .iter()
            .find_map(|b| b.pointer("/buttonRenderer/command").and_then(play))
    });
    let video_type = str_at(nav, "/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType");
    let kind = match (&open, video_type) {
        (Some(b), _) => b.kind.clone(),
        (None, Some(t)) if t != "MUSIC_VIDEO_TYPE_ATV" && t != "MUSIC_VIDEO_TYPE_OMV" => "video".into(),
        _ => "song".into(),
    };
    let item = Item {
        title: title.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        subtitle: c.get("subtitle").map(runs).unwrap_or_default(),
        thumbnail: thumbnail(c.get("thumbnail").unwrap_or(&Value::Null), 544),
        round: kind == "artist",
        open,
        play,
        kind,
        ..Item::default()
    };
    if item.title.is_empty() || (item.open.is_none() && item.play.is_none()) {
        return None;
    }
    let mut item = item;
    item.menu = menu(c, &link_of(item.play.as_ref(), item.open.as_ref()));
    let (items, _) = items(c.get("contents"));
    Some(TopResult { item, items })
}

/// A search reply. Unfiltered, the results come as one item per
/// itemSectionRenderer (no shelf titles): they're gathered into one list.
/// Filtered (Songs, Albums…), they're a musicShelfRenderer that continues.
pub fn search(data: &Value) -> SearchResults {
    let mut out = SearchResults::default();
    let list = data
        .pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
        .or_else(|| find_key(data, "sectionListRenderer"));
    let Some(list) = list else { return out };

    if let Some(chips) = list.pointer("/header/chipCloudRenderer/chips").and_then(Value::as_array) {
        for chip in chips.iter().filter_map(|c| c.get("chipCloudChipRenderer")) {
            // The icon-only "Clear filters" chip has no text: "All" stands in for it.
            let Some(text) = chip.get("text").map(text).filter(|t| !t.is_empty()) else { continue };
            let params = str_at(chip, "/navigationEndpoint/searchEndpoint/params").filter(|p| valid_id(p));
            out.filters.push(SearchFilter {
                text,
                params: params.map(String::from),
                selected: chip.get("isSelected").and_then(Value::as_bool).unwrap_or(false),
            });
        }
        if !out.filters.is_empty() {
            let any = out.filters.iter().any(|f| f.selected);
            out.filters.insert(0, SearchFilter { text: "All".into(), params: None, selected: !any });
        }
    }

    let mut loose = Vec::new();
    for section in list.get("contents").and_then(Value::as_array).into_iter().flatten() {
        if let Some(card) = section.get("musicCardShelfRenderer") {
            if out.top.is_none() {
                out.top = top_result(card);
            }
        } else if let Some(group) = section.get("itemSectionRenderer") {
            let (found, _) = items(group.get("contents"));
            loose.extend(found);
        } else if let Some(shelf) = shelf(section) {
            if out.continuation.is_none() {
                out.continuation = shelf.continuation.clone();
            }
            out.shelves.push(shelf);
        }
    }
    if !loose.is_empty() {
        out.shelves.insert(0, Shelf { title: "Results".into(), layout: "list".into(), items: loose, ..Shelf::default() });
    }
    // The continuing shelf loads its own more; the page doesn't.
    if out.shelves.len() == 1 {
        out.shelves[0].continuation = out.continuation.clone();
    }
    out
}

/// A music/get_search_suggestions reply.
pub fn suggestions(data: &Value) -> Suggestions {
    let mut out = Suggestions::default();
    let mut sections = Vec::new();
    find_all(data, "searchSuggestionsSectionRenderer", &mut sections);
    for section in sections {
        for entry in section.get("contents").and_then(Value::as_array).into_iter().flatten() {
            if let Some(s) = entry.get("searchSuggestionRenderer") {
                let query = str_at(s, "/navigationEndpoint/searchEndpoint/query")
                    .map(String::from)
                    .unwrap_or_else(|| s.get("suggestion").map(text).unwrap_or_default());
                if !query.is_empty() {
                    out.queries.push(query);
                }
            } else if let Some(found) = item(entry) {
                out.items.push(found);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ player page tabs

/// What the `next` reply for a song says about its player-page tabs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WatchTabs {
    /// Browse ID of YouTube Music's own lyrics (MPLYt_…).
    pub lyrics: Option<String>,
    /// The token that loads the Comments tab (through `next`).
    pub comments: Option<String>,
}

pub fn watch_tabs(data: &Value) -> WatchTabs {
    let mut out = WatchTabs::default();
    let tabs = data
        .pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")
        .and_then(Value::as_array);
    for tab in tabs.into_iter().flatten().filter_map(|t| t.get("tabRenderer")) {
        let page_type = str_at(tab, "/endpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType");
        if page_type == Some("MUSIC_PAGE_TYPE_TRACK_LYRICS") {
            out.lyrics = str_at(tab, "/endpoint/browseEndpoint/browseId").filter(|id| valid_id(id)).map(String::from);
        }
        // The Comments tab has no endpoint of its own, only a token to load it.
        if let Some(list) = tab.pointer("/content/sectionListRenderer") {
            let target = list.get("targetId").and_then(Value::as_str).unwrap_or_default();
            let is_comments = tab.get("title").map(text).is_some_and(|t| t.to_lowercase().contains("comment"))
                || (page_type.is_none() && !target.is_empty());
            if is_comments && out.comments.is_none() {
                out.comments = next_continuation(list);
            }
        }
    }
    out
}

/// YouTube Music's own lyrics: plain text and its credit ("LyricFind").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct YoutubeLyrics {
    pub text: String,
    pub credit: String,
}

pub fn youtube_lyrics(data: &Value) -> Option<YoutubeLyrics> {
    let shelf = find_key(data, "musicDescriptionShelfRenderer")?;
    // Not named `text`: that would hide the text() helper used below.
    let lyrics = shelf.get("description").map(text)?.replace("\r\n", "\n").replace('\r', "\n");
    let lyrics = lyrics.trim().to_string();
    if lyrics.is_empty() {
        return None;
    }
    let credit = shelf.get("footer").map(text).unwrap_or_default();
    let credit = credit.trim_start_matches("Source:").trim().to_string();
    Some(YoutubeLyrics { text: lyrics, credit })
}

// ------------------------------------------------------------------ comments

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentSort {
    pub title: String,
    pub token: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: String,
    pub avatar: String,
    /// The author's channel, to open it.
    pub channel: Option<Browse>,
    pub text: String,
    pub published: String,
    pub likes: String,
    pub reply_count: String,
    /// Loads the replies (through `next`).
    pub replies: Option<String>,
    /// The video's own channel or an artist wrote it.
    pub creator: bool,
    pub verified: bool,
    /// The creator liked it (the heart).
    pub hearted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comments {
    /// "133,192 Comments"; only on the first page.
    pub count: String,
    /// Top and Newest; only on the first page.
    pub sorts: Vec<CommentSort>,
    pub comments: Vec<Comment>,
    pub continuation: Option<String>,
}

fn token_of(v: &Value) -> Option<String> {
    let c = v.get("continuationItemRenderer")?;
    str_at(c, "/continuationEndpoint/continuationCommand/token")
        .or_else(|| str_at(c, "/button/buttonRenderer/command/continuationCommand/token"))
        .filter(|t| real_token(t))
        .map(String::from)
}

/// A comments reply (the first page, a sort, more comments or replies).
/// Comments come in YouTube's "view model" format: each thread names keys,
/// and the text, author and counts are entities in frameworkUpdates.
pub fn comments(data: &Value) -> Comments {
    let mut out = Comments::default();
    let mut entities: std::collections::HashMap<&str, &Value> = std::collections::HashMap::new();
    if let Some(list) = data.pointer("/frameworkUpdates/entityBatchUpdate/mutations").and_then(Value::as_array) {
        for m in list {
            if let (Some(key), Some(payload)) = (m.get("entityKey").and_then(Value::as_str), m.get("payload")) {
                if let Some((_, inner)) = payload.as_object().and_then(|o| o.iter().next()) {
                    entities.insert(key, inner);
                }
            }
        }
    }
    let mut items = Vec::new();
    for endpoint in data.get("onResponseReceivedEndpoints").and_then(Value::as_array).into_iter().flatten() {
        for action in ["reloadContinuationItemsCommand", "appendContinuationItemsAction"] {
            if let Some(list) = endpoint.pointer(&format!("/{action}/continuationItems")).and_then(Value::as_array) {
                items.extend(list.iter());
            }
        }
    }
    for item in items {
        if let Some(h) = item.get("commentsHeaderRenderer") {
            out.count = h.get("countText").map(text).unwrap_or_default();
            let subs = h.pointer("/sortMenu/sortFilterSubMenuRenderer/subMenuItems").and_then(Value::as_array);
            out.sorts = subs
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    let token = str_at(s, "/serviceEndpoint/continuationCommand/token")
                        .or_else(|| str_at(s, "/continuation/reloadContinuationData/continuation"))
                        .filter(|t| valid_id(t))?;
                    Some(CommentSort {
                        title: s.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
                        token: token.to_string(),
                        selected: s.get("selected").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect();
        } else if let Some(thread) = item.get("commentThreadRenderer") {
            let Some(view) = thread.pointer("/commentViewModel/commentViewModel") else { continue };
            let entity = |key: &str| view.get(key).and_then(Value::as_str).and_then(|k| entities.get(k)).copied();
            let Some(c) = entity("commentKey") else { continue };
            let author = c.get("author").unwrap_or(&Value::Null);
            let toolbar = c.get("toolbar").unwrap_or(&Value::Null);
            let comment = Comment {
                id: str_at(c, "/properties/commentId").unwrap_or_default().to_string(),
                author: str_at(author, "/displayName").unwrap_or_default().to_string(),
                avatar: str_at(author, "/avatarThumbnailUrl")
                    .and_then(player::allowed_image_url)
                    .map(|u| u.to_string())
                    .unwrap_or_default(),
                channel: author.pointer("/channelCommand/innertubeCommand").and_then(browse),
                text: str_at(c, "/properties/content/content").unwrap_or_default().to_string(),
                published: str_at(c, "/properties/publishedTime").unwrap_or_default().to_string(),
                likes: str_at(toolbar, "/likeCountNotliked").unwrap_or_default().trim().to_string(),
                reply_count: str_at(toolbar, "/replyCount").unwrap_or_default().trim().to_string(),
                replies: thread
                    .pointer("/replies/commentRepliesRenderer/subThreads")
                    .and_then(Value::as_array)
                    .and_then(|list| list.iter().find_map(token_of)),
                creator: author.get("isCreator").and_then(Value::as_bool).unwrap_or(false)
                    || author.get("isArtist").and_then(Value::as_bool).unwrap_or(false),
                verified: author.get("isVerified").and_then(Value::as_bool).unwrap_or(false),
                hearted: entity("toolbarStateKey").and_then(|t| str_at(t, "/heartState")) == Some("TOOLBAR_HEART_STATE_HEARTED"),
            };
            if !comment.text.is_empty() || !comment.author.is_empty() {
                out.comments.push(comment);
            }
        } else if let Some(token) = token_of(item) {
            out.continuation = Some(token);
        }
    }
    out
}

/// The Up next tab: the engine's queue as js/queue.js reads it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    /// "Playing from"
    pub title: String,
    /// "Flameblade Mix"
    pub source: String,
    /// Filter chips for what plays next ("All", "Familiar", "Discover"…).
    pub chips: Vec<QueueChip>,
    /// In queue order; `index` is the position to send back to queue_play.
    pub items: Vec<Item>,
    /// The item playing now.
    pub current: Option<usize>,
    /// Where autoplay's own picks start, if they're shown.
    pub automix_from: Option<usize>,
    /// The player page's Related and Lyrics tabs.
    pub related: Option<Browse>,
    pub lyrics: Option<Browse>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueChip {
    pub text: String,
    pub selected: bool,
}

/// Turns js/queue.js's answer into the Up next tab.
pub fn queue(v: &Value) -> Queue {
    let mut out = Queue {
        title: v.pointer("/header/title").map(text).unwrap_or_default(),
        source: v.pointer("/header/subtitle").map(text).unwrap_or_default(),
        ..Queue::default()
    };
    out.chips = v
        .get("chips")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let text = c.get("text").map(text).filter(|t| !t.is_empty())?;
            Some(QueueChip { text, selected: c.get("selected").and_then(Value::as_bool).unwrap_or(false) })
        })
        .collect();
    for (i, entry) in v.get("items").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let d = entry.get("data").unwrap_or(&Value::Null);
        let video_id = d.get("videoId").and_then(Value::as_str).map(String::from);
        // The artist line YouTube Music shows in its queue; the long one adds album and year.
        let byline = d.get("shortBylineText").map(runs).filter(|r| !r.is_empty());
        let item = Item {
            kind: "song".into(),
            title: d.get("title").map(text).unwrap_or_default(),
            subtitle: byline.or_else(|| d.get("longBylineText").map(runs)).unwrap_or_default(),
            thumbnail: d.get("thumbnail").map(|t| thumbnail(t, 120)).unwrap_or_default(),
            duration: d.get("lengthText").map(text).unwrap_or_default(),
            index: i.to_string(),
            play: Some(Play { video_id, playlist_id: None, params: None }).filter(Play::is_valid),
            ..Item::default()
        };
        if entry.get("selected").and_then(Value::as_bool) == Some(true) {
            out.current = Some(i);
        }
        if out.automix_from.is_none() && entry.get("automix").and_then(Value::as_bool) == Some(true) {
            out.automix_from = Some(i);
        }
        out.items.push(item);
    }
    for tab in v.get("tabs").and_then(Value::as_array).into_iter().flatten() {
        let Some(target) = tab.get("endpoint").and_then(browse) else { continue };
        match str_at(tab, "/endpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType") {
            Some("MUSIC_PAGE_TYPE_TRACK_RELATED") => out.related = Some(target),
            Some("MUSIC_PAGE_TYPE_TRACK_LYRICS") => out.lyrics = Some(target),
            _ => {}
        }
    }
    out
}

/// The signed-in account's name, handle and photo, from account/account_menu
/// (the call YouTube Music's own account menu makes).
pub fn account(data: &Value) -> Result<player::Account, String> {
    let header = data
        .pointer("/actions/0/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer")
        .ok_or("no account header in the reply")?;
    Ok(player::Account {
        name: header.get("accountName").map(text).unwrap_or_default(),
        handle: header.get("channelHandle").map(text).unwrap_or_default(),
        photo: header.get("accountPhoto").map(|p| thumbnail(p, 96)).unwrap_or_default(),
        ..Default::default()
    })
}

/// The accounts in YouTube Music's "Switch account" list
/// (Api::account_switcher). The log says how many there were and why any was
/// left out, never which.
pub fn identities(data: &Value) -> Vec<player::Identity> {
    let mut items = Vec::new();
    find_all(data, "accountItem", &mut items);
    let mut out: Vec<player::Identity> = Vec::new();
    for item in &items {
        match identity(item) {
            Ok(found) if out.iter().any(|i| i.authuser == found.authuser && i.page_id == found.page_id) => {
                crate::warn!("Account list: left one out, it has the same IDs as another");
            }
            Ok(found) => out.push(found),
            Err(why) => crate::warn!("Account list: left one out, {why}"),
        }
    }
    crate::note!("Account list: {} in YouTube's answer, {} usable", items.len(), out.len());
    out
}

/// One entry of the list. A brand account's page ID is in the link the entry
/// opens, in a token of its own, or in the sync ID ("<page>||<account>"; the
/// main account's is "<account>||").
fn identity(item: &Value) -> Result<player::Identity, &'static str> {
    if item.get("isDisabled").and_then(Value::as_bool) == Some(true) {
        return Err("YouTube marks it as disabled");
    }
    let name = item.get("accountName").map(text).filter(|name| !name.is_empty()).ok_or("it has no name")?;
    let digits = |id: &str| (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string());
    let link = find_key(item, "signinUrl")
        .and_then(Value::as_str)
        .and_then(|link| tauri::Url::parse(player::HOME).ok()?.join(link).ok());
    let in_link = |key: &str| {
        let link = link.as_ref()?;
        let (_, value) = link.query_pairs().find(|(k, _)| k.eq_ignore_ascii_case(key))?;
        digits(&value)
    };
    let token = find_key(item, "pageId").and_then(Value::as_str).and_then(digits);
    let sync = || {
        let (page, account) = str_at(find_key(item, "datasyncIdToken")?, "/datasyncIdToken")?.split_once("||")?;
        if account.is_empty() { None } else { digits(page) }
    };
    let page_id = in_link("pageid").or(token).or_else(sync);
    if page_id.is_none() && find_key(item, "pageIdToken").is_some() {
        return Err("it's a brand account without a page ID");
    }
    if page_id.is_none() && link.is_none() {
        return Err("it has no link and no page ID");
    }
    Ok(player::Identity {
        authuser: in_link("authuser").unwrap_or_else(|| "0".into()),
        page_id: page_id.unwrap_or_default(),
        name,
        handle: item.get("channelHandle").map(text).unwrap_or_default(),
        photo: item.get("accountPhoto").map(|p| thumbnail(p, 96)).unwrap_or_default(),
        selected: item.get("isSelected").and_then(Value::as_bool) == Some(true),
    })
}

/// `list` without the account in use: the one requests act as, or else the
/// one YouTube marks.
pub fn other_identities(mut list: Vec<player::Identity>, authuser: &str, page_id: &str) -> Vec<player::Identity> {
    let used = list
        .iter()
        .position(|i| i.authuser == authuser && i.page_id == page_id)
        .or_else(|| list.iter().position(|i| i.selected));
    if let Some(at) = used {
        list.remove(at);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_reply() {
        let row = |title: &str, sub: &str, id: &str| json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": sub }] } } }
            ]
        }});
        let data = json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
            "sectionListRenderer": {
                "header": { "chipCloudRenderer": { "chips": [
                    { "chipCloudChipRenderer": { "text": { "runs": [{ "text": "Songs" }] },
                        "navigationEndpoint": { "searchEndpoint": { "query": "q", "params": "EgWKAQII" } } } }
                ] } },
                "contents": [
                    { "musicCardShelfRenderer": {
                        "title": { "runs": [{ "text": "Daft Punk", "navigationEndpoint": { "browseEndpoint": {
                            "browseId": "UCRr1xG_2WIDs18a6cIiCxeA",
                            "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": {
                                "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } }] },
                        "subtitle": { "runs": [{ "text": "Artist" }] },
                        "buttons": [{ "buttonRenderer": { "command": { "watchPlaylistEndpoint": {
                            "playlistId": "RDAOni3jl65KF37F9JYsJM8DGg" } } } }],
                        "contents": [row("One More Time", "Song", "FGBhQbmPwH8")]
                    } },
                    { "itemSectionRenderer": { "contents": [row("Around the World", "Song • Daft Punk", "K0HSD_i2DvA")] } },
                    { "itemSectionRenderer": { "contents": [row("Get Lucky", "Song • Daft Punk", "5NV6Rdv1a3I")] } }
                ]
            } } } }] } } });
        let r = search(&data);
        assert_eq!(r.filters.len(), 2);
        assert_eq!((r.filters[0].text.as_str(), r.filters[0].selected), ("All", true));
        assert_eq!(r.filters[1].params.as_deref(), Some("EgWKAQII"));
        let top = r.top.expect("top result");
        assert_eq!(top.item.kind, "artist");
        assert!(top.item.round && top.item.open.is_some());
        assert_eq!(top.item.play.unwrap().playlist_id.as_deref(), Some("RDAOni3jl65KF37F9JYsJM8DGg"));
        assert_eq!(top.items.len(), 1);
        assert_eq!(r.shelves.len(), 1);
        assert_eq!(r.shelves[0].items.len(), 2);
        assert_eq!(r.shelves[0].items[1].title, "Get Lucky");
    }

    #[test]
    fn watch_tabs_and_youtube_lyrics() {
        let next = json!({ "contents": { "singleColumnMusicWatchNextResultsRenderer": { "tabbedRenderer": {
            "watchNextTabbedResultsRenderer": { "tabs": [
                { "tabRenderer": { "title": "Up next" } },
                { "tabRenderer": { "title": "Lyrics", "endpoint": { "browseEndpoint": { "browseId": "MPLYt_FY0XZwCKdnl",
                    "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": {
                        "pageType": "MUSIC_PAGE_TYPE_TRACK_LYRICS" } } } } } },
                { "tabRenderer": { "title": "Comments", "content": { "sectionListRenderer": {
                    "continuations": [{ "reloadContinuationData": { "continuation": "Eg0SC0ZHQmhR" } }],
                    "targetId": "FGBhQbmPwH8" } } } }
            ] } } } } });
        let tabs = watch_tabs(&next);
        assert_eq!(tabs.lyrics.as_deref(), Some("MPLYt_FY0XZwCKdnl"));
        assert_eq!(tabs.comments.as_deref(), Some("Eg0SC0ZHQmhR"));

        let lyrics = json!({ "contents": { "sectionListRenderer": { "contents": [{ "musicDescriptionShelfRenderer": {
            "description": { "runs": [{ "text": "One more time\r\nOne more time\r\n" }] },
            "footer": { "runs": [{ "text": "Source: LyricFind" }] } } }] } } });
        let y = youtube_lyrics(&lyrics).unwrap();
        assert_eq!(y.text, "One more time\nOne more time");
        assert_eq!(y.credit, "LyricFind");
    }

    #[test]
    fn comments_reply() {
        let data = json!({
            "onResponseReceivedEndpoints": [
                { "reloadContinuationItemsCommand": { "continuationItems": [{ "commentsHeaderRenderer": {
                    "countText": { "runs": [{ "text": "133,192" }, { "text": " Comments" }] },
                    "sortMenu": { "sortFilterSubMenuRenderer": { "subMenuItems": [
                        { "title": "Top", "selected": true, "serviceEndpoint": { "continuationCommand": { "token": "TOP" } } },
                        { "title": "Newest", "selected": false, "serviceEndpoint": { "continuationCommand": { "token": "NEW" } } }
                    ] } } } }] } },
                { "reloadContinuationItemsCommand": { "continuationItems": [
                    { "commentThreadRenderer": {
                        "commentViewModel": { "commentViewModel": { "commentKey": "c1", "toolbarStateKey": "t1" } },
                        "replies": { "commentRepliesRenderer": { "subThreads": [{ "continuationItemRenderer": {
                            "continuationEndpoint": { "continuationCommand": { "token": "Replies1" } } } }] } } } },
                    { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "More1" } } } }
                ] } }
            ],
            "frameworkUpdates": { "entityBatchUpdate": { "mutations": [
                { "entityKey": "c1", "payload": { "commentEntityPayload": {
                    "properties": { "commentId": "Ugz", "content": { "content": "Great song" }, "publishedTime": "5 years ago" },
                    "author": { "displayName": "@someone", "isCreator": false, "isVerified": true,
                        "avatarThumbnailUrl": "https://yt3.ggpht.com/abc=s88" },
                    "toolbar": { "likeCountNotliked": "7.3K", "replyCount": "43" } } } },
                { "entityKey": "t1", "payload": { "engagementToolbarStateEntityPayload": { "heartState": "TOOLBAR_HEART_STATE_HEARTED" } } }
            ] } }
        });
        let c = comments(&data);
        assert_eq!(c.count, "133,192 Comments");
        assert_eq!(c.sorts.len(), 2);
        assert!(c.sorts[0].selected && c.sorts[1].token == "NEW");
        assert_eq!(c.comments.len(), 1);
        let first = &c.comments[0];
        assert_eq!((first.text.as_str(), first.likes.as_str(), first.reply_count.as_str()), ("Great song", "7.3K", "43"));
        assert!(first.hearted && first.verified && !first.creator);
        assert_eq!(first.replies.as_deref(), Some("Replies1"));
        assert_eq!(first.avatar, "https://yt3.ggpht.com/abc=s88");
        assert_eq!(c.continuation.as_deref(), Some("More1"));
    }

    #[test]
    fn item_menus_keep_what_the_app_can_do() {
        let data = json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": "Discovery" }] },
            "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_abc",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } },
            "menu": { "menuRenderer": { "items": [
                { "menuNavigationItemRenderer": { "text": { "runs": [{ "text": "Shuffle play" }] }, "icon": { "iconType": "MUSIC_SHUFFLE" },
                    "navigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_x", "params": "wAEB8gECKAE%3D" } } } },
                { "menuServiceItemRenderer": { "text": { "runs": [{ "text": "Play next" }] }, "icon": { "iconType": "QUEUE_PLAY_NEXT" },
                    "serviceEndpoint": { "clickTrackingParams": "x", "queueAddEndpoint": { "queueTarget": { "playlistId": "OLAK5uy_x" } } } } },
                { "menuServiceItemDownloadRenderer": { "serviceEndpoint": { "offlinePlaylistEndpoint": {} } } },
                { "menuNavigationItemRenderer": { "text": { "runs": [{ "text": "Save to playlist" }] },
                    "navigationEndpoint": { "addToPlaylistEndpoint": { "playlistId": "OLAK5uy_x" } } } },
                { "menuNavigationItemRenderer": { "text": { "runs": [{ "text": "Share" }] }, "icon": { "iconType": "SHARE" },
                    "navigationEndpoint": { "shareEntityEndpoint": { "serializedShareEntity": "x" } } } },
                { "toggleMenuServiceItemRenderer": { "defaultText": { "runs": [{ "text": "Save to library" }] },
                    "defaultIcon": { "iconType": "BOOKMARK_BORDER" },
                    "defaultServiceEndpoint": { "likeEndpoint": { "status": "LIKE", "target": { "playlistId": "OLAK5uy_x" } } } } }
            ] } }
        } });
        let it = item(&data).unwrap();
        let actions: Vec<&str> = it.menu.iter().map(|m| m.action.as_str()).collect();
        assert_eq!(actions, vec!["play", "service", "link", "service"]);
        assert_eq!(it.menu[2].link, "https://music.youtube.com/browse/MPREb_abc");
        // Only the endpoint itself goes back, without its tracking data.
        assert_eq!(it.menu[1].endpoint, Some(json!({ "queueAddEndpoint": { "queueTarget": { "playlistId": "OLAK5uy_x" } } })));
        assert_eq!(link_of(Some(&Play { video_id: Some("abcdefghijk".into()), playlist_id: None, params: None }), None),
            "https://music.youtube.com/watch?v=abcdefghijk");
    }

    #[test]
    fn library_chips_and_sort() {
        let sort_option = |title: &str, token: &str| json!({ "musicMultiSelectMenuItemRenderer": {
            "title": { "runs": [{ "text": title }] },
            "selectedCommand": { "commandExecutorCommand": { "commands": [
                { "musicCheckboxFormItemMutatedCommand": { "newCheckedState": true } },
                { "browseSectionListReloadEndpoint": { "continuation": { "reloadContinuationData": { "continuation": token } } } }
            ] } } } });
        let data = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
            "sectionListRenderer": {
                "header": { "musicSideAlignedItemRenderer": {
                    "startItems": [{ "chipCloudRenderer": { "chips": [
                        { "chipCloudChipRenderer": { "icon": { "iconType": "CLOSE" }, "isSelected": true,
                            "navigationEndpoint": { "commandExecutorCommand": { "commands": [
                                { "browseEndpoint": { "browseId": "FEmusic_library_landing" } }] } } } },
                        { "chipCloudChipRenderer": { "text": { "runs": [{ "text": "Playlists" }] },
                            "navigationEndpoint": { "commandExecutorCommand": { "commands": [
                                { "browseEndpoint": { "browseId": "FEmusic_liked_playlists" } }] } } } }
                    ] } }],
                    "endItems": [{ "musicSortFilterButtonRenderer": { "title": { "runs": [{ "text": "Recently played" }] },
                        "menu": { "musicMultiSelectMenuRenderer": { "options": [
                            sort_option("Recent activity", "TOKENA"), sort_option("Recently played", "TOKENB")
                        ] } } } }]
                } },
                "contents": []
            } } } }] } } });
        let p = page(&data, "FEmusic_library_landing");
        assert_eq!(p.chips.len(), 1);
        assert_eq!(p.chips[0].browse.browse_id, "FEmusic_liked_playlists");
        let sort = p.sort.unwrap();
        assert_eq!(sort.label, "Recently played");
        assert_eq!(sort.options.len(), 2);
        assert!(sort.options[1].selected && sort.options[0].continuation == "TOKENA");
    }

    #[test]
    fn suggestions_reply() {
        let data = json!({ "contents": [{ "searchSuggestionsSectionRenderer": { "contents": [
            { "searchSuggestionRenderer": { "suggestion": { "runs": [{ "text": "daft p", "bold": true }, { "text": "unk" }] },
                "navigationEndpoint": { "searchEndpoint": { "query": "daft punk" } } } }
        ] } }] });
        assert_eq!(suggestions(&data).queries, vec!["daft punk".to_string()]);
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_id("MPREb_Ixlnoi0aiBn"));
        assert!(valid_id("ggMPOg1uX1JOQWZFeDByc2Jm%3D"));
        assert!(!valid_id("x');alert(1);('"));
        assert!(!valid_id(""));
    }

    #[test]
    fn placeholder_continuations_end_the_list() {
        let v = json!({ "continuations": [{ "reloadContinuationData": { "continuation": "CONTENT_RELOAD_CONTINUATION_TOKEN_DEFAULT" } }] });
        assert_eq!(next_continuation(&v), None);
        let v = json!({ "continuations": [{ "nextContinuationData": { "continuation": "4qmFsgIdEg9GRW11c2lj" } }] });
        assert_eq!(next_continuation(&v).as_deref(), Some("4qmFsgIdEg9GRW11c2lj"));
    }

    #[test]
    fn recap_covers_from_gstatic_are_kept() {
        let t = json!({ "thumbnails": [
            { "url": "https://www.gstatic.com/music/listening_review/SUMMER_2026_226x226.png", "width": 226 },
            { "url": "https://www.gstatic.com/music/listening_review/SUMMER_2026_544x544.png", "width": 544 },
        ]});
        assert_eq!(thumbnail(&t, 400), "https://www.gstatic.com/music/listening_review/SUMMER_2026_544x544.png");
        let other = json!({ "thumbnails": [{ "url": "https://www.gstatic.com/other/x.png", "width": 60 }] });
        assert_eq!(thumbnail(&other, 400), "");
    }

    #[test]
    fn google_images_are_resized_and_others_dropped() {
        let t = json!({ "thumbnails": [
            { "url": "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", "width": 60 },
            { "url": "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj", "width": 120 },
        ]});
        assert_eq!(thumbnail(&t, 544), "https://lh3.googleusercontent.com/abc=w544-h544-l90-rj");
        let bad = json!({ "thumbnails": [{ "url": "https://example.com/a.jpg", "width": 60 }] });
        assert_eq!(thumbnail(&bad, 544), "");
    }

    #[test]
    fn playlist_shuffle_from_menu_or_playlist() {
        let page_with = |buttons: Value| json!({ "contents": { "twoColumnBrowseResultsRenderer": { "tabs": [{
            "tabRenderer": { "content": { "sectionListRenderer": { "contents": [{ "musicResponsiveHeaderRenderer": {
                "title": { "runs": [{ "text": "My list" }] }, "buttons": buttons } }] } } } }] } } });
        let menu = json!([
            { "musicPlayButtonRenderer": { "playNavigationEndpoint": { "watchEndpoint": { "videoId": "abcdefghijk", "playlistId": "PLx" } } } },
            { "menuRenderer": { "items": [
                { "menuNavigationItemRenderer": { "icon": { "iconType": "MIX" },
                    "navigationEndpoint": { "watchEndpoint": { "videoId": "abcdefghijk", "playlistId": "RDx" } } } },
                { "menuNavigationItemRenderer": { "icon": { "iconType": "MUSIC_SHUFFLE" },
                    "navigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "PLx", "params": "wAEB8gECKAE%3D" } } } }
            ] } }
        ]);
        let shuffle = page(&page_with(menu), "VLPLx").header.unwrap().shuffle.unwrap();
        assert_eq!((shuffle.video_id, shuffle.playlist_id.as_deref()), (None, Some("PLx")));
        // No menu item: the same playlist with the shuffle params.
        let plain = json!([{ "musicPlayButtonRenderer": { "playNavigationEndpoint": {
            "watchEndpoint": { "videoId": "abcdefghijk", "playlistId": "PLy" } } } }]);
        let shuffle = page(&page_with(plain), "VLPLy").header.unwrap().shuffle.unwrap();
        assert_eq!((shuffle.playlist_id.as_deref(), shuffle.params.as_deref()), (Some("PLy"), Some(SHUFFLE_PARAMS)));
    }

    #[test]
    fn album_card() {
        let card = json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [{ "text": "An Album" }] },
            "subtitle": { "runs": [
                { "text": "Album" }, { "text": " • " },
                { "text": "Someone", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCabc",
                    "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } } }
            ]},
            "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_x",
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } },
            "thumbnailOverlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                "playNavigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_x" } } } } } }
        }});
        let item = item(&card).unwrap();
        assert_eq!(item.kind, "album");
        assert_eq!(item.open.unwrap().browse_id, "MPREb_x");
        assert_eq!(item.play.unwrap().playlist_id.as_deref(), Some("OLAK5uy_x"));
        assert_eq!(item.subtitle[2].browse.as_ref().unwrap().kind, "artist");
    }

    #[test]
    fn home_page_with_chips_and_continuation() {
        let data = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
            "sectionListRenderer": {
                "header": { "chipCloudRenderer": { "chips": [{ "chipCloudChipRenderer": {
                    "text": { "runs": [{ "text": "Relax" }] },
                    "navigationEndpoint": { "browseEndpoint": { "browseId": "FEmusic_home", "params": "abc" } } } }] } },
                "contents": [{ "musicCarouselShelfRenderer": {
                    "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Mixes" }] } } },
                    "contents": [{ "musicTwoRowItemRenderer": {
                        "title": { "runs": [{ "text": "Mix" }] },
                        "navigationEndpoint": { "watchEndpoint": { "videoId": "abc123", "playlistId": "RDabc" } } } }]
                } }],
                "continuations": [{ "nextContinuationData": { "continuation": "Token1" } }]
            } } } }] } } });
        let page = page(&data, "FEmusic_home");
        assert!(page.header.is_none());
        assert_eq!(page.chips[0].text, "Relax");
        assert_eq!(page.shelves[0].title, "Mixes");
        assert_eq!(page.shelves[0].layout, "carousel");
        assert_eq!(page.shelves[0].items[0].play.as_ref().unwrap().video_id.as_deref(), Some("abc123"));
        assert_eq!(page.continuation.as_deref(), Some("Token1"));
    }

    #[test]
    fn play_endpoint() {
        let song = Play { video_id: Some("abc".into()), playlist_id: Some("PL1".into()), params: None };
        assert_eq!(song.endpoint(), json!({ "watchEndpoint": { "videoId": "abc", "playlistId": "PL1" } }));
        let list = Play { video_id: None, playlist_id: Some("PL1".into()), params: None };
        assert_eq!(list.endpoint(), json!({ "watchPlaylistEndpoint": { "playlistId": "PL1" } }));
    }

    #[test]
    fn speed_dial() {
        let lockup = |tap: Value, title: &str| json!({ "lockupViewModel": {
            "contentImage": { "thumbnailViewModel": {
                "image": { "sources": [
                    { "url": "https://yt3.googleusercontent.com/a=w60-h60-l90-rj", "width": 60 },
                    { "url": "https://yt3.googleusercontent.com/a=w544-h544-l90-rj", "width": 544 }
                ] },
                "overlays": [{ "thumbnailHoverOverlayViewModel": { "rendererContext": { "commandContext": { "onTap": {
                    "innertubeCommand": { "watchPlaylistEndpoint": { "playlistId": "PL1", "params": "wAEB" } }
                } } } } }]
            } },
            "metadata": { "lockupMetadataViewModel": { "title": { "content": title } } },
            "rendererContext": { "commandContext": { "onTap": { "innertubeCommand": tap } } }
        } });
        let data = json!({ "musicGridCarouselShelfViewModel": {
            "header": { "sectionHeaderViewModel": { "headline": { "content": "Speed dial" } } },
            "headerTrailingButton": { "buttonViewModel": { "title": "History",
                "onTap": { "innertubeCommand": { "browseEndpoint": { "browseId": "FEmusic_history" } } } } },
            "contents": [
                lockup(json!({ "browseEndpoint": { "browseId": "VLPL1" } }), "A playlist"),
                lockup(json!({ "watchEndpoint": { "videoId": "abcdefghijk",
                    "watchEndpointMusicSupportedConfigs": { "watchEndpointMusicConfig": { "musicVideoType": "MUSIC_VIDEO_TYPE_ATV" } } } }), "A song")
            ]
        } });
        let s = shelf(&data).unwrap();
        assert_eq!(s.title, "Speed dial");
        assert_eq!(s.layout, "speed-dial");
        assert_eq!(s.more_label, "History");
        assert_eq!(s.more.as_ref().unwrap().browse_id, "FEmusic_history");
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].kind, "playlist");
        assert_eq!(s.items[0].play.as_ref().unwrap().playlist_id.as_deref(), Some("PL1"));
        assert_eq!(s.items[0].thumbnail, "https://yt3.googleusercontent.com/a=w400-h400-l90-rj");
        assert_eq!(s.items[1].kind, "song");
        assert_eq!(s.items[1].play.as_ref().unwrap().video_id.as_deref(), Some("abcdefghijk"));
    }

    #[test]
    fn queue_from_the_engine() {
        let song = |id: &str, title: &str| json!({
            "videoId": id,
            "title": { "runs": [{ "text": title }] },
            "shortBylineText": { "runs": [{ "text": "Beat Saber",
                "navigationEndpoint": { "browseEndpoint": { "browseId": "UC0U-CJz8XTZDdFRpN1H8W5Q" } } }] },
            "longBylineText": { "runs": [{ "text": "Beat Saber" }, { "text": " • " }, { "text": "Album" }] },
            "lengthText": { "runs": [{ "text": "3:04" }] },
            "thumbnail": { "thumbnails": [{ "url": "https://yt3.googleusercontent.com/a=w60-h60-l90-rj", "width": 60 }] }
        });
        let data = json!({
            "header": { "title": { "runs": [{ "text": "Playing from" }] }, "subtitle": { "runs": [{ "text": "Flameblade Mix" }] } },
            "chips": [{ "text": { "runs": [{ "text": "All" }] }, "selected": true }, { "text": { "runs": [{ "text": "Discover" }] } }],
            "items": [
                { "data": song("G5Dhijrn0Uw", "Flameblade"), "selected": true, "automix": false },
                { "data": song("_K3LNlaGmY4", "Chronophobia"), "selected": false, "automix": true }
            ],
            "tabs": [
                { "title": "Up next" },
                { "title": "Related", "endpoint": { "browseEndpoint": { "browseId": "MPTRt_FNsYke6xt9X-1",
                    "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_TRACK_RELATED" } } } } }
            ]
        });
        let q = queue(&data);
        assert_eq!(q.title, "Playing from");
        assert_eq!(q.source, "Flameblade Mix");
        assert_eq!(q.chips.len(), 2);
        assert!(q.chips[0].selected);
        assert_eq!(q.items.len(), 2);
        assert_eq!(q.items[0].subtitle[0].text, "Beat Saber");
        assert_eq!(q.items[0].subtitle.len(), 1);
        assert_eq!(q.items[1].duration, "3:04");
        assert_eq!(q.items[1].index, "1");
        assert_eq!(q.current, Some(0));
        assert_eq!(q.automix_from, Some(1));
        assert_eq!(q.related.unwrap().browse_id, "MPTRt_FNsYke6xt9X-1");
        assert!(q.lyrics.is_none());
    }

    #[test]
    fn account_menu() {
        let data = json!({ "actions": [{ "openPopupAction": { "popup": { "multiPageMenuRenderer": { "header": {
            "activeAccountHeaderRenderer": {
                "accountName": { "runs": [{ "text": "Some Name" }] },
                "channelHandle": { "runs": [{ "text": "@handle" }] },
                "accountPhoto": { "thumbnails": [
                    { "url": "https://yt3.ggpht.com/abc=s48-c-k", "width": 48 },
                    { "url": "https://yt3.ggpht.com/abc=s88-c-k", "width": 88 }
                ] }
            }
        } } } } }] });
        let me = account(&data).unwrap();
        assert_eq!(me.name, "Some Name");
        assert_eq!(me.handle, "@handle");
        assert!(me.photo.starts_with("https://yt3.ggpht.com/abc"));
        assert!(account(&json!({})).is_err());
    }

    #[test]
    fn account_switcher_list() {
        let item = |name: &str, selected: bool, link: &str, brand: bool| {
            let mut tokens = vec![json!({ "accountSigninToken": { "signinUrl": link } })];
            if brand {
                tokens.push(json!({ "pageIdToken": { "pageId": "123" } }));
            }
            json!({ "accountItem": {
                "accountName": { "simpleText": name },
                "channelHandle": { "simpleText": format!("@{name}") },
                "isSelected": selected,
                "serviceEndpoint": { "selectActiveIdentityEndpoint": { "supportedTokens": tokens } }
            } })
        };
        let data = json!({ "data": { "contents": [
            item("main", true, "/signin?action_handle_signin=true&authuser=0&next=%2F", false),
            item("brand", false, "/signin?action_handle_signin=true&authuser=0&pageid=123&next=%2F", true),
            item("unclear", false, "/signin?action_handle_signin=true&authuser=0", true)
        ] } });
        let all = identities(&data);
        let ids: Vec<_> = all.iter().map(|i| (i.name.as_str(), i.authuser.as_str(), i.page_id.as_str())).collect();
        assert_eq!(ids, [("main", "0", ""), ("brand", "0", "123")]);
        assert_eq!(all[1].handle, "@brand");

        let others = |authuser: &str, page_id: &str| -> Vec<String> {
            other_identities(all.clone(), authuser, page_id).into_iter().map(|i| i.name).collect()
        };
        assert_eq!(others("0", ""), ["brand"]);
        assert_eq!(others("0", "123"), ["main"]);
        // Not in the list: the one YouTube marks is left out.
        assert_eq!(others("0", "999"), ["brand"]);
        assert!(identities(&json!({})).is_empty());
    }

    #[test]
    fn a_page_id_can_come_from_the_tokens() {
        let entry = |tokens: Value| json!({
            "accountName": { "simpleText": "x" },
            "serviceEndpoint": { "selectActiveIdentityEndpoint": { "supportedTokens": tokens } }
        });
        let page = |tokens: Value| identity(&entry(tokens)).map(|i| i.page_id);
        let link = json!({ "accountSigninToken": { "signinUrl": "/signin?authuser=0" } });
        let sync = |id: &str| json!({ "datasyncIdToken": { "datasyncIdToken": id } });
        assert_eq!(page(json!([link, { "pageIdToken": { "pageId": "123" } }])).unwrap(), "123");
        assert_eq!(page(json!([link, sync("123||456")])).unwrap(), "123");
        assert_eq!(page(json!([link, sync("456||")])).unwrap(), "");
        assert!(page(json!([link, { "pageIdToken": {} }])).is_err());
        assert!(page(json!([])).is_err());
    }
}
