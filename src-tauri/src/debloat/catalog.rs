//! Every Debloat tweak: what it's called, what it writes, and how to undo it.
//! The values are the ones Windows' own Settings, or a documented policy,
//! writes.

use super::custom::{ANIMATIONS, ONEDRIVE_IN_EXPLORER, apply_mouse_now, broadcast_theme};
use super::tweaks::{Hive, Revert, Tweak, Value, Write, custom, tweak, w};

use Hive::{Machine, User, Users};
use Revert::{DeleteKey, DeleteValue, Keep, RestoreFlags, Set};
use Value::{Dword, ExpandStr, Flags, Missing, NoKey, Str};

pub(super) const MOUSE: &str = r"Control Panel\Mouse";
const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const EDGE: &str = r"SOFTWARE\Policies\Microsoft\Edge";
const WINDOWS_AI: &str = r"Software\Policies\Microsoft\Windows\WindowsAI";
const PAINT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint";
const AI_SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\WSAIFabricSvc";
/// Windows 11's first release; builds before it are Windows 10.
const WINDOWS_11: u32 = 22000;
/// Windows 11 22H2.
const WINDOWS_11_22H2: u32 = 22621;
/// Windows 11 24H2.
const WINDOWS_11_24H2: u32 = 26100;

/// One of This PC's folders, by the CLSID Windows lists it under.
macro_rules! this_pc {
    ($clsid:literal) => {
        concat!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\", $clsid)
    };
}

/// Shows one of This PC's folders again. Windows 11 hides them with
/// `HiddenByDefault`.
const fn show_in_this_pc(path: &'static str) -> Write {
    w(Machine, path, "HiddenByDefault", Dword(0), Set(Dword(1)))
}

/// Some Windows 11 builds also hide them with `HideIfEnabled`, which keeps
/// them hidden for good while it's there, so undoing leaves it gone.
const fn drop_hide_if_enabled(path: &'static str) -> Write {
    w(Machine, path, "HideIfEnabled", Missing, Keep)
}

const fn edge(name: &'static str, value: u32) -> Write {
    w(Machine, EDGE, name, Dword(value), DeleteValue)
}

/// What a Game Bar link opens instead: a program that does nothing, so a
/// game asking for Game Bar opens neither it nor a prompt to get it from
/// the Store.
const DO_NOTHING: Value = ExpandStr(r"%SystemRoot%\System32\systray.exe");

