//! Ready-made sets of Debloat changes, for people who'd rather not go
//! through every switch.

use serde::Serialize;

use super::tweaks;

/// What every preset turns off: ads, suggestions, nagging, and apps Windows
/// installs on its own.
const ESSENTIALS: &[&str] = &[
    "start-recommendations",
    "silent-installs",
    "device-apps",
    "tips",
    "lock-screen-ads",
    "settings-suggestions",
    "spotlight-icon",
    "account-notifications",
    "bing-search",
    "search-highlights",
    "advertising-id",
    "tailored-experiences",
    "feedback",
    "onedrive-ads",
    "edge-ads",
    "edge-nags",
    "edge-desktop-shortcut",
    // Windows 10's taskbar news feed.
    "news-and-interests",
];

struct Definition {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    /// Tweaks on top of the essentials.
    extra: &'static [&'static str],
    /// Store apps to remove on top of the commonly removed ones.
    apps: &'static [&'static str],
}

const PRESETS: &[Definition] = &[
    Definition {
        id: "essentials",
        name: "Essentials",
        description: "Turns off ads, suggestions, prompts, and apps Windows installs on its own, in Windows and in Edge, and removes the preinstalled apps most people never open.",
        extra: &[],
        apps: &[],
    },
    Definition {
        id: "privacy",
        name: "Privacy",
        description: "Essentials, plus the least diagnostic data your edition of Windows allows, and no activity history, app tracking, learning from your typing, online speech recognition, Recall, or Click to Do. Edge and websites learn less about you, and updates aren't shared with other PCs.",
        extra: &[
            "telemetry",
            "activity-history",
            "app-launch-tracking",
            "inking-typing",
            "language-list",
            "online-speech",
            "recall",
            "click-to-do",
            "edge-data",
            "delivery-optimization",
        ],
        apps: &[],
    },
    Definition {
        id: "gaming",
        name: "Gaming",
        description: "Essentials, plus raw mouse movement and no Sticky Keys prompt in the middle of a game. Xbox apps and Game Bar stay.",
        extra: &["mouse-acceleration", "accessibility-shortcuts"],
        apps: &[],
    },
    Definition {
        id: "ai",
        name: "No AI",
        description: "Essentials, plus Copilot, Recall, and Click to Do turned off, the AI in Edge, Notepad, and Paint gone, and the Copilot app removed.",
        extra: &["copilot", "recall", "click-to-do", "ai-service", "edge-ai", "notepad-ai", "paint-ai"],
        apps: &["Microsoft.Copilot"],
    },
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    /// The tweaks it turns on, leaving out any this version of Windows lacks.
    tweaks: Vec<&'static str>,
    /// Every preset removes the commonly removed Store apps.
    remove_apps: bool,
    /// Package names of Store apps it removes on top of those.
    apps: &'static [&'static str],
}

#[tauri::command]
pub fn list_presets() -> Vec<Preset> {
    PRESETS
        .iter()
        .map(|p| Preset {
            id: p.id,
            name: p.name,
            description: p.description,
            tweaks: ESSENTIALS.iter().chain(p.extra).copied().filter(|id| tweaks::exists(id)).collect(),
            remove_apps: true,
            apps: p.apps,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_name_real_tweaks() {
        let known = tweaks::known_ids();
        for id in ESSENTIALS.iter().chain(PRESETS.iter().flat_map(|p| p.extra)) {
            assert!(known.contains(id), "{id} isn't a tweak");
        }
    }
}
