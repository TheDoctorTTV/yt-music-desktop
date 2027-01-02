//! Linux: which repository the package manager updates the app from, normal
//! releases ("stable") or pre-releases ("beta").
//!
//! The repository file that add-repo.sh wrote is the only record of it, so
//! the setting can't disagree with what the system does. Everyone can read
//! that file; changing it needs root, so `set` starts a small helper
//! (packaging/linux/set-channel) with pkexec, which asks for the password.
//! Nothing is installed or updated here: the next system update does that.

use std::path::Path;
use std::process::{Command, Stdio};

use serde::Serialize;

const HELPER: &str = "/usr/lib/yt-music-desktop/set-channel";
const ADD_REPO: &str = "curl -fsSL https://thedoctorttv.github.io/yt-music-desktop/add-repo.sh | sudo bash";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Manager {
    Apt,
    Dnf,
    Pacman,
}

impl Manager {
    const ALL: [Manager; 3] = [Manager::Apt, Manager::Dnf, Manager::Pacman];

    /// The repository file, as add-repo.sh names it.
    fn file(self) -> &'static str {
        match self {
            Manager::Apt => "/etc/apt/sources.list.d/ytmdesktop.sources",
            Manager::Dnf => "/etc/yum.repos.d/ytmdesktop.repo",
            Manager::Pacman => "/etc/pacman.d/ytmdesktop.conf",
        }
    }

    /// Never downgrades. pacman: a full update, because updating one package
    /// after refreshing the list is a partial upgrade, and naming the app
    /// would install the repository's version even if it's older.
    fn update_command(self) -> &'static str {
        match self {
            Manager::Apt => "sudo apt update && sudo apt install yt-music-desktop",
            Manager::Dnf => "sudo dnf upgrade --refresh yt-music-desktop",
            Manager::Pacman => "sudo pacman -Syu",
        }
    }

    /// Whether the repository file is set to pre-releases; None if it isn't
    /// as add-repo.sh wrote it.
    fn prerelease(self, text: &str) -> Option<bool> {
        text.lines().map(str::trim).find_map(|line| {
            let channel = match self {
                Manager::Apt => line.strip_prefix("Suites:")?.trim(),
                Manager::Dnf => line.strip_prefix("baseurl=")?.rsplit('/').next()?,
                Manager::Pacman => match line {
                    "[ytmdesktop]" => "stable",
                    "[ytmdesktop-beta]" => "beta",
                    _ => return None,
                },
            };
            match channel {
                "stable" => Some(false),
                "beta" => Some(true),
                _ => None,
            }
        })
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub prerelease: bool,
    /// The setting can be changed here.
    pub can_switch: bool,
    /// Why it can't ("" if it can).
    pub note: String,
    /// A command that fixes that ("" if there is none).
    pub fix: String,
    /// The command that updates the app ("" without a repository).
    pub update_command: String,
}

/// The repository that's set up, and whether it has pre-releases.
fn found() -> Option<(Manager, bool)> {
    Manager::ALL.into_iter().find_map(|m| {
        let text = std::fs::read_to_string(m.file()).ok()?;
        Some((m, m.prerelease(&text)?))
    })
}

pub fn get() -> Channel {
    let Some((manager, prerelease)) = found() else {
        // Installed from a file, or built from source: follow the running version.
        let prerelease = crate::updates::running_prerelease();
        return Channel {
            prerelease,
            can_switch: false,
            note: "To choose, and to get updates with the rest of your system, add the app's repository first:".into(),
            fix: format!("{ADD_REPO}{}", if prerelease { " -s beta" } else { "" }),
            update_command: String::new(),
        };
    };
    let can_switch = Path::new(HELPER).exists();
    Channel {
        prerelease,
        can_switch,
        note: if can_switch { String::new() } else { "Only the installed package can change this.".into() },
        fix: String::new(),
        update_command: manager.update_command().into(),
    }
}

/// Asks for the password and switches the repository. Waits for the user, so
/// don't call it on the main thread. Ok(false): they closed the prompt.
pub fn set(prerelease: bool) -> Result<bool, String> {
    let channel = if prerelease { "beta" } else { "stable" };
    let out = Command::new("pkexec")
        // Without a password window, fail instead of asking in a terminal.
        .arg("--disable-internal-agent")
        .args([HELPER, channel])
        // pkexec refuses to run if this isn't listed in /etc/shells.
        .env_remove("SHELL")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Couldn't start pkexec: {e}"))?;
    match out.status.code() {
        Some(0) => {
            crate::note!("Update repository switched to {channel}");
            Ok(true)
        }
        Some(126) => Ok(false),
        code => {
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            crate::warn!("set-channel {channel} failed ({code:?}): {said}");
            Err(match code {
                Some(127) => "Your system didn't allow it".into(),
                _ if said.is_empty() => "The repository couldn't be changed".into(),
                _ => said,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_repository_files() {
        let apt = |s: &str| Manager::Apt.prerelease(&format!("Types: deb\nURIs: https://x/deb\nSuites: {s}\nComponents: main\n"));
        assert_eq!((apt("beta"), apt("stable"), apt("other")), (Some(true), Some(false), None));
        let dnf = |s: &str| Manager::Dnf.prerelease(&format!("[ytmdesktop]\nname=x\nbaseurl=https://x/rpm/{s}\nenabled=1\n"));
        assert_eq!((dnf("beta"), dnf("stable"), dnf("other")), (Some(true), Some(false), None));
        let pacman = |s: &str| Manager::Pacman.prerelease(&format!("[{s}]\nSigLevel = Required\nServer = https://x/{s}/$arch\n"));
        assert_eq!((pacman("ytmdesktop-beta"), pacman("ytmdesktop"), pacman("extra")), (Some(true), Some(false), None));
    }
}
