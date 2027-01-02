//! YouTube Music's own settings, for the YouTube Music card in Settings.
//! They're saved on the account, not in the app.
//!
//!   account/get_setting ─► every setting: its texts, its state and a
//!                          ready-made command for each thing it can be set to
//!   save ─► load again ─► find the setting's command ─► send it ─► load again
//!
//! Only the settings in SHOWN reach the UI. The commands stay here: they hold
//! tokens for the account, and the UI only names a setting and a value.

use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::AppHandle;

use crate::api::{answered_signed_in, Api};
use crate::music::text;

/// The two buttons have no ID of their own (see `action_id`).
const CLEAR_WATCH: &str = "CLEAR_WATCH_HISTORY";
const CLEAR_SEARCH: &str = "CLEAR_SEARCH_HISTORY";

/// What the card shows, in this order. Anything else is left out, so nothing
/// unexpected appears when YouTube adds a setting.
const SHOWN: [&str; 8] = [
    "MUSIC_WEB_AUDIO_QUALITY",
    "MUSIC_DYNAMIC_QUEUE",
    "ENABLE_CROSS_DEVICE_QUEUE_RESTORATION_ON_SHARED_DEVICE",
    "MUSIC_SHOW_YT_LIKES",
    "PRIVACY_PAUSE_WATCH_HISTORY",
    "PRIVACY_PAUSE_SEARCH_HISTORY",
    CLEAR_WATCH,
    CLEAR_SEARCH,
];

/// One setting, as the card draws it. All texts are YouTube's own.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Setting {
    pub id: &'static str,
    /// "switch" (values "on" and "off"), "choice" or "button" (value "run").
    pub kind: &'static str,
    pub title: String,
    /// What it does, a switch's tooltip. Empty if YouTube doesn't say.
    pub text: String,
    /// What it's set to now; empty for a button.
    pub value: String,
    pub options: Vec<Choice>,
}

/// Something a setting can be set to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
    pub text: String,
    /// YouTube asks before this one.
    pub confirm: Option<Confirm>,
}

/// YouTube's "Are you sure?". The text has the account's name and email
/// address: never log it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Confirm {
    pub title: String,
    pub text: String,
    pub yes: String,
    pub no: String,
}

struct Found {
    setting: Setting,
    /// The command behind each of `setting.options`.
    commands: Vec<Value>,
}

pub async fn load(app: &AppHandle, api: &Api) -> Result<Vec<Setting>, String> {
    Ok(fetch(app, api).await?.into_iter().map(|f| f.setting).collect())
}

/// Changes one setting and answers with all of them as YouTube has them then.
pub async fn save(app: &AppHandle, api: &Api, id: &str, value: &str) -> Result<Vec<Setting>, String> {
    let found = fetch(app, api).await?;
    let (id, command) = command(&found, id, value).ok_or("YouTube Music doesn't offer that setting")?;
    let (endpoint, body) = request(command).ok_or("YouTube Music saves that setting in a way this app doesn't know")?;
    let answer = api.call(endpoint, body).await?;
    if refused(&answer) {
        return Err("YouTube Music didn't accept the change".into());
    }
    crate::note!("YouTube Music setting {id}: {value} sent");
    // It can take YouTube a moment to answer with the new value.
    for wait in [0, 600, 1500] {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let now = load(app, api).await?;
        if now.iter().any(|s| s.id == id && (s.kind == "button" || s.value == value)) {
            return Ok(now);
        }
    }
    crate::warn!("YouTube Music setting {id}: still not {value} after sending it");
    Err("YouTube Music still has the old setting".into())
}

async fn fetch(app: &AppHandle, api: &Api) -> Result<Vec<Found>, String> {
    let data = api.call("account/get_setting", json!({})).await?;
    crate::diag::save_reply(app, "settings", &data);
    // Signed out there's a history too, the browser's own: not this one.
    if answered_signed_in(&data) == Some(false) {
        return Err("YouTube Music answered as if signed out".into());
    }
    let found = parse(&data);
    let missing: Vec<&str> = SHOWN.into_iter().filter(|id| !found.iter().any(|f| f.setting.id == *id)).collect();
    crate::debug!("YouTube Music settings: {} loaded, not in the reply: {missing:?}", found.len());
    Ok(found)
}

