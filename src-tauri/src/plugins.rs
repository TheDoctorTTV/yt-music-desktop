//! Plugins: folders in `<config folder>/plugins/`, each with a plugin.json
//! and a style.css (for the UI), a page.js (for the engine's YouTube Music
//! page) or both. See "Plugins" in wiki/How-it-works.md.
//!
//! A page.js can do anything the signed-in user can on YouTube Music, so it
//! only runs once the user has said yes to a warning.
//!
//! Everything in them is untrusted text: names are drawn as text by the UI,
//! and what the CSS may load is limited by the policy in ui/index.html.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::settings::Store;

/// The plugin.json format this version understands ("api").
const API: u32 = 1;
const MAX_MANIFEST: u64 = 16 * 1024;
const MAX_CSS: u64 = 512 * 1024;
const MAX_SCRIPT: u64 = 1024 * 1024;

const PLUGINS_JS: &str = include_str!("../js/plugins.js");

/// plugin.json. Unknown keys are ignored.
#[derive(Deserialize)]
struct Manifest {
    api: u32,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
}

/// One plugin, as the Plugins page shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plugin {
    /// The folder's name.
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Switched on by the user (also true in safe mode, where it isn't used).
    /// With a page.js, only once that was allowed too.
    pub enabled: bool,
    /// It has a page.js: the UI warns before switching it on.
    pub page: bool,
    /// Its page script changed since the app started: a restart applies it.
    pub restart: bool,
    /// Why it can't be used; empty when it's fine.
    pub error: String,
    /// The style.css to use now: only for a working plugin that's on, and
    /// never in safe mode.
    pub css: Option<String>,
    /// The page.js to use, by the same rules.
    #[serde(skip)]
    script: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginList {
    pub safe_mode: bool,
    pub plugins: Vec<Plugin>,
}

pub struct Plugins {
    dir: PathBuf,
    safe_mode: bool,
    /// The last lines logged: the folder is read often, but only changes are
    /// worth a line.
    logged: Mutex<Vec<String>>,
    /// The page scripts this run started with: ID and source.
    running: Mutex<Vec<(String, String)>>,
}

impl Plugins {
    pub fn new(config_dir: &Path, safe_mode: bool) -> Self {
        Self { dir: config_dir.join("plugins"), safe_mode, logged: Mutex::new(Vec::new()), running: Mutex::new(Vec::new()) }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads the plugins folder.
    pub fn list(&self, store: &Store) -> PluginList {
        self.forget_deleted(store);
        let settings = store.get();
        let mut plugins = scan(&self.dir, &settings.plugins, &settings.page_scripts, self.safe_mode);
        let running = self.running.lock().unwrap();
        for plugin in &mut plugins {
            let started = running.iter().find(|(id, _)| *id == plugin.id).map(|(_, script)| script);
            plugin.restart = started != plugin.script.as_ref();
        }
        drop(running);
        self.log(&plugins);
        PluginList { safe_mode: self.safe_mode, plugins }
    }

    /// Switches a plugin on or off in the settings.
    pub fn switch(&self, store: &Store, id: &str, on: bool, allow_script: bool) -> Result<(), String> {
        let mut settings = store.get();
        settings.plugins.retain(|p| p != id);
        settings.page_scripts.retain(|p| p != id);
        if on {
            let plugins = scan(&self.dir, &[], &[], self.safe_mode);
            let plugin = plugins.iter().find(|p| p.id == id && p.error.is_empty()).ok_or("No working plugin with that name")?;
            if plugin.page {
                if !allow_script {
                    return Err("Its page script has to be allowed first".into());
                }
                settings.page_scripts.push(id.into());
            }
            settings.plugins.push(id.into());
        }
        store.set(settings).map(|_| ())
    }

    /// A deleted plugin is off if it ever comes back: another one with the
    /// same folder name mustn't run without being asked about.
    fn forget_deleted(&self, store: &Store) {
        let before = store.get();
        let mut settings = before.clone();
        settings.plugins.retain(|id| self.dir.join(id).is_dir());
        settings.page_scripts.retain(|id| self.dir.join(id).is_dir());
        if settings != before {
            if let Err(e) = store.set(settings) {
                crate::warn!("Plugins: couldn't save that some were deleted: {e}");
            }
        }
    }

    /// The scripts to add to the engine window, in order: js/plugins.js, then
    /// each plugin's own. Called once, at startup.
    pub fn start_page_scripts(&self, plugins: &[Plugin]) -> Vec<String> {
        let scripts: Vec<(String, String)> =
            plugins.iter().filter_map(|p| p.script.clone().map(|script| (p.id.clone(), script))).collect();
        *self.running.lock().unwrap() = scripts.clone();
        page_scripts(&scripts)
    }

    fn log(&self, plugins: &[Plugin]) {
        let on: Vec<String> = plugins
            .iter()
            .filter(|p| p.css.is_some() || p.script.is_some())
            .map(|p| {
                let kind = match (&p.css, &p.script) {
                    (Some(_), Some(_)) => "CSS and page script",
                    (None, Some(_)) => "page script",
                    _ => "CSS",
                };
                format!("{} {} ({kind})", p.id, p.version).replace("  ", " ")
            })
            .collect();
        let mut lines = vec![format!(
            "Plugins: {} found, on: {}{}",
            plugins.len(),
            if on.is_empty() { "none".into() } else { on.join(", ") },
            if self.safe_mode { " (safe mode)" } else { "" }
        )];
        lines.extend(plugins.iter().filter(|p| !p.error.is_empty()).map(|p| format!("Plugin {}: {}", p.id, p.error)));
        let mut logged = self.logged.lock().unwrap();
        if *logged != lines {
            crate::note!("{}", lines[0]);
            for line in &lines[1..] {
                crate::warn!("{line}");
            }
            *logged = lines;
        }
    }
}

/// The script that hands the CSS to the page before it's parsed (index.html's
/// <head> adds it). JSON is also valid JavaScript, so nothing in a plugin can
/// end the string early.
pub fn css_script(plugins: &[Plugin]) -> String {
    let css: Vec<_> = plugins.iter().filter_map(|p| p.css.as_ref().map(|css| (&p.id, css))).collect();
    format!("window.__PLUGIN_CSS__ = {};", serde_json::to_string(&css).unwrap_or_else(|_| "[]".into()))
}

/// Each plugin's script is separate, so a syntax error in one can't stop the
/// others. The check comes first and outside the function: the engine also
/// opens Google's sign-out page, where no plugin may run, and stopping there
/// doesn't depend on what the plugin's code looks like.
fn page_scripts(scripts: &[(String, String)]) -> Vec<String> {
    if scripts.is_empty() {
        return Vec::new();
    }
    let ids: Vec<&String> = scripts.iter().map(|(id, _)| id).collect();
    let mut all = vec![PLUGINS_JS.replace("EXPECTED)", &format!("{})", serde_json::json!(ids)))];
    all.extend(scripts.iter().map(|(id, source)| {
        format!(
            "if (window !== window.top || location.protocol !== 'https:' || location.hostname !== 'music.youtube.com') \
             throw 'Plugins only run on music.youtube.com';\n\
             __ytmdPlugins.run({}, function (log) {{\n{source}\n}});",
            serde_json::json!(id)
        )
    }));
    all
}

/// A note from js/plugins.js, for the log.
pub fn log_note(id: &str, kind: &str, text: &str) {
    let (id, text) = (clean(id, 60), clean(text, 500));
    match kind {
        "started" => crate::note!("Plugin {id}: page script started"),
        "error" => crate::warn!("Plugin {id}: page script error: {text}"),
        _ => crate::note!("Plugin {id}: {text}"),
    }
}

/// Every folder in `dir`, by name. No folder, no plugins.
fn scan(dir: &Path, enabled: &[String], allowed: &[String], safe_mode: bool) -> Vec<Plugin> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut plugins: Vec<Plugin> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| !id.starts_with('.'))
        .map(|id| {
            let (on, allowed) = (enabled.contains(&id), allowed.contains(&id));
            read_plugin(&dir.join(&id), id, on, allowed, safe_mode)
        })
        .collect();
    // Also the order the CSS is applied in: always the same.
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    plugins
}

