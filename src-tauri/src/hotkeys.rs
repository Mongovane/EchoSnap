use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;

use parking_lot::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tracing::{info, warn};
use echosnap_core::{HotkeyBindings, HotkeyStatus};

use crate::AppState;

static SHORTCUT_MAP: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

pub fn resolve_action_id(_app: &AppHandle, shortcut: &Shortcut) -> Option<String> {
    let map = SHORTCUT_MAP.lock();
    map.as_ref()?.get(&shortcut.id()).cloned()
}

/// Unregisters previous shortcuts and registers all configured bindings.
/// Conflicts never panic or block startup — they are surfaced in `HotkeyStatus`.
pub fn reregister_all(app: &AppHandle, bindings: &HotkeyBindings) -> Vec<HotkeyStatus> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let mut id_map = HashMap::new();
    let mut statuses = Vec::new();

    let entries = [
        ("primary_f2", "主热键 (默认词库 / 智能截图)", &bindings.primary_f2),
        ("custom_library", "自定义词库", &bindings.custom_library),
        ("ai_snip", "AI 截图回击", &bindings.ai_snip),
        ("quick_resnip", "一键重识上次区域", &bindings.quick_resnip),
        ("toggle_all_chat", "切换所有人 (/all)", &bindings.toggle_all_chat),
        ("toggle_per_word", "切换逐字发送", &bindings.toggle_per_word),
        ("emergency_stop", "紧急停止发送", &bindings.emergency_stop),
    ];

    for (id, label, accel) in entries {
        let trimmed = accel.trim();
        if trimmed.is_empty() {
            statuses.push(HotkeyStatus {
                id: id.to_string(),
                label: label.to_string(),
                accelerator: String::new(),
                registered: false,
                error: Some("未绑定快捷键".to_string()),
            });
            continue;
        }

        let shortcut = match Shortcut::from_str(trimmed) {
            Ok(s) => s,
            Err(err) => {
                statuses.push(HotkeyStatus {
                    id: id.to_string(),
                    label: label.to_string(),
                    accelerator: trimmed.to_string(),
                    registered: false,
                    error: Some(format!("格式无效：{err}")),
                });
                continue;
            }
        };

        if id_map.contains_key(&shortcut.id()) {
            statuses.push(HotkeyStatus {
                id: id.to_string(),
                label: label.to_string(),
                accelerator: trimmed.to_string(),
                registered: false,
                error: Some("与软件内其他快捷键冲突".to_string()),
            });
            continue;
        }

        match gs.register(shortcut) {
            Ok(()) => {
                info!(id, accel = trimmed, "已注册全局快捷键");
                id_map.insert(shortcut.id(), id.to_string());
                statuses.push(HotkeyStatus {
                    id: id.to_string(),
                    label: label.to_string(),
                    accelerator: trimmed.to_string(),
                    registered: true,
                    error: None,
                });
            }
            Err(err) => {
                warn!(id, accel = trimmed, %err, "全局快捷键注册失败（可能被其他程序占用）");
                statuses.push(HotkeyStatus {
                    id: id.to_string(),
                    label: label.to_string(),
                    accelerator: trimmed.to_string(),
                    registered: false,
                    error: Some(format!("注册失败（可能被占用）：{err}")),
                });
            }
        }
    }

    *SHORTCUT_MAP.lock() = Some(id_map);
    if let Some(state) = app.try_state::<Arc<AppState>>() {
        *state.hotkey_statuses.lock() = statuses.clone();
    }
    statuses
}
