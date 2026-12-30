use std::sync::Arc;
use std::time::Duration;

#[cfg(windows)]
use tauri::{PhysicalPosition, PhysicalSize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tracing::warn;
use echosnap_core::{HistoryItem, HistorySource, HudPayload, HudState, SavedCropRect};
use echosnap_platform::capture::{
    capture_active_monitor, crop_normalized, encode_png, is_mostly_black, CapturedFrame,
    NormalizedRect,
};

use crate::{emit_hud, emit_state_changed, AppState};

/// Checks AI enabled + API key BEFORE capturing/opening overlay so users get instant guidance.
fn ensure_ai_ready(app: &AppHandle, state: &AppState) -> Result<(), String> {
    if !state.settings.lock().ai.enabled {
        let msg = "AI 回复功能已在设置中关闭".to_string();
        emit_hud(
            app,
            HudPayload {
                state: HudState::Warn,
                title: "AI 功能已关闭".to_string(),
                detail: "请在「AI 与 OCR」设置中重新启用".to_string(),
                ocr_text: None,
                reply_text: None,
                candidates: Vec::new(),
                auto_hide_ms: 2600,
            },
        );
        return Err(msg);
    }
    if !echosnap_platform::secrets::has_api_key() {
        let msg = "尚未配置 API Key，请先在「AI 与 OCR」设置中保存密钥".to_string();
        emit_hud(
            app,
            HudPayload {
                state: HudState::Warn,
                title: "尚未配置 API Key".to_string(),
                detail: "请打开主界面 → AI 与 OCR 保存密钥".to_string(),
                ocr_text: None,
                reply_text: None,
                candidates: Vec::new(),
                auto_hide_ms: 3200,
            },
        );
        return Err(msg);
    }
    Ok(())
}

/// Captures the active monitor on a background thread and opens the hidden overlay window.
/// The frontend calls `show_overlay_window` once the JPEG preview finishes decoding (zero white flash).
pub fn open_snipping_overlay_async(app: AppHandle) {
    let target_hwnd = echosnap_platform::elevation::foreground_window_handle();
    std::thread::spawn(move || {
        if let Err(err) = open_snipping_overlay_inner(app.clone(), target_hwnd) {
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Warn,
                    title: "无法启动截图".to_string(),
                    detail: err,
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 2800,
                },
            );
        }
    });
}

fn open_snipping_overlay_inner(app: AppHandle, target_hwnd: Option<isize>) -> Result<(), String> {
    let state = app
        .try_state::<Arc<AppState>>()
        .ok_or_else(|| "应用状态未初始化".to_string())?;
    ensure_ai_ready(&app, &state)?;

    let frame = capture_active_monitor(target_hwnd).map_err(|e| e.to_string())?;
    let black_warning = is_mostly_black(&frame.image);
    let img_w = frame.image.width();
    let img_h = frame.image.height();
    let pos_x = frame.x;
    let pos_y = frame.y;
    let logical_w = frame.logical_width.max(320) as f64;
    let logical_h = frame.logical_height.max(240) as f64;

    *state.active_frame.lock() = Some(frame);

    if black_warning {
        warn!("截屏画面几乎全黑（可能目标游戏处于独占全屏模式）");
    }

    close_snipping_overlay(&app);

    // Start hidden so WebView2 never flashes white before `overlay.js` decodes the JPEG frame.
    let overlay = WebviewWindowBuilder::new(&app, "overlay", WebviewUrl::App("overlay.html".into()))
        .title("EchoSnap Snip")
        .decorations(false)
        .transparent(true)
        .visible(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .position(pos_x as f64, pos_y as f64)
        .inner_size(logical_w, logical_h)
        .build()
        .map_err(|e| format!("打开截图遮罩失败：{e}"))?;

    #[cfg(windows)]
    {
        let _ = overlay.set_position(PhysicalPosition::new(pos_x, pos_y));
        let _ = overlay.set_size(PhysicalSize::new(img_w, img_h));
    }
    #[cfg(not(windows))]
    {
        let _ = (img_w, img_h);
        let _ = overlay.set_position(tauri::LogicalPosition::new(pos_x as f64, pos_y as f64));
        let _ = overlay.set_size(tauri::LogicalSize::new(logical_w, logical_h));
    }
    Ok(())
}

pub fn show_overlay_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

pub fn close_snipping_overlay(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.close();
    }
}

