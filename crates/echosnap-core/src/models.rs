use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_CATEGORY_NAME: &str = "默认词库";
pub const CUSTOM_CATEGORY_NAME: &str = "自定义词库";
pub const MAX_WORD_CHARS: usize = 200;
pub const MAX_SEND_CHARS: usize = 200;
pub const DEFAULT_XAI_BASE_URL: &str = "https://api.x.ai/v1";
pub const DEFAULT_XAI_MODEL: &str = "grok-3-fast";
pub const DEFAULT_SYSTEM_PROMPT: &str =
    "你是一个幽默、反应快的英雄联盟玩家。请针对对方的话给出简短、机智且不涉及人身攻击或违规词的回应。只输出回复本身，不要引号或解释，不超过20个字。";
pub const DEFAULT_GITHUB_REPO: &str = "Mongovane/ZuAnBot";

/// A single phrase entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WordEntry {
    #[serde(default = "new_id")]
    pub id: String,
    pub content: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl WordEntry {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            content: content.into(),
            pinned: false,
            tags: Vec::new(),
        }
    }
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// A named category of phrases.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WordCategory {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub words: Vec<WordEntry>,
}

impl WordCategory {
    pub fn new(name: impl Into<String>, words: Vec<WordEntry>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            words,
        }
    }
}

/// Full phrase library stored on disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WordsLibrary {
    #[serde(default = "library_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub categories: Vec<WordCategory>,
}

fn library_schema_version() -> u32 {
    2
}

impl Default for WordsLibrary {
    fn default() -> Self {
        Self {
            schema_version: library_schema_version(),
            categories: vec![
                WordCategory::new(DEFAULT_CATEGORY_NAME, Vec::new()),
                WordCategory::new(CUSTOM_CATEGORY_NAME, Vec::new()),
            ],
        }
    }
}

impl WordsLibrary {
    pub fn find_category(&self, id_or_name: &str) -> Option<&WordCategory> {
        self.categories
            .iter()
            .find(|c| c.id == id_or_name || c.name == id_or_name)
    }

    pub fn find_category_mut(&mut self, id_or_name: &str) -> Option<&mut WordCategory> {
        self.categories
            .iter_mut()
            .find(|c| c.id == id_or_name || c.name == id_or_name)
    }

    pub fn ensure_default_categories(&mut self) {
        if !self.categories.iter().any(|c| c.name == DEFAULT_CATEGORY_NAME) {
            self.categories
                .insert(0, WordCategory::new(DEFAULT_CATEGORY_NAME, Vec::new()));
        }
        if !self.categories.iter().any(|c| c.name == CUSTOM_CATEGORY_NAME) {
            self.categories
                .push(WordCategory::new(CUSTOM_CATEGORY_NAME, Vec::new()));
        }
    }

    pub fn total_words(&self) -> usize {
        self.categories.iter().map(|c| c.words.len()).sum()
    }
}

/// How legacy `ZuAnBot_Wpf/Assets/wordsLibrary.json` looks (PascalCase).
#[derive(Debug, Clone, Deserialize)]
pub struct LegacyWordsLibrary {
    #[serde(rename = "Categories", default)]
    pub categories: Vec<LegacyWordCategory>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyWordCategory {
    #[serde(rename = "CategoryName")]
    pub category_name: String,
    #[serde(rename = "Words", default)]
    pub words: Vec<LegacyWord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyWord {
    #[serde(rename = "Content", default)]
    pub content: String,
}

/// Report returned when importing or batch-pasting phrases.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: usize,
    pub skipped_empty: usize,
    pub skipped_duplicate: usize,
    pub skipped_too_long: usize,
    pub sanitized_count: usize,
}

/// What pressing the F2 primary hotkey does.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum F2Mode {
    /// Original ZuAnBot behavior: pick a phrase from the default library.
    #[default]
    DefaultLibrary,
    /// README target behavior: capture screen -> local OCR -> AI reply -> send.
    AiSnip,
}

/// How text is delivered into the active game window.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SendMethod {
    /// Saves clipboard, writes text, presses Ctrl/Cmd+V, restores clipboard.
    /// Most reliable for Chinese/IME and DirectX games on Windows.
    #[default]
    ClipboardPaste,
    /// Injects Unicode key events directly (no clipboard touch).
    DirectInput,
}

/// Color appearance following Geist Glass's light/dark/system scheme.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Placement corner for the floating click-through HUD.
/// Defaults to `TopRight` so it never covers League of Legends' bottom-right minimap.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum HudPosition {
    #[default]
    TopRight,
    TopCenter,
    BottomLeft,
}