fn read_plugin(dir: &Path, id: String, enabled: bool, allowed: bool, safe_mode: bool) -> Plugin {
    let mut plugin = Plugin {
        name: id.clone(),
        id,
        version: String::new(),
        author: String::new(),
        description: String::new(),
        page: dir.join("page.js").exists(),
        restart: false,
        enabled,
        error: String::new(),
        css: None,
        script: None,
    };
    // A page.js that was added later (an update, say) switches the plugin off
    // until it's allowed.
    plugin.enabled = enabled && (allowed || !plugin.page);
    let manifest = match read_text(&dir.join("plugin.json"), MAX_MANIFEST)
        .and_then(|text| serde_json::from_str::<Manifest>(&text).map_err(|e| format!("plugin.json: {e}")))
    {
        Ok(manifest) => manifest,
        Err(e) => {
            plugin.error = e;
            return plugin;
        }
    };
    let name = clean(&manifest.name, 60);
    if !name.is_empty() {
        plugin.name = name;
    }
    plugin.version = clean(&manifest.version, 30);
    plugin.author = clean(&manifest.author, 60);
    plugin.description = clean(&manifest.description, 300);
    if manifest.api != API {
        plugin.error = format!("plugin.json: \"api\" is {}, this version of the app needs {API}", manifest.api);
        return plugin;
    }
    let has_css = dir.join("style.css").exists();
    if !has_css && !plugin.page {
        plugin.error = "it needs a style.css or a page.js".into();
        return plugin;
    }
    let read = |has: bool, name: &str, max: u64| if has { read_text(&dir.join(name), max).map(Some) } else { Ok(None) };
    match (read(has_css, "style.css", MAX_CSS), read(plugin.page, "page.js", MAX_SCRIPT)) {
        (Ok(css), Ok(script)) if plugin.enabled && !safe_mode => {
            plugin.css = css;
            plugin.script = script;
        }
        (Err(e), _) | (_, Err(e)) => plugin.error = e,
        _ => {}
    }
    plugin
}