fn command<'a>(found: &'a [Found], id: &str, value: &str) -> Option<(&'static str, &'a Value)> {
    let f = found.iter().find(|f| f.setting.id == id)?;
    let at = f.setting.options.iter().position(|o| o.value == value)?;
    Some((f.setting.id, &f.commands[at]))
}

/// The settings in SHOWN that are in the reply, in SHOWN's order.
fn parse(data: &Value) -> Vec<Found> {
    let mut found = Vec::new();
    let categories = data.get("items").and_then(Value::as_array).into_iter().flatten();
    for category in categories {
        let items = category.pointer("/settingCategoryCollectionRenderer/items").and_then(Value::as_array);
        let items = items.map(Vec::as_slice).unwrap_or_default();
        for (i, item) in items.iter().enumerate() {
            found.extend(
                item.get("settingBooleanRenderer")
                    .and_then(switch)
                    .or_else(|| item.get("settingSingleOptionMenuRenderer").and_then(choice))
                    .or_else(|| button(item.get("settingActionRenderer")?, action_id(items.get(i + 1)?)?)),
            );
        }
    }
    found.sort_by_key(|f| SHOWN.iter().position(|id| *id == f.setting.id));
    found
}

/// The ID, if it's one the card shows.
fn shown(r: &Value) -> Option<&'static str> {
    let id = r.get("itemId")?.as_str()?;
    SHOWN.into_iter().find(|s| *s == id)
}

/// A "Clear … history" button is told apart by the switch after it, as its
/// title depends on the language.
fn action_id(next: &Value) -> Option<&'static str> {
    match next.pointer("/settingBooleanRenderer/itemId")?.as_str()? {
        "PRIVACY_PAUSE_WATCH_HISTORY" => Some(CLEAR_WATCH),
        "PRIVACY_PAUSE_SEARCH_HISTORY" => Some(CLEAR_SEARCH),
        _ => None,
    }
}

fn found(id: &'static str, kind: &'static str, r: &Value, value: String, options: Vec<(Choice, Value)>) -> Option<Found> {
    // One this app can't save would be a control that does nothing.
    if options.is_empty() || options.iter().any(|(_, command)| request(command).is_none()) {
        return None;
    }
    let part = |key: &str| r.get(key).map(text).unwrap_or_default();
    let (options, commands) = options.into_iter().unzip();
    Some(Found { setting: Setting { id, kind, title: part("title"), text: part("summary"), value, options }, commands })
}

fn switch(r: &Value) -> Option<Found> {
    // Without "enabled" there's no knowing what it's set to.
    let value = if r.get("enabled")?.as_bool()? { "on" } else { "off" };
    let option = |value: &str, command: &str, dialog: &str| {
        let choice = Choice { value: value.into(), name: String::new(), text: String::new(), confirm: r.get(dialog).and_then(confirm) };
        Some((choice, r.get(command)?.clone()))
    };
    let options = vec![
        option("on", "enableServiceEndpoint", "confirmEnableDialog")?,
        option("off", "disableServiceEndpoint", "confirmDisableDialog")?,
    ];
    found(shown(r)?, "switch", r, value.into(), options)
}

fn choice(r: &Value) -> Option<Found> {
    let mut value = String::new();
    let mut options = Vec::new();
    for item in r.get("items")?.as_array()? {
        let item = item.get("settingMenuItemRenderer")?;
        let this = item.get("value")?.as_str()?.to_string();
        if item.get("selected").and_then(Value::as_bool) == Some(true) {
            value = this.clone();
        }
        // Names are plain strings here.
        let part = |key: &str| item.get(key).map(|v| v.as_str().map(String::from).unwrap_or_else(|| text(v))).unwrap_or_default();
        let choice = Choice { value: this, name: part("name"), text: part("description"), confirm: None };
        options.push((choice, item.get("updateServiceEndpoint")?.clone()));
    }
    found(shown(r)?, "choice", r, value, options)
}

/// Clearing can't be undone: without YouTube's question it isn't shown.
fn button(r: &Value, id: &'static str) -> Option<Found> {
    let confirm = Some(r.get("confirmDialog").and_then(confirm)?);
    let choice = Choice { value: "run".into(), name: String::new(), text: String::new(), confirm };
    found(id, "button", r, String::new(), vec![(choice, r.get("serviceEndpoint")?.clone())])
}