/// Persisted normalized snip rectangle so `F6` can re-OCR the chat area without dragging.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SavedCropRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Eq for SavedCropRect {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyBindings {
    pub primary_f2: String,
    pub custom_library: String,
    pub ai_snip: String,
    pub quick_resnip: String,
    pub toggle_all_chat: String,
    pub toggle_per_word: String,
    pub emergency_stop: String,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        Self {
            primary_f2: "F2".to_string(),
            custom_library: "F3".to_string(),
            ai_snip: "F4".to_string(),
            quick_resnip: "F6".to_string(),
            toggle_all_chat: "F11".to_string(),
            toggle_per_word: "F12".to_string(),
            emergency_stop: "Ctrl+Shift+X".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiSettings {
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    pub system_prompt: String,
    pub timeout_secs: u64,
    pub max_tokens: u32,
    pub temperature_percent: u8,
    pub candidates_count: u8,
    pub auto_send: bool,
    pub include_ocr_in_hud: bool,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            base_url: DEFAULT_XAI_BASE_URL.to_string(),
            model: DEFAULT_XAI_MODEL.to_string(),
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            timeout_secs: 15,
            max_tokens: 120,
            temperature_percent: 85,
            candidates_count: 1,
            auto_send: true,
            include_ocr_in_hud: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct OcrSettings {
    /// BCP-47 language tag preferred by WinRT OCR (`zh-Hans-CN`, `en-US`, etc.).
    pub language: String,
    /// Ignore obvious junk / single-symbol fragments shorter than this char count.
    pub min_chars: usize,
    /// Strip common chat timestamps / prefixes before sending to AI.
    pub strip_timestamps: bool,
}

impl Default for OcrSettings {
    fn default() -> Self {
        Self {
            language: "zh-Hans-CN".to_string(),
            min_chars: 2,
            strip_timestamps: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SendSettings {
    pub is_all_chat: bool,
    pub is_per_word: bool,
    pub send_method: SendMethod,
    pub chat_prefix: String,
    pub all_chat_prefix: String,
    pub open_chat_delay_ms: u64,
    pub before_enter_delay_ms: u64,
    pub per_word_delay_ms: u64,
    pub clipboard_restore_delay_ms: u64,
    pub cooldown_ms: u64,
    pub restore_clipboard: bool,
    pub no_repeat_shuffle: bool,
    pub verify_target_window: bool,
}

impl Default for SendSettings {
    fn default() -> Self {
        Self {
            is_all_chat: false,
            is_per_word: false,
            send_method: SendMethod::ClipboardPaste,
            chat_prefix: String::new(),
            all_chat_prefix: "/all ".to_string(),
            open_chat_delay_ms: 80,
            before_enter_delay_ms: 60,
            per_word_delay_ms: 220,
            clipboard_restore_delay_ms: 140,
            cooldown_ms: 350,
            restore_clipboard: true,
            no_repeat_shuffle: true,
            verify_target_window: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub theme: ThemeMode,
    pub reduce_motion: bool,
    pub f2_mode: F2Mode,
    pub hud_position: HudPosition,
    pub window_title_filter: String,
    pub last_crop: Option<SavedCropRect>,
    pub minimize_to_tray: bool,
    pub show_hud_on_action: bool,
    pub check_updates_on_start: bool,
    pub github_repo: String,
    pub hotkeys: HotkeyBindings,
    pub send: SendSettings,
    pub ai: AiSettings,
    pub ocr: OcrSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: 2,
            theme: ThemeMode::System,
            reduce_motion: false,
            f2_mode: F2Mode::DefaultLibrary,
            hud_position: HudPosition::TopRight,
            window_title_filter: String::new(),
            last_crop: None,
            minimize_to_tray: true,
            show_hud_on_action: true,
            check_updates_on_start: true,
            github_repo: DEFAULT_GITHUB_REPO.to_string(),
            hotkeys: HotkeyBindings::default(),
            send: SendSettings::default(),
            ai: AiSettings::default(),
            ocr: OcrSettings::default(),
        }
    }
}

/// Recent history item shown in the Overview page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub timestamp: String,
    pub source: HistorySource,
    pub ocr_text: Option<String>,
    pub reply_text: String,
    pub all_chat: bool,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum HistorySource {
    DefaultLibrary,
    CustomLibrary,
    AiSnip,
    Manual,
}

/// Runtime hotkey registration status surfaced cleanly in the UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyStatus {
    pub id: String,
    pub label: String,
    pub accelerator: String,
    pub registered: bool,
    pub error: Option<String>,
}

/// Live payload sent to the floating Geist Glass HUD window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HudPayload {
    pub state: HudState,
    pub title: String,
    pub detail: String,
    pub ocr_text: Option<String>,
    pub reply_text: Option<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
    pub auto_hide_ms: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum HudState {
    Idle,
    Working,
    Ok,
    Warn,
    Error,
}

/// Update metadata fetched over HTTPS from GitHub Releases.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    pub download_url: Option<String>,
    pub sha256: Option<String>,
}

/// System/platform diagnostics returned to Settings › Advanced.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsInfo {
    pub os: String,
    pub arch: String,
    pub app_version: String,
    pub data_dir: String,
    pub settings_path: String,
    pub library_path: String,
    pub is_elevated: bool,
    pub foreground_blocked_by_uipi: bool,
    pub ocr_backend: String,
    pub ocr_languages: Vec<String>,
    pub secret_backend: String,
    pub has_api_key: bool,
    pub input_backend: String,
}
