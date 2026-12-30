use std::borrow::Cow;
use std::thread;
use std::time::Duration;

use arboard::{Clipboard, ImageData};
use echosnap_core::sender::{build_send_chunks, SendCoordinator};
use echosnap_core::SendMethod;
use echosnap_core::SendSettings;

use crate::{PlatformError, PlatformResult};

enum SavedClipboard {
    Text(String),
    Image {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
}

pub fn backend_name() -> String {
    #[cfg(windows)]
    {
        "Win32 SendInput (含扫描码) + 文本/图片剪贴板保护".to_string()
    }
    #[cfg(not(windows))]
    {
        "Enigo + 文本/图片剪贴板保护".to_string()
    }
}

/// Dispatches text chunks into the currently focused window.
///
/// Always runs on a worker thread (never inside a low-level keyboard hook!).
/// Preserves both text and image clipboards when using paste mode, and honors
/// `SendCoordinator::is_cancelled()` between chunks for instant emergency stop.
pub fn dispatch_chat_message(
    text: &str,
    settings: &SendSettings,
    coordinator: &SendCoordinator,
) -> PlatformResult<usize> {
    let chunks = build_send_chunks(text, settings);
    if chunks.is_empty() {
        return Ok(0);
    }

    let mut clipboard = match settings.send_method {
        SendMethod::ClipboardPaste => Some(
            Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?,
        ),
        SendMethod::DirectInput => None,
    };

    // Preserve user's prior text OR image clipboard when using paste mode.
    let mut saved = if settings.restore_clipboard {
        clipboard.as_mut().and_then(|cb| {
            if let Ok(t) = cb.get_text() {
                Some(SavedClipboard::Text(t))
            } else if let Ok(img) = cb.get_image() {
                Some(SavedClipboard::Image {
                    width: img.width,
                    height: img.height,
                    bytes: img.bytes.into_owned(),
                })
            } else {
                None
            }
        })
    } else {
        None
    };

    let mut sent_count = 0usize;
    let total = chunks.len();

    for (idx, chunk) in chunks.iter().enumerate() {
        if coordinator.is_cancelled() {
            restore_clipboard(clipboard.as_mut(), saved.take());
            return Err(PlatformError::Cancelled);
        }

        let res = (|| -> PlatformResult<()> {
            // 1. Open chat box.
            tap_enter()?;
            sleep_interruptible(settings.open_chat_delay_ms, coordinator)?;

            // 2. Deliver payload.
            match settings.send_method {
                SendMethod::ClipboardPaste => {
                    let cb = clipboard
                        .as_mut()
                        .ok_or_else(|| PlatformError::Clipboard("剪贴板不可用".to_string()))?;
                    cb.set_text(chunk.clone())
                        .map_err(|e| PlatformError::Clipboard(e.to_string()))?;
                    // Small settle window so Windows clipboard listeners see the update before Ctrl+V.
                    sleep_interruptible(25, coordinator)?;
                    tap_paste_shortcut()?;
                }
                SendMethod::DirectInput => {
                    type_unicode_text(chunk, coordinator)?;
                }
            }

            // 3. Submit chat line.
            sleep_interruptible(settings.before_enter_delay_ms, coordinator)?;
            tap_enter()?;
            Ok(())
        })();

        if let Err(err) = res {
            restore_clipboard(clipboard.as_mut(), saved.take());
            return Err(err);
        }
        sent_count += 1;

        if idx + 1 < total {
            if let Err(err) = sleep_interruptible(settings.per_word_delay_ms, coordinator) {
                restore_clipboard(clipboard.as_mut(), saved.take());
                return Err(err);
            }
        }
    }

    // Restore original clipboard after the last paste settles cleanly (default 140ms).
    if let Some(previous) = saved.take() {
        thread::sleep(Duration::from_millis(
            settings.clipboard_restore_delay_ms.clamp(40, 1000),
        ));
        restore_clipboard(clipboard.as_mut(), Some(previous));
    }

    Ok(sent_count)
}

pub fn copy_to_clipboard(text: &str) -> PlatformResult<()> {
    let mut cb = Clipboard::new().map_err(|e| PlatformError::Clipboard(e.to_string()))?;
    cb.set_text(text.to_string())
        .map_err(|e| PlatformError::Clipboard(e.to_string()))
}

fn restore_clipboard(clipboard: Option<&mut Clipboard>, previous: Option<SavedClipboard>) {
    let Some(cb) = clipboard else {
        return;
    };
    match previous {
        Some(SavedClipboard::Text(t)) => {
            let _ = cb.set_text(t);
        }
        Some(SavedClipboard::Image {
            width,
            height,
            bytes,
        }) => {
            let _ = cb.set_image(ImageData {
                width,
                height,
                bytes: Cow::Owned(bytes),
            });
        }
        None => {}
    }
}

fn sleep_interruptible(ms: u64, coordinator: &SendCoordinator) -> PlatformResult<()> {
    let mut remaining = ms;
    while remaining > 0 {
        if coordinator.is_cancelled() {
            return Err(PlatformError::Cancelled);
        }
        let slice = remaining.min(20);
        thread::sleep(Duration::from_millis(slice));
        remaining -= slice;
    }
    Ok(())
}

#[cfg(windows)]
mod backend {
    use std::mem::size_of;
    use std::thread;
    use std::time::Duration;

    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_RETURN,
    };
    use echosnap_core::sender::SendCoordinator;