pub(super) const TWEAKS: &[Tweak] = &[
    // Privacy
    tweak(
        "advertising-id",
        "Turn off advertising ID",
        "Stops apps from using an ID to show you personalized ads.",
        "privacy",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", Dword(0), Set(Dword(1)))],
    ),
    tweak(
        "tailored-experiences",
        "Turn off tailored experiences",
        "Stops Microsoft from using diagnostic data to show you tips, ads, and recommendations.",
        "privacy",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", Dword(0), Set(Dword(1)))],
    ),
    tweak(
        "telemetry",
        "Send only required diagnostic data",
        "Sets diagnostic data to the minimum your edition of Windows allows.",
        "privacy",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", Dword(0), DeleteValue)],
    ),
    tweak(
        "activity-history",
        "Turn off activity history",
        "Stops Windows from recording the apps and files you use.",
        "privacy",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", Dword(0), DeleteValue)],
    ),
    tweak(
        "app-launch-tracking",
        "Turn off app launch tracking",
        "Stops Windows from keeping track of which apps you open. Start no longer lists your most used apps.",
        "privacy",
        &[w(User, ADVANCED, "Start_TrackProgs", Dword(0), DeleteValue)],
    ),
    tweak(
        "feedback",
        "Never ask for feedback",
        "Stops Windows from popping up surveys about how it's working for you.",
        "privacy",
        &[
            w(User, r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", Dword(0), DeleteValue),
            w(User, r"Software\Microsoft\Siuf\Rules", "PeriodInNanoSeconds", Missing, Keep),
        ],
    ),
    tweak(
        "online-speech",
        "Turn off online speech recognition",
        "Stops sending what you say to Microsoft's online speech service, which voice typing and dictation use.",
        "privacy",
        &[w(User, r"Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy", "HasAccepted", Dword(0), DeleteValue)],
    ),
    tweak(
        "location",
        "Turn off location",
        "Turns off location for Windows and every app. Maps, weather, and setting the time zone automatically can't tell where you are, and Settings can't turn it back on while this is on.",
        "privacy",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors", "DisableLocation", Dword(1), DeleteValue)],
    ),
    tweak(
        "find-my-device",
        "Turn off Find My Device",
        "Stops this PC from reporting its location to your Microsoft account, so it can't be found on a map if it's lost.",
        "privacy",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\FindMyDevice", "AllowFindMyDevice", Dword(0), DeleteValue)],
    ),
    tweak(
        "background-apps",
        "Stop Store apps running in the background",
        "Store apps only run while they're open, which saves battery and memory. They can't show notifications while closed. Desktop programs aren't affected.",
        "privacy",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy", "LetAppsRunInBackground", Dword(2), DeleteValue)],
    ),
    // Ads, suggestions, and search
    tweak(
        "bing-search",
        "Keep Start search local",
        "Removes Bing web results from the Start menu search box.",
        "start",
        &[
            w(User, r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", Dword(1), DeleteValue),
            w(User, SEARCH, "BingSearchEnabled", Dword(0), DeleteValue),
        ],
    )
    .explorer(),
    tweak(
        "start-recommendations",
        "Hide promoted apps in Start",
        "Turns off app suggestions and promotions in the Start menu.",
        "start",
        &[
            w(User, ADVANCED, "Start_IrisRecommendations", Dword(0), DeleteValue),
            w(User, CDM, "SystemPaneSuggestionsEnabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SubscribedContent-338388Enabled", Dword(0), Set(Dword(1))),
        ],
    )
    .explorer(),
    tweak(
        "silent-installs",
        "Stop automatic app installs",
        "Prevents Windows from quietly installing promoted apps like games and streaming services.",
        "start",
        &[
            w(User, CDM, "SilentInstalledAppsEnabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "OemPreInstalledAppsEnabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "PreInstalledAppsEnabled", Dword(0), Set(Dword(1))),
        ],
    ),
    tweak(
        "device-apps",
        "Stop device makers' apps installing themselves",
        "When you plug in a mouse, keyboard, or headset, Windows no longer downloads its maker's app on its own.",
        "start",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\Device Metadata", "PreventDeviceMetadataFromNetwork", Dword(1), DeleteValue)],
    ),
    tweak(
        "tips",
        "Turn off tips and suggestions",
        "Hides \"get even more out of Windows\" prompts and tip notifications.",
        "start",
        &[
            w(User, CDM, "SubscribedContent-338389Enabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SubscribedContent-310093Enabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SoftLandingEnabled", Dword(0), Set(Dword(1))),
            w(User, r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", Dword(0), DeleteValue),
        ],
    ),
    tweak(
        "lock-screen-ads",
        "Turn off lock screen fun facts",
        "Removes tips and ads layered over the lock screen picture.",
        "start",
        &[
            w(User, CDM, "RotatingLockScreenOverlayEnabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SubscribedContent-338387Enabled", Dword(0), Set(Dword(1))),
        ],
    ),
    tweak(
        "settings-suggestions",
        "Hide suggestions in Settings",
        "Removes suggested content and offers from the Settings app.",
        "start",
        &[
            w(User, CDM, "SubscribedContent-338393Enabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SubscribedContent-353694Enabled", Dword(0), Set(Dword(1))),
            w(User, CDM, "SubscribedContent-353696Enabled", Dword(0), Set(Dword(1))),
        ],
    ),
    tweak(
        "spotlight-icon",
        "Hide the \"Learn about this picture\" icon",
        "Removes the icon Windows Spotlight puts on the desktop. The Spotlight pictures stay.",
        "start",
        &[w(
            User,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel",
            "{2cc5ca98-6485-489a-920e-b3e88a6ccce3}",
            Dword(1),
            DeleteValue,
        )],
    )
    .explorer()
    .since(WINDOWS_11),
    tweak(
        "desktop-spotlight",
        "Turn off Spotlight on the desktop",
        "Stops Windows Spotlight from changing your desktop background to Bing pictures, and removes it from the background choices.",
        "start",
        &[w(User, r"Software\Policies\Microsoft\Windows\CloudContent", "DisableSpotlightCollectionOnDesktop", Dword(1), DeleteValue)],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    // Copilot and AI
    tweak(
        "copilot",
        "Turn off Copilot in Windows",
        "Hides the Copilot button on the taskbar and turns off Copilot in Windows. To remove the Copilot app as well, use Store apps.",
        "ai",
        &[
            w(User, ADVANCED, "ShowCopilotButton", Dword(0), DeleteValue),
            w(User, r"Software\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", Dword(1), DeleteValue),
        ],
    )
    .explorer(),
    tweak(
        "recall",
        "Turn off Recall snapshots",
        "Stops Windows from saving snapshots of your screen on Copilot+ PCs.",
        "ai",
        &[w(User, WINDOWS_AI, "DisableAIDataAnalysis", Dword(1), DeleteValue)],
    ),
    tweak(
        "click-to-do",
        "Turn off Click to Do",
        "Stops Click to Do from reading what's on your screen to suggest actions, on Copilot+ PCs.",
        "ai",
        &[w(User, WINDOWS_AI, "DisableClickToDo", Dword(1), DeleteValue)],
    )
    .since(WINDOWS_11_24H2),
    tweak(
        "ai-service",
        "Don't start the AI service with Windows",
        "The Windows AI service starts only when an app needs it, instead of every time Windows does. Takes effect after a restart.",
        "ai",
        &[w(Machine, AI_SERVICE, "Start", Dword(3), Set(Dword(2)))],
    )
    .needs(Machine, AI_SERVICE),
    tweak(
        "notepad-ai",
        "Turn off AI in Notepad",
        "Removes Copilot's rewrite, summarize, and write tools from Notepad.",
        "ai",
        &[w(Machine, r"SOFTWARE\Policies\WindowsNotepad", "DisableAIFeatures", Dword(1), DeleteValue)],
    )
    .since(WINDOWS_11),
    tweak(
        "paint-ai",
        "Turn off AI in Paint",
        "Removes Cocreator, Image Creator, generative fill and erase, and background removal from Paint.",
        "ai",
        &[
            w(Machine, PAINT, "DisableCocreator", Dword(1), DeleteValue),
            w(Machine, PAINT, "DisableImageCreator", Dword(1), DeleteValue),
            w(Machine, PAINT, "DisableGenerativeFill", Dword(1), DeleteValue),
            w(Machine, PAINT, "DisableGenerativeErase", Dword(1), DeleteValue),
            w(Machine, PAINT, "DisableRemoveBackground", Dword(1), DeleteValue),
        ],
    )
    .since(WINDOWS_11),
    // Microsoft Edge
    tweak(
        "edge-ads",
        "Turn off ads and shopping in Edge",
        "Removes the news feed and sponsored sites from new tabs, the shopping assistant, Rewards, and Edge's own promotions and suggestions.",
        "edge",
        &[
            edge("NewTabPageContentEnabled", 0),
            edge("NewTabPageHideDefaultTopSites", 1),
            edge("EdgeShoppingAssistantEnabled", 0),
            edge("ShowRecommendationsEnabled", 0),
            edge("SpotlightExperiencesAndRecommendationsEnabled", 0),
            edge("ShowMicrosoftRewards", 0),
            edge("WalletDonationEnabled", 0),
            edge("ShowAcrobatSubscriptionButton", 0),
        ],
    ),
    tweak(
        "edge-nags",
        "Stop Edge's prompts",
        "No more asking to be your default browser, first-run setup screens, feedback requests, or importing from other browsers on its own.",
        "edge",
        &[
            edge("DefaultBrowserSettingEnabled", 0),
            edge("DefaultBrowserSettingsCampaignEnabled", 0),
            edge("HideFirstRunExperience", 1),
            edge("UserFeedbackAllowed", 0),
            edge("AutoImportAtFirstRun", 4),
            edge("ImportOnEachLaunch", 0),
        ],
    ),
    tweak(
        "edge-ai",
        "Turn off Copilot and AI in Edge",
        "Removes Copilot and the sidebar from Edge, and stops it reading your pages for Copilot or offering to write for you.",
        "edge",
        &[
            edge("HubsSidebarEnabled", 0),
            edge("CopilotPageContext", 0),
            edge("CopilotCDPPageContext", 0),
            edge("EdgeEntraCopilotPageContext", 0),
            edge("Microsoft365CopilotChatIconEnabled", 0),
            edge("NewTabPageBingChatEnabled", 0),
            edge("EdgeHistoryAISearchEnabled", 0),
            edge("ComposeInlineEnabled", 0),
            edge("GenAILocalFoundationalModelSettings", 1),
        ],
    ),
    tweak(
        "edge-data",
        "Turn off Edge's data collection",
        "Stops Edge sending diagnostic data, and the browsing data Microsoft uses to personalize ads, search, and news.",
        "edge",
        &[edge("DiagnosticData", 0), edge("PersonalizationReportingEnabled", 0)],
    ),
    tweak(
        "edge-background",
        "Don't keep Edge running in the background",
        "Edge closes fully when you close it, instead of staying loaded so it opens faster. Saves memory.",
        "edge",
        &[edge("StartupBoostEnabled", 0), edge("BackgroundModeEnabled", 0)],
    ),
    // OneDrive
    custom(
        "onedrive-hide",
        "Hide OneDrive in File Explorer",
        "Removes OneDrive from File Explorer's side panel. Your files and syncing don't change.",
        "onedrive",
        &ONEDRIVE_IN_EXPLORER,
    )
    .explorer()
    .watch(),
    tweak(
        "onedrive-ads",
        "Turn off OneDrive ads in File Explorer",
        "Stops File Explorer showing OneDrive offers and storage notices.",
        "onedrive",
        &[w(User, ADVANCED, "ShowSyncProviderNotifications", Dword(0), DeleteValue)],
    )
    .explorer()
    .watch(),
    tweak(
        "onedrive-off",
        "Keep OneDrive from running",
        "Stops OneDrive from starting or syncing on this PC, even if a Windows update puts it back. Files already in your OneDrive folder stay there.",
        "onedrive",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\OneDrive", "DisableFileSyncNGSC", Dword(1), DeleteValue)],
    )
    .sign_out()
    .watch(),
    // Windows Update
    tweak(
        "driver-updates",
        "Don't get drivers from Windows Update",
        "Windows Update stops replacing your drivers, like a graphics driver you installed from NVIDIA, AMD, or Intel. Get driver updates from the maker instead.",
        "updates",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate", "ExcludeWUDriversInQualityUpdate", Dword(1), DeleteValue)],
    ),
    tweak(
        "update-restart",
        "Don't restart for updates while you're signed in",
        "After an update, Windows waits for you to restart instead of restarting on its own while you're signed in.",
        "updates",
        &[w(Machine, r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU", "NoAutoRebootWithLoggedOnUsers", Dword(1), DeleteValue)],
    ),
    tweak(
        "updates-asap",
        "Don't get updates as soon as they're out",
        "Waits for new features to reach everyone instead of getting them first. Security updates still arrive right away.",
        "updates",
        &[w(Machine, r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings", "IsContinuousInnovationOptedIn", Dword(0), DeleteValue)],
    )
    .since(WINDOWS_11_22H2),
    tweak(
        "delivery-optimization",
        "Don't share updates with other PCs",
        "Stops this PC from uploading Windows updates to other PCs, on your network or the internet. Updates download only from Microsoft.",
        "updates",
        // The Network Service account's settings, where Windows' own switch saves it.
        &[w(Users, r"S-1-5-20\Software\Microsoft\Windows\CurrentVersion\DeliveryOptimization\Settings", "DownloadMode", Dword(0), DeleteValue)],
    ),
    // Start and taskbar
    tweak(
        "start-recommended",
        "Hide the Recommended section in Start",
        "Removes recent files and suggestions from Start, leaving more room for pinned apps.",
        "taskbar",
        &[w(User, r"Software\Policies\Microsoft\Windows\Explorer", "HideRecommendedSection", Dword(1), DeleteValue)],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    tweak(
        "start-phone-link",
        "Hide your phone in Start",
        "Removes the Phone Link panel from the side of Start.",
        "taskbar",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\Start\Companions\Microsoft.YourPhone_8wekyb3d8bbwe", "IsEnabled", Dword(0), DeleteValue)],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    tweak(
        "taskbar-left",
        "Align the taskbar to the left",
        "Puts Start and your apps at the left edge, the way Windows 10 had them.",
        "taskbar",
        &[w(User, ADVANCED, "TaskbarAl", Dword(0), Set(Dword(1)))],
    )
    .explorer()
    .since(WINDOWS_11),
    tweak(
        "taskbar-search",
        "Hide the search box",
        "Removes search from the taskbar. Start still searches when you open it and type.",
        "taskbar",
        &[w(User, SEARCH, "SearchboxTaskbarMode", Dword(0), DeleteValue)],
    )
    .explorer(),
    tweak(
        "taskbar-search-icon",
        "Show search as an icon",
        "Shows a small search button instead of the wide search box.",
        "taskbar",
        &[w(User, SEARCH, "SearchboxTaskbarMode", Dword(1), DeleteValue)],
    )
    .explorer(),
    tweak(
        "taskbar-task-view",
        "Hide the Task View button",
        "Removes the button for virtual desktops. Win+Tab still opens Task View.",
        "taskbar",
        &[w(User, ADVANCED, "ShowTaskViewButton", Dword(0), Set(Dword(1)))],
    )
    .explorer(),
    tweak(
        "taskbar-never-combine",
        "Never combine taskbar buttons",
        "Shows each window as its own button with its title, instead of one icon per app.",
        "taskbar",
        &[w(User, ADVANCED, "TaskbarGlomLevel", Dword(2), Set(Dword(0)))],
    )
    .explorer(),
    tweak(
        "clock-seconds",
        "Show seconds in the clock",
        "Adds seconds to the time on the taskbar.",
        "taskbar",
        &[w(User, ADVANCED, "ShowSecondsInSystemClock", Dword(1), DeleteValue)],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    tweak(
        "end-task",
        "End task from the taskbar",
        "Adds \"End task\" to the right-click menu of taskbar apps.",
        "taskbar",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings", "TaskbarEndTask", Dword(1), DeleteValue)],
    ),
    // File Explorer
    tweak(
        "file-extensions",
        "Show file extensions",
        "Shows the .exe, .pdf, .zip part of file names in File Explorer.",
        "explorer",
        &[w(User, ADVANCED, "HideFileExt", Dword(0), Set(Dword(1)))],
    )
    .explorer(),
    tweak(
        "hidden-files",
        "Show hidden files",
        "Shows hidden files and folders in File Explorer.",
        "explorer",
        &[w(User, ADVANCED, "Hidden", Dword(1), Set(Dword(2)))],
    )
    .explorer(),
    tweak(
        "classic-context-menu",
        "Classic right-click menu",
        "Brings back the full Windows 10 right-click menu, without the \"Show more options\" step.",
        "explorer",
        &[w(
            User,
            r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32",
            "",
            Str(""),
            DeleteKey(r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}"),
        )],
    )
    .explorer()
    .watch(),
    tweak(
        "open-to-this-pc",
        "Open File Explorer to This PC",
        "New File Explorer windows show your drives instead of Home or Quick access.",
        "explorer",
        &[w(User, ADVANCED, "LaunchTo", Dword(1), DeleteValue)],
    ),
    tweak(
        "hide-home",
        "Hide Home",
        "Removes Home from the File Explorer side panel. Pairs well with opening File Explorer to This PC.",
        "explorer",
        &[w(
            User,
            r"Software\Classes\CLSID\{f874310e-b6b7-47dc-bc84-b9e6b38f5903}",
            "System.IsPinnedToNameSpaceTree",
            Dword(0),
            DeleteKey(r"Software\Classes\CLSID\{f874310e-b6b7-47dc-bc84-b9e6b38f5903}"),
        )],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    tweak(
        "hide-gallery",
        "Hide Gallery",
        "Removes Gallery from the File Explorer side panel. Your photos stay where they are.",
        "explorer",
        &[w(
            User,
            r"Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}",
            "System.IsPinnedToNameSpaceTree",
            Dword(0),
            DeleteKey(r"Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}"),
        )],
    )
    .explorer()
    .since(WINDOWS_11_22H2),
    tweak(
        "this-pc-folders",
        "Show your folders in This PC",
        "Brings back Desktop, Documents, Downloads, Music, Pictures, and Videos above your drives in This PC.",
        "explorer",
        &[
            // Desktop
            show_in_this_pc(this_pc!("{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}")),
            drop_hide_if_enabled(this_pc!("{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}")),
            // Documents
            show_in_this_pc(this_pc!("{d3162b92-9365-467a-956b-92703aca08af}")),
            drop_hide_if_enabled(this_pc!("{d3162b92-9365-467a-956b-92703aca08af}")),
            // Downloads
            show_in_this_pc(this_pc!("{088e3905-0323-4b02-9826-5d99428e115f}")),
            drop_hide_if_enabled(this_pc!("{088e3905-0323-4b02-9826-5d99428e115f}")),
            // Music
            show_in_this_pc(this_pc!("{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}")),
            drop_hide_if_enabled(this_pc!("{3dfdf296-dbec-4fb4-81d1-6a3438bcf4de}")),
            show_in_this_pc(this_pc!("{1CF1260C-4DD0-4ebb-811F-33C572699FDE}")),
            // Pictures
            show_in_this_pc(this_pc!("{24ad3ad4-a569-4530-98e1-ab02f9417aa8}")),
            drop_hide_if_enabled(this_pc!("{24ad3ad4-a569-4530-98e1-ab02f9417aa8}")),
            // Videos
            show_in_this_pc(this_pc!("{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}")),
            drop_hide_if_enabled(this_pc!("{f86fa3ab-70d2-4fc7-9c99-fcbf05467f3a}")),
        ],
    )
    .explorer()
    .since(WINDOWS_11)
    .needs(Machine, this_pc!("{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}")),
    tweak(
        "hide-duplicate-drives",
        "Show USB drives only under This PC",
        "Stops USB drives and memory cards from showing up twice in the File Explorer side panel.",
        "explorer",
        &[w(
            Machine,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}",
            "",
            NoKey,
            Set(Str("Removable Drives")),
        )],
    )
    .explorer(),
    // Multitasking
    tweak(
        "snap-layouts",
        "Turn off snap layouts",
        "Stops the layout picker from appearing when you hover over a window's maximize button or drag a window to the top of the screen. Snapping to the sides still works.",
        "multitasking",
        &[w(User, ADVANCED, "EnableSnapAssistFlyout", Dword(0), DeleteValue), w(User, ADVANCED, "EnableSnapBar", Dword(0), DeleteValue)],
    )
    .since(WINDOWS_11),
    tweak(
        "snap-assist",
        "Don't suggest windows to snap next to",
        "When you snap a window to one side, Windows no longer offers your other windows for the empty side.",
        "multitasking",
        &[w(User, ADVANCED, "SnapAssist", Dword(0), DeleteValue)],
    ),
    tweak(
        "alt-tab-tabs",
        "Keep browser tabs out of Alt+Tab",
        "Alt+Tab shows only your open windows, not each Edge tab.",
        "multitasking",
        &[w(User, ADVANCED, "MultiTaskingAltTabFilter", Dword(3), DeleteValue)],
    ),
    // Appearance
    tweak(
        "dark-mode",
        "Use dark mode",
        "Switches Windows, and the apps that follow it, to dark colors.",
        "appearance",
        &[w(User, PERSONALIZE, "AppsUseLightTheme", Dword(0), Set(Dword(1))), w(User, PERSONALIZE, "SystemUsesLightTheme", Dword(0), Set(Dword(1)))],
    )
    .after(broadcast_theme),
    tweak(
        "transparency",
        "Turn off transparency",
        "Makes the taskbar, Start, and window backgrounds solid instead of see-through.",
        "appearance",
        &[w(User, PERSONALIZE, "EnableTransparency", Dword(0), Set(Dword(1)))],
    )
    .after(broadcast_theme),
    custom(
        "animations",
        "Turn off animations",
        "Windows open, close, and minimize without animating, and menus appear right away. Feels snappier on slower PCs.",
        "appearance",
        &ANIMATIONS,
    ),
    // Gaming
    tweak(
        "mouse-acceleration",
        "Turn off mouse acceleration",
        "Turns off Enhance pointer precision, so the same hand movement always moves the pointer the same distance.",
        "gaming",
        &[
            w(User, MOUSE, "MouseSpeed", Str("0"), Set(Str("1"))),
            w(User, MOUSE, "MouseThreshold1", Str("0"), Set(Str("6"))),
            w(User, MOUSE, "MouseThreshold2", Str("0"), Set(Str("10"))),
        ],
    )
    .after(apply_mouse_now),
    tweak(
        "accessibility-shortcuts",
        "Turn off the Sticky Keys shortcut",
        "Pressing Shift five times, or holding it down, no longer stops a game with the Sticky Keys or Filter Keys prompt.",
        "gaming",
        // Each one's "the shortcut is on" bit.
        &[
            w(User, r"Control Panel\Accessibility\StickyKeys", "Flags", Flags { off: 0x4, default: 510 }, RestoreFlags),
            w(User, r"Control Panel\Accessibility\Keyboard Response", "Flags", Flags { off: 0x4, default: 126 }, RestoreFlags),
            w(User, r"Control Panel\Accessibility\ToggleKeys", "Flags", Flags { off: 0x4, default: 62 }, RestoreFlags),
        ],
    )
    .sign_out(),
    tweak(
        "game-captures",
        "Turn off Game Bar recording",
        "Turns off Game Bar's clips and screenshots, including background recording, which can cost some performance. The Game Bar overlay still opens.",
        "gaming",
        &[
            w(User, r"System\GameConfigStore", "GameDVR_Enabled", Dword(0), Set(Dword(1))),
            w(User, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", Dword(0), Set(Dword(1))),
        ],
    ),
    tweak(
        "game-bar",
        "Turn off Game Bar",
        "The Xbox button on a controller stops opening Game Bar, and games can't open it or ask you to get it. To remove Game Bar completely, use Store apps.",
        "gaming",
        &[
            w(User, r"Software\Microsoft\GameBar", "UseNexusForGameBarEnabled", Dword(0), DeleteValue),
            w(User, r"Software\Classes\ms-gamebar", "URL Protocol", Str(""), Keep),
            w(User, r"Software\Classes\ms-gamebar", "NoOpenWith", Str(""), DeleteValue),
            w(User, r"Software\Classes\ms-gamebar\shell\open\command", "", DO_NOTHING, DeleteKey(r"Software\Classes\ms-gamebar\shell")),
            w(User, r"Software\Classes\ms-gamebarservices", "URL Protocol", Str(""), Keep),
            w(User, r"Software\Classes\ms-gamebarservices", "NoOpenWith", Str(""), DeleteValue),
            w(
                User,
                r"Software\Classes\ms-gamebarservices\shell\open\command",
                "",
                DO_NOTHING,
                DeleteKey(r"Software\Classes\ms-gamebarservices\shell"),
            ),
        ],
    ),
    // System
    tweak(
        "fast-startup",
        "Turn off Fast Startup",
        "Makes Shut down turn the PC fully off. Starting up takes a few seconds longer, but drivers and updates load fresh, and another operating system on the PC can safely use the drive.",
        "system",
        &[w(Machine, r"SYSTEM\CurrentControlSet\Control\Session Manager\Power", "HiberbootEnabled", Dword(0), Set(Dword(1)))],
    ),
    tweak(
        "notifications",
        "Turn off notifications",
        "Apps and Windows stop showing notifications. Do not disturb, in the notification center, is the gentler option.",
        "system",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\PushNotifications", "ToastEnabled", Dword(0), DeleteValue)],
    )
    .sign_out(),
    tweak(
        "device-encryption",
        "Don't encrypt the drive on its own",
        "Stops Windows from turning on device encryption by itself, which can lock you out if the recovery key is lost. A drive that's already encrypted stays encrypted.",
        "system",
        &[w(Machine, r"SYSTEM\CurrentControlSet\Control\BitLocker", "PreventDeviceEncryption", Dword(1), DeleteValue)],
    ),
    tweak(
        "storage-sense",
        "Turn off Storage Sense",
        "Stops Windows from deleting temporary files and emptying the Recycle Bin on its own. Cleanup shows you what goes first.",
        "system",
        &[w(User, r"Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy", "01", Dword(0), DeleteValue)],
    ),
    tweak(
        "long-paths",
        "Allow long file paths",
        "Lets programs that support it use paths longer than 260 characters, which deep project folders and some tools need.",
        "system",
        &[w(Machine, r"SYSTEM\CurrentControlSet\Control\FileSystem", "LongPathsEnabled", Dword(1), Set(Dword(0)))],
    ),
    tweak(
        "bsod-details",
        "Show details on blue screens",
        "Adds the technical details of a crash to the blue screen, which helps when looking up what caused it.",
        "system",
        &[w(Machine, r"SYSTEM\CurrentControlSet\Control\CrashControl", "DisplayParameters", Dword(1), DeleteValue)],
    ),
];