/// Immediately captures and processes the previously saved `last_crop` rectangle (`F6`),
/// skipping the overlay entirely for instant mid-match replies.
pub async fn quick_resnip_last_region(app: AppHandle) -> Result<String, String> {
    let state = app
        .try_state::<Arc<AppState>>()
        .ok_or_else(|| "应用状态未初始化".to_string())?
        .inner()
        .clone();
    ensure_ai_ready(&app, &state)?;

    let saved = state.settings.lock().last_crop.ok_or_else(|| {
        let msg = "尚未记录聊天区域，请先按 F4 框选一次".to_string();
        emit_hud(
            &app,
            HudPayload {
                state: HudState::Warn,
                title: "无上次选区".to_string(),
                detail: msg.clone(),
                ocr_text: None,
                reply_text: None,
                candidates: Vec::new(),
                auto_hide_ms: 2800,
            },
        );
        msg
    })?;

    let target_hwnd = echosnap_platform::elevation::foreground_window_handle();
    let frame = tokio::task::spawn_blocking(move || capture_active_monitor(target_hwnd))
        .await
        .map_err(|e| format!("截屏线程异常：{e}"))?
        .map_err(|e| e.to_string())?;

    let rect = NormalizedRect {
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
    };
    run_ocr_ai_pipeline(app, frame, rect, false).await
}

/// Processes a user-dragged normalized selection from the overlay window.
pub async fn process_overlay_crop(app: AppHandle, rect: NormalizedRect) -> Result<String, String> {
    let state = app
        .try_state::<Arc<AppState>>()
        .ok_or_else(|| "应用状态未初始化".to_string())?
        .inner()
        .clone();

    let frame = state
        .active_frame
        .lock()
        .take()
        .ok_or_else(|| "截图帧已过期，请重新触发".to_string())?;

    close_snipping_overlay(&app);

    // Persist normalized rectangle so `F6` quick re-snip works next time.
    {
        let mut cfg = state.settings.lock();
        cfg.last_crop = Some(SavedCropRect {
            x: rect.x.clamp(0.0, 1.0),
            y: rect.y.clamp(0.0, 1.0),
            width: rect.width.clamp(0.0, 1.0),
            height: rect.height.clamp(0.0, 1.0),
        });
    }
    let _ = state.persist_settings();

    run_ocr_ai_pipeline(app, frame, rect, true).await
}

