use crate::identity;
use crate::util::Result;
use crate::bail;
use std::fs;

pub const KEYS: &[(&str, &str, &str)] = &[
    ("relay", "off", "relay that invite codes and hosts behind routers use (ADDRESS or off)"),
    ("lan", "on", "find teammates on this network by invite code (on or off)"),
    ("autoshare", "on", "ehiko save also shares your work with the team (on or off)"),
    ("mesh", "on", "share the team's history with teammates' computers and relay for them (on or off)"),
    ("upnp", "on", "ask your router to open a port so teammates elsewhere can reach you (on or off)"),
    ("hide-sender", "on", "send your changes through a teammate's computer first, so the host sees that teammate's address instead of yours (on or off)"),
    ("ask-password", "restore", "when to ask for your password: session (unlock, then stay open) or restore (only to bring back backups)"),
    ("unlock-hours", "8", "how many hours Ehiko stays unlocked after you type your password"),
    ("backup-here", "on", "keep compressed backups of your projects on this computer (on or off)"),
    ("backup-folder", "off", "also keep backups in this folder, such as a USB stick or a synced folder (FOLDER or off)"),
];

fn path() -> std::path::PathBuf {
    identity::home().join("config")
}

pub fn all() -> Vec<(String, String)> {
    fs::read_to_string(path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

pub fn get(key: &str) -> Option<String> {
    all().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub fn get_or_default(key: &str) -> String {
    get(key).unwrap_or_else(|| KEYS.iter().find(|(k, _, _)| *k == key).map(|(_, d, _)| d.to_string()).unwrap_or_default())
}

pub fn set(key: &str, value: &str) -> Result<()> {
    if !KEYS.iter().any(|(k, _, _)| *k == key) {
        let names: Vec<&str> = KEYS.iter().map(|(k, _, _)| *k).collect();
        bail!("unknown setting '{key}' — this computer's settings are: {}", names.join(", "));
    }
    if matches!(key, "lan" | "autoshare" | "mesh" | "upnp" | "backup-here" | "hide-sender") && !matches!(value, "on" | "off") {
        bail!("{key} is on or off");
    }
    if key == "ask-password" && !matches!(value, "session" | "restore") {
        bail!("ask-password is session or restore");
    }
    if key == "unlock-hours" && !value.parse::<u64>().is_ok_and(|h| h <= 720) {
        bail!("unlock-hours is a number of hours from 0 to 720");
    }
    let mut v: Vec<(String, String)> = all().into_iter().filter(|(k, _)| k != key).collect();
    v.push((key.to_string(), value.to_string()));
    fs::create_dir_all(identity::home())?;
    fs::write(path(), v.iter().map(|(k, x)| format!("{k}={x}\n")).collect::<String>())?;
    Ok(())
}