/// A small text file, or why not, with its name.
fn read_text(path: &Path, max: u64) -> Result<String, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Checked first: opening something that isn't a file (a pipe) could wait forever.
    if !path.is_file() {
        return Err(format!("{name} is missing"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() as u64 > max {
        return Err(format!("{name} is larger than {} KB", max / 1024));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{name} isn't UTF-8 text"))?;
    // Some Windows editors start the file with this mark; JSON doesn't allow it.
    Ok(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text))
}

/// One line, at most `max` characters.
fn clean(text: &str, max: usize) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugins folder that's deleted when the test ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ytmd-plugins-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn add(&self, id: &str, manifest: &str, css: Option<&str>) {
            let dir = self.0.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("plugin.json"), manifest).unwrap();
            if let Some(css) = css {
                std::fs::write(dir.join("style.css"), css).unwrap();
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const GOOD: &str = r#"{ "api": 1, "name": "Good", "version": "1.0.0", "extra": true }"#;

    #[test]
    fn only_enabled_plugins_give_css() {
        let folder = Folder::new("enabled");
        folder.add("b", GOOD, Some("b{}"));
        folder.add("a", GOOD, Some("a{}"));
        folder.add(".hidden", GOOD, Some("c{}"));
        let on = vec!["b".to_string(), "gone".to_string()];
        let found = scan(&folder.0, &on, &[], false);
        assert_eq!(found.iter().map(|p| (p.id.as_str(), p.enabled)).collect::<Vec<_>>(), [("a", false), ("b", true)]);
        assert_eq!(found[0].css, None);
        assert_eq!(found[1].css.as_deref(), Some("b{}"));
        // Safe mode: still listed as on, but not used.
        let safe = scan(&folder.0, &on, &[], true);
        assert!(safe[1].enabled && safe.iter().all(|p| p.css.is_none()));
        assert!(scan(&folder.0.join("missing"), &on, &[], false).is_empty());
    }

    #[test]
    fn broken_plugins_say_why() {
        let folder = Folder::new("broken");
        folder.add("api", r#"{ "api": 9, "name": "New" }"#, Some("x{}"));
        folder.add("big", GOOD, Some(&"a".repeat(MAX_CSS as usize + 1)));
        folder.add("bom", &format!("\u{feff}{GOOD}"), Some("x{}"));
        folder.add("json", "{ nope", Some("x{}"));
        folder.add("nocss", GOOD, None);
        std::fs::create_dir_all(folder.0.join("nothing")).unwrap();
        let on: Vec<String> = ["api", "big", "bom", "json", "nocss", "nothing"].map(String::from).to_vec();
        let found = scan(&folder.0, &on, &[], false);
        let error = |id: &str| found.iter().find(|p| p.id == id).unwrap().error.clone();
        assert!(error("api").contains("\"api\" is 9"));
        assert!(error("big").contains("larger than 512 KB"));
        assert_eq!(error("bom"), "");
        assert!(error("json").starts_with("plugin.json: "));
        assert_eq!(error("nocss"), "it needs a style.css or a page.js");
        assert_eq!(error("nothing"), "plugin.json is missing");
        assert_eq!(found.iter().filter(|p| p.css.is_some()).count(), 1);
    }

    #[test]
    fn css_cant_leave_its_string() {
        let folder = Folder::new("script");
        folder.add("a", GOOD, Some("a::before { content: \"\\\"]; alert(1)\" }\n</style>"));
        let script = css_script(&scan(&folder.0, &["a".to_string()], &[], false));
        let json = script.strip_prefix("window.__PLUGIN_CSS__ = ").and_then(|s| s.strip_suffix(';')).unwrap();
        let back: Vec<(String, String)> = serde_json::from_str(json).unwrap();
        assert_eq!(back[0].1, "a::before { content: \"\\\"]; alert(1)\" }\n</style>");
        assert_eq!(css_script(&[]), "window.__PLUGIN_CSS__ = [];");
    }
    #[test]
    fn page_scripts_need_a_yes() {
        let folder = Folder::new("page");
        folder.add("a", GOOD, Some("a{}"));
        std::fs::write(folder.0.join("a/page.js"), "log('hi') // end").unwrap();
        let on = vec!["a".to_string()];
        // On before it had a page.js: off until that's allowed.
        let found = scan(&folder.0, &on, &[], false);
        assert!(found[0].page && !found[0].enabled && found[0].css.is_none() && found[0].script.is_none());
        let found = scan(&folder.0, &on, &on, false);
        assert!(found[0].enabled && found[0].css.is_some() && found[0].script.is_some());
        assert!(scan(&folder.0, &on, &on, true)[0].script.is_none());
        // js/plugins.js, then the plugin's, closed even after a last-line comment.
        let scripts = page_scripts(&[("a".into(), found[0].script.clone().unwrap())]);
        assert_eq!(scripts.len(), 2);
        assert!(scripts[0].contains("for (const id of [\"a\"])"));
        assert!(scripts[1].starts_with("if (window !== window.top") && scripts[1].ends_with("// end\n});"));
        assert!(page_scripts(&[]).is_empty());
    }
}