    use crate::{PlatformError, PlatformResult};

    const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

    fn make_vk_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16 };
        let flags = if key_up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn make_unicode_input(code_unit: u16, key_up: bool) -> INPUT {
        let flags = if key_up {
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
        } else {
            KEYEVENTF_UNICODE
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: code_unit,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send_inputs(inputs: &[INPUT]) -> PlatformResult<()> {
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(PlatformError::Input(
                "SendInput 被系统拦截（如果目标游戏以管理员运行，请同样以管理员启动本软件）"
                    .to_string(),
            ));
        }
        Ok(())
    }

    pub fn tap_enter() -> PlatformResult<()> {
        send_inputs(&[make_vk_input(VK_RETURN, false)])?;
        thread::sleep(Duration::from_millis(12));
        send_inputs(&[make_vk_input(VK_RETURN, true)])
    }

    pub fn tap_paste_shortcut() -> PlatformResult<()> {
        send_inputs(&[make_vk_input(VK_CONTROL, false)])?;
        thread::sleep(Duration::from_millis(10));
        let res = (|| -> PlatformResult<()> {
            send_inputs(&[make_vk_input(VK_V, false)])?;
            thread::sleep(Duration::from_millis(12));
            send_inputs(&[make_vk_input(VK_V, true)])
        })();
        thread::sleep(Duration::from_millis(10));
        let rel = send_inputs(&[make_vk_input(VK_CONTROL, true)]);
        res.and(rel)
    }

    pub fn type_unicode_text(text: &str, coordinator: &SendCoordinator) -> PlatformResult<()> {
        for unit in text.encode_utf16() {
            if coordinator.is_cancelled() {
                return Err(PlatformError::Cancelled);
            }
            send_inputs(&[
                make_unicode_input(unit, false),
                make_unicode_input(unit, true),
            ])?;
            thread::sleep(Duration::from_millis(4));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod backend {
    use enigo::{
        Direction::{Click, Press, Release},
        Enigo, Key, Keyboard, Settings,
    };
    use echosnap_core::sender::SendCoordinator;

    use crate::{PlatformError, PlatformResult};

    fn create_enigo() -> PlatformResult<Enigo> {
        Enigo::new(&Settings::default()).map_err(|e| PlatformError::Input(e.to_string()))
    }

    pub fn tap_enter() -> PlatformResult<()> {
        let mut enigo = create_enigo()?;
        enigo
            .key(Key::Return, Click)
            .map_err(|e| PlatformError::Input(e.to_string()))
    }

    pub fn tap_paste_shortcut() -> PlatformResult<()> {
        let mut enigo = create_enigo()?;
        #[cfg(target_os = "macos")]
        let modifier = Key::Meta;
        #[cfg(not(target_os = "macos"))]
        let modifier = Key::Control;

        enigo
            .key(modifier, Press)
            .map_err(|e| PlatformError::Input(e.to_string()))?;
        let res = enigo
            .key(Key::Unicode('v'), Click)
            .map_err(|e| PlatformError::Input(e.to_string()));
        let _ = enigo.key(modifier, Release);
        res
    }

    pub fn type_unicode_text(text: &str, coordinator: &SendCoordinator) -> PlatformResult<()> {
        let mut enigo = create_enigo()?;
        if coordinator.is_cancelled() {
            return Err(PlatformError::Cancelled);
        }
        enigo
            .text(text)
            .map_err(|e| PlatformError::Input(e.to_string()))
    }
}

use backend::{tap_enter, tap_paste_shortcut, type_unicode_text};
