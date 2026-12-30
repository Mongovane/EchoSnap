//! Cross-platform OS adapters for EchoSnap (回响快语).
//!
//! Windows is the primary target:
//! - Input simulation uses native Win32 `SendInput` with hardware scan codes
//!   (and clipboard `Ctrl+V` paste by default for reliable CJK/IME game chat).
//! - OCR uses in-memory WinRT `Windows::Media::Ocr::OcrEngine` (Windows 10 19041+).
//! - Elevation checks detect UIPI mismatch against elevated game windows.
//! - Secrets use Windows Credential Manager / macOS Keychain via `keyring`.

pub mod capture;
pub mod elevation;
pub mod input;
pub mod ocr;
pub mod secrets;

use thiserror::Error;

pub type PlatformResult<T> = std::result::Result<T, PlatformError>;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("截图失败：{0}")]
    Capture(String),

    #[error("OCR 识别失败：{0}")]
    Ocr(String),

    #[error("模拟输入失败：{0}")]
    Input(String),

    #[error("剪贴板操作失败：{0}")]
    Clipboard(String),

    #[error("密钥存储失败：{0}")]
    Secret(String),

    #[error("图像编解码失败：{0}")]
    Image(#[from] image::ImageError),

    #[error("已取消")]
    Cancelled,
}