fn confirm(dialog: &Value) -> Option<Confirm> {
    let r = dialog.get("confirmDialogRenderer")?;
    let label = |key: &str| r.pointer(&format!("/{key}/buttonRenderer/text")).map(text).filter(|t| !t.is_empty());
    let messages = r.get("dialogMessages")?.as_array()?;
    Some(Confirm {
        title: r.get("title").map(text).unwrap_or_default(),
        text: messages.iter().map(text).collect::<Vec<_>>().join("\n\n"),
        yes: label("confirmButton")?,
        no: label("cancelButton").unwrap_or_else(|| "Cancel".into()),
    })
}

/// The request YouTube Music's page makes for a command: the endpoint and the
/// body. None for a kind this app doesn't know.
fn request(command: &Value) -> Option<(&'static str, Value)> {
    if let Some(set) = command.get("setSettingEndpoint") {
        let id = set.get("settingItemId")?.as_str()?;
        let (kind, value) = ["stringValue", "intValue", "boolValue"].into_iter().find_map(|k| Some((k, set.get(k)?)))?;
        return Some(("account/set_setting", json!({ "settingItemId": id, "newValue": { kind: value } })));
    }
    let token = command.pointer("/feedbackEndpoint/feedbackToken")?.as_str()?;
    Some(("feedback", json!({ "feedbackTokens": [token] })))
}