async fn run_ocr_ai_pipeline(
    app: AppHandle,
    frame: CapturedFrame,
    rect: NormalizedRect,
    delay_for_overlay_close: bool,
) -> Result<String, String> {
    let state = app
        .try_state::<Arc<AppState>>()
        .ok_or_else(|| "应用状态未初始化".to_string())?
        .inner()
        .clone();

    let (cancel_epoch, mut cancel_rx) = state.coordinator.cancel_snapshot();

    let cropped = crop_normalized(&frame.image, rect).map_err(|e| e.to_string())?;
    let black_crop = is_mostly_black(&cropped);
    let png_bytes = encode_png(&cropped).map_err(|e| e.to_string())?;

    let settings = state.settings.lock().clone();

    emit_hud(
        &app,
        HudPayload {
            state: HudState::Working,
            title: "本地 OCR 识别中…".to_string(),
            detail: "正在解析框选区域文字".to_string(),
            ocr_text: None,
            reply_text: None,
            candidates: Vec::new(),
            auto_hide_ms: 0,
        },
    );

    let ocr_lang = settings.ocr.language.clone();
    let raw_ocr = tokio::task::spawn_blocking(move || {
        echosnap_platform::ocr::recognize_png(&png_bytes, &ocr_lang)
    })
    .await
    .map_err(|e| format!("OCR 线程异常：{e}"))?
    .map_err(|e| e.to_string())?;

    if state.coordinator.is_epoch_cancelled(cancel_epoch) {
        return Err("操作已取消".to_string());
    }

    let Some(cleaned_ocr) = echosnap_core::ocr_clean::clean_ocr_text(&raw_ocr, &settings.ocr) else {
        let detail = if black_crop {
            "选区几乎为纯黑，请将游戏切换为「无边框窗口」后重试".to_string()
        } else {
            "未识别到有效文字，请扩大框选范围或确认中文 OCR 语言包已安装".to_string()
        };
        emit_hud(
            &app,
            HudPayload {
                state: HudState::Warn,
                title: "OCR 结果为空".to_string(),
                detail: detail.clone(),
                ocr_text: None,
                reply_text: None,
                candidates: Vec::new(),
                auto_hide_ms: 3000,
            },
        );
        return Err(detail);
    };

    emit_hud(
        &app,
        HudPayload {
            state: HudState::Working,
            title: format!("{} 生成中…", settings.ai.model),
            detail: "按紧急停止可随时中断".to_string(),
            ocr_text: if settings.ai.include_ocr_in_hud {
                Some(cleaned_ocr.clone())
            } else {
                None
            },
            reply_text: None,
            candidates: Vec::new(),
            auto_hide_ms: 0,
        },
    );

    let api_key = echosnap_platform::secrets::get_api_key()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    let wanted_candidates = if settings.ai.auto_send {
        1
    } else {
        settings.ai.candidates_count.clamp(1, 3)
    };

    // Immediately abort the in-flight HTTP request if emergency stop triggers.
    let ai_result = tokio::select! {
        res = echosnap_core::ai::generate_candidates(
            &settings.ai,
            &api_key,
            &cleaned_ocr,
            wanted_candidates,
        ) => res,
        _ = async {
            while *cancel_rx.borrow() == cancel_epoch {
                if cancel_rx.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        } => Err(echosnap_core::CoreError::Cancelled),
    };

    let candidates = match ai_result {
        Ok(list) => list,
        Err(echosnap_core::CoreError::Cancelled) => {
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Warn,
                    title: "已中止 AI 生成".to_string(),
                    detail: "未向游戏发送任何按键".to_string(),
                    ocr_text: None,
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 1800,
                },
            );
            return Err("操作已取消".to_string());
        }
        Err(err) => {
            let msg = err.to_string();
            state.record_history(HistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                source: HistorySource::AiSnip,
                ocr_text: Some(cleaned_ocr.clone()),
                reply_text: String::new(),
                all_chat: settings.send.is_all_chat,
                success: false,
                error: Some(msg.clone()),
            });
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Error,
                    title: "AI 生成失败".to_string(),
                    detail: msg.clone(),
                    ocr_text: Some(cleaned_ocr),
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 3600,
                },
            );
            emit_state_changed(&app);
            return Err(msg);
        }
    };

    let primary_reply = candidates[0].clone();
    *state.last_candidates.lock() = candidates.clone();

    if !settings.ai.auto_send {
        let _ = echosnap_platform::input::copy_to_clipboard(&primary_reply);
        state.record_history(HistoryItem {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            source: HistorySource::AiSnip,
            ocr_text: Some(cleaned_ocr.clone()),
            reply_text: primary_reply.clone(),
            all_chat: settings.send.is_all_chat,
            success: true,
            error: None,
        });
        emit_hud(
            &app,
            HudPayload {
                state: HudState::Ok,
                title: if candidates.len() > 1 {
                    format!("已生成 {} 条候选（主条已复制）", candidates.len())
                } else {
                    "已生成并复制到剪贴板".to_string()
                },
                detail: "预览模式（点击主界面总览可发送）".to_string(),
                ocr_text: if settings.ai.include_ocr_in_hud {
                    Some(cleaned_ocr)
                } else {
                    None
                },
                reply_text: if candidates.len() == 1 {
                    Some(primary_reply.clone())
                } else {
                    None
                },
                candidates: if candidates.len() > 1 {
                    candidates
                } else {
                    Vec::new()
                },
                auto_hide_ms: 4200,
            },
        );
        emit_state_changed(&app);
        return Ok(primary_reply);
    }

    if delay_for_overlay_close {
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    if state.coordinator.is_epoch_cancelled(cancel_epoch) {
        return Err("操作已取消".to_string());
    }

    // Prevent mis-sending into WeChat/browser if the user alt-tabbed during AI generation.
    if settings.send.verify_target_window {
        if let Some(expected_hwnd) = frame.target_hwnd {
            let current_hwnd = echosnap_platform::elevation::foreground_window_handle();
            if current_hwnd != Some(expected_hwnd) {
                let _ = echosnap_platform::input::copy_to_clipboard(&primary_reply);
                state.record_history(HistoryItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                    source: HistorySource::AiSnip,
                    ocr_text: Some(cleaned_ocr.clone()),
                    reply_text: primary_reply.clone(),
                    all_chat: settings.send.is_all_chat,
                    success: true,
                    error: Some("前台窗口已切换，为防误发已改为复制到剪贴板".to_string()),
                });
                emit_hud(
                    &app,
                    HudPayload {
                        state: HudState::Warn,
                        title: "窗口已切换 · 已复制".to_string(),
                        detail: "已拦截自动发送，防止误发到其他聊天软件".to_string(),
                        ocr_text: if settings.ai.include_ocr_in_hud {
                            Some(cleaned_ocr)
                        } else {
                            None
                        },
                        reply_text: Some(primary_reply.clone()),
                        candidates: Vec::new(),
                        auto_hide_ms: 3600,
                    },
                );
                emit_state_changed(&app);
                return Ok(primary_reply);
            }
        }
    }

    let Some(guard) = state.coordinator.try_acquire(settings.send.cooldown_ms) else {
        return Ok(primary_reply);
    };

    let coord = state.coordinator.clone();
    let send_cfg = settings.send.clone();
    let reply_for_send = primary_reply.clone();
    let send_res = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        echosnap_platform::input::dispatch_chat_message(&reply_for_send, &send_cfg, &coord)
    })
    .await
    .map_err(|e| format!("发送线程异常：{e}"))?;

    match send_res {
        Ok(_) => {
            state.record_history(HistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                source: HistorySource::AiSnip,
                ocr_text: Some(cleaned_ocr.clone()),
                reply_text: primary_reply.clone(),
                all_chat: settings.send.is_all_chat,
                success: true,
                error: None,
            });
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Ok,
                    title: "AI 回击已发送".to_string(),
                    detail: if settings.send.is_all_chat {
                        "所有人频道 (/all)".to_string()
                    } else {
                        "当前聊天框".to_string()
                    },
                    ocr_text: if settings.ai.include_ocr_in_hud {
                        Some(cleaned_ocr)
                    } else {
                        None
                    },
                    reply_text: Some(primary_reply.clone()),
                    candidates: Vec::new(),
                    auto_hide_ms: 2400,
                },
            );
            emit_state_changed(&app);
            Ok(primary_reply)
        }
        Err(err) => {
            let msg = err.to_string();
            state.record_history(HistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                source: HistorySource::AiSnip,
                ocr_text: Some(cleaned_ocr.clone()),
                reply_text: primary_reply,
                all_chat: settings.send.is_all_chat,
                success: false,
                error: Some(msg.clone()),
            });
            emit_hud(
                &app,
                HudPayload {
                    state: HudState::Error,
                    title: "自动发送失败".to_string(),
                    detail: msg.clone(),
                    ocr_text: Some(cleaned_ocr),
                    reply_text: None,
                    candidates: Vec::new(),
                    auto_hide_ms: 3600,
                },
            );
            emit_state_changed(&app);
            Err(msg)
        }
    }
}
