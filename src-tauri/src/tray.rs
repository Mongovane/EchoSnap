use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::{handle_shortcut_action, show_main_window, AppState};

pub struct TrayHandles {
    pub toggle_all: CheckMenuItem<Wry>,
    pub toggle_per_word: CheckMenuItem<Wry>,
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<TrayHandles> {
    let (is_all, is_per_word) = app
        .try_state::<Arc<AppState>>()
        .map(|s| {
            let cfg = s.settings.lock();
            (cfg.send.is_all_chat, cfg.send.is_per_word)
        })
        .unwrap_or((false, false));

    let show_item = MenuItem::with_id(app, "show", "显示主界面", true, None::<&str>)?;
    let snip_item = MenuItem::with_id(app, "ai_snip", "AI 截图回击", true, None::<&str>)?;
    let resnip_item = MenuItem::with_id(app, "quick_resnip", "重识上次区域", true, None::<&str>)?;
    let stop_item = MenuItem::with_id(app, "emergency_stop", "紧急停止发送", true, None::<&str>)?;
    let toggle_all = CheckMenuItem::with_id(
        app,
        "toggle_all_chat",
        "所有人模式 (/all)",
        true,
        is_all,
        None::<&str>,
    )?;
    let toggle_per_word = CheckMenuItem::with_id(
        app,
        "toggle_per_word",
        "逐字发送模式",
        true,
        is_per_word,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出 EchoSnap", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &snip_item,
            &resnip_item,
            &stop_item,
            &sep1,
            &toggle_all,
            &toggle_per_word,
            &sep2,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("EchoSnap · 回响快语")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "ai_snip" => handle_shortcut_action(app, "ai_snip"),
            "quick_resnip" => handle_shortcut_action(app, "quick_resnip"),
            "emergency_stop" => handle_shortcut_action(app, "emergency_stop"),
            "toggle_all_chat" => handle_shortcut_action(app, "toggle_all_chat"),
            "toggle_per_word" => handle_shortcut_action(app, "toggle_per_word"),
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _tray = builder.build(app)?;

    Ok(TrayHandles {
        toggle_all,
        toggle_per_word,
    })
}

pub fn sync_tray_checks(state: &AppState) {
    let (is_all, is_per_word) = {
        let cfg = state.settings.lock();
        (cfg.send.is_all_chat, cfg.send.is_per_word)
    };
    if let Some(handles) = state.tray_handles.lock().as_ref() {
        let _ = handles.toggle_all.set_checked(is_all);
        let _ = handles.toggle_per_word.set_checked(is_per_word);
    }
}