/// `feedback` answers whether each token was taken.
fn refused(answer: &Value) -> bool {
    answer
        .get("feedbackResponses")
        .and_then(Value::as_array)
        .is_some_and(|all| all.iter().any(|r| r.get("isProcessed").and_then(Value::as_bool) == Some(false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(title: &str) -> Value {
        let button = |t: &str| json!({ "buttonRenderer": { "text": { "runs": [{ "text": t }] } } });
        json!({ "confirmDialogRenderer": {
            "title": { "runs": [{ "text": title }] },
            "dialogMessages": [{ "runs": [{ "text": "One" }] }, { "runs": [{ "text": "Two" }] }],
            "confirmButton": button("Yes"), "cancelButton": button("No")
        } })
    }

    fn feedback(token: &str) -> Value {
        json!({ "feedbackEndpoint": { "feedbackToken": token } })
    }

    fn set(id: &str, kind: &str, value: Value) -> Value {
        json!({ "setSettingEndpoint": { "settingItemId": id, kind: value } })
    }

    /// The shape of a signed-in reply, December 2026.
    fn reply() -> Value {
        let clear = |title: &str, token: &str| {
            json!({ "settingActionRenderer": {
                "title": { "runs": [{ "text": title }] }, "serviceEndpoint": feedback(token), "confirmDialog": dialog(title)
            } })
        };
        let pause = |id: &str| {
            json!({ "settingBooleanRenderer": {
                "itemId": id, "enabled": false, "title": { "runs": [{ "text": "Pause" }] },
                "enableServiceEndpoint": feedback("pause"), "disableServiceEndpoint": feedback("resume"),
                "confirmEnableDialog": dialog("Pause?")
            } })
        };
        let switch = |id: &str, number: &str| {
            json!({ "settingBooleanRenderer": {
                "itemId": id, "enabled": true, "title": { "runs": [{ "text": id }] }, "summary": { "runs": [{ "text": "About it" }] },
                "enableServiceEndpoint": set(number, "boolValue", json!(true)),
                "disableServiceEndpoint": set(number, "boolValue", json!(false))
            } })
        };
        let quality = |name: &str, value: &str, selected: bool| {
            json!({ "settingMenuItemRenderer": {
                "name": name, "value": value, "selected": selected, "updateServiceEndpoint": set("304", "intValue", json!(value))
            } })
        };
        let category = |items: Value| json!({ "settingCategoryCollectionRenderer": { "items": items } });
        json!({ "items": [
            category(json!([switch("MUSIC_SHOW_YT_LIKES", "371"), switch("SOMETHING_NEW", "999")])),
            category(json!([
                { "settingSingleOptionMenuRenderer": {
                    "itemId": "MUSIC_WEB_AUDIO_QUALITY", "title": { "runs": [{ "text": "Audio quality" }] },
                    "items": [quality("Normal", "2", false), quality("High", "3", true)]
                } },
                switch("MUSIC_DYNAMIC_QUEUE", "414")
            ])),
            category(json!([
                clear("Clear watch", "w"), pause("PRIVACY_PAUSE_WATCH_HISTORY"),
                clear("Clear search", "s"), pause("PRIVACY_PAUSE_SEARCH_HISTORY"),
                clear("Clear something else", "x")
            ]))
        ] })
    }

    #[test]
    fn shows_only_known_settings_in_order() {
        let found = parse(&reply());
        let ids: Vec<_> = found.iter().map(|f| (f.setting.id, f.setting.kind, f.setting.value.as_str())).collect();
        assert_eq!(
            ids,
            [
                ("MUSIC_WEB_AUDIO_QUALITY", "choice", "3"),
                ("MUSIC_DYNAMIC_QUEUE", "switch", "on"),
                ("MUSIC_SHOW_YT_LIKES", "switch", "on"),
                ("PRIVACY_PAUSE_WATCH_HISTORY", "switch", "off"),
                ("PRIVACY_PAUSE_SEARCH_HISTORY", "switch", "off"),
                (CLEAR_WATCH, "button", ""),
                (CLEAR_SEARCH, "button", ""),
            ]
        );
        assert_eq!((found[1].setting.text.as_str(), found[3].setting.text.as_str()), ("About it", ""));
        assert_eq!(found[5].setting.title, "Clear watch");
        let confirm = found[5].setting.options[0].confirm.clone().unwrap();
        assert_eq!((confirm.text.as_str(), confirm.yes.as_str()), ("One\n\nTwo", "Yes"));
        assert!(parse(&json!({})).is_empty());
    }

    #[test]
    fn sends_what_the_page_would() {
        let found = parse(&reply());
        let sent = |id, value| command(&found, id, value).and_then(|(_, c)| request(c));
        assert_eq!(
            sent("MUSIC_DYNAMIC_QUEUE", "off"),
            Some(("account/set_setting", json!({ "settingItemId": "414", "newValue": { "boolValue": false } })))
        );
        assert_eq!(
            sent("MUSIC_WEB_AUDIO_QUALITY", "2"),
            Some(("account/set_setting", json!({ "settingItemId": "304", "newValue": { "intValue": "2" } })))
        );
        assert_eq!(sent("PRIVACY_PAUSE_WATCH_HISTORY", "on"), Some(("feedback", json!({ "feedbackTokens": ["pause"] }))));
        assert_eq!(sent(CLEAR_SEARCH, "run"), Some(("feedback", json!({ "feedbackTokens": ["s"] }))));
        assert_eq!(sent("SOMETHING_NEW", "on"), None);
        assert_eq!(sent("MUSIC_DYNAMIC_QUEUE", "maybe"), None);
    }

    #[test]
    fn leaves_out_what_it_cant_be_sure_of() {
        let mut data = reply();
        // No state, an unknown way to save, and clearing without a question.
        data["items"][1]["settingCategoryCollectionRenderer"]["items"][1]["settingBooleanRenderer"]
            .as_object_mut().unwrap().remove("enabled");
        data["items"][0]["settingCategoryCollectionRenderer"]["items"][0]["settingBooleanRenderer"]["enableServiceEndpoint"] =
            json!({ "newEndpoint": {} });
        data["items"][2]["settingCategoryCollectionRenderer"]["items"][0]["settingActionRenderer"]
            .as_object_mut().unwrap().remove("confirmDialog");
        let ids: Vec<_> = parse(&data).iter().map(|f| f.setting.id).collect();
        assert_eq!(ids, ["MUSIC_WEB_AUDIO_QUALITY", "PRIVACY_PAUSE_WATCH_HISTORY", "PRIVACY_PAUSE_SEARCH_HISTORY", CLEAR_SEARCH]);
        assert!(refused(&json!({ "feedbackResponses": [{ "isProcessed": false }] })));
        assert!(!refused(&json!({ "feedbackResponses": [{ "isProcessed": true }] })));
    }
}
