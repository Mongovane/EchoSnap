use crate::PlatformResult;

#[cfg(windows)]
pub fn backend_name() -> String {
    "Windows WinRT OcrEngine (MTA + 小字增强)".to_string()
}

#[cfg(target_os = "macos")]
pub fn backend_name() -> String {
    "macOS Vision (预留/需 Swift CLI)".to_string()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn backend_name() -> String {
    "未内置本地 OCR 后端".to_string()
}

/// Lists OCR recognizer languages installed on the current OS.
pub fn available_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        win_ocr::available_languages()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Recognizes text from PNG-encoded image bytes strictly in memory (zero temp files).
pub fn recognize_png(png_bytes: &[u8], preferred_lang: &str) -> PlatformResult<String> {
    #[cfg(windows)]
    {
        win_ocr::recognize_png(png_bytes, preferred_lang)
    }
    #[cfg(not(windows))]
    {
        let _ = (png_bytes, preferred_lang);
        Err(crate::PlatformError::Ocr(
            "当前非 Windows 平台暂未启用 WinRT OCR，请在 Windows 10/11 上运行以使用本地离线 OCR".to_string(),
        ))
    }
}

#[cfg(windows)]
mod win_ocr {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    use crate::capture::{encode_png, enhance_for_ocr};
    use crate::{PlatformError, PlatformResult};

    /// Ensures COM/WinRT MTA is initialized on `tokio::task::spawn_blocking` worker threads.
    /// Prevents `RO_E_UNINITIALIZED (0x800401F0)` on fresh background threads.
    struct ComGuard(bool);

    impl ComGuard {
        fn init_mta() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // Only uninitialize if this call actually incremented the ref count (`S_OK` or `S_FALSE`).
            Self(hr == S_OK || hr == S_FALSE)
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    pub fn available_languages() -> Vec<String> {
        let _com = ComGuard::init_mta();
        let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(size) = list.Size() {
            for i in 0..size {
                if let Ok(lang) = list.GetAt(i) {
                    if let Ok(tag) = lang.LanguageTag() {
                        out.push(tag.to_string_lossy());
                    }
                }
            }
        }
        out
    }

    pub fn recognize_png(png_bytes: &[u8], preferred_lang: &str) -> PlatformResult<String> {
        let _com = ComGuard::init_mta();

        // Respect WinRT OcrEngine::MaxImageDimension and upscale/pad small game-chat lines.
        let max_dim = OcrEngine::MaxImageDimension().unwrap_or(4096);
        let decoded_bytes = match image::load_from_memory(png_bytes) {
            Ok(img) => {
                let enhanced = enhance_for_ocr(img.to_rgba8(), max_dim);
                encode_png(&enhanced)?
            }
            Err(_) => png_bytes.to_vec(),
        };

        let engine = create_engine(preferred_lang)?;

        // Write PNG bytes into an in-memory WinRT stream (no temp files, no path bugs).
        let stream = InMemoryRandomAccessStream::new()
            .map_err(|e| PlatformError::Ocr(format!("创建内存流失败：{e}")))?;
        {
            let output = stream
                .GetOutputStreamAt(0)
                .map_err(|e| PlatformError::Ocr(format!("获取输出流失败：{e}")))?;
            let writer = DataWriter::CreateDataWriter(&output)
                .map_err(|e| PlatformError::Ocr(format!("创建 DataWriter 失败：{e}")))?;
            writer
                .WriteBytes(&decoded_bytes)
                .map_err(|e| PlatformError::Ocr(format!("写入图像字节失败：{e}")))?;
            writer
                .StoreAsync()
                .map_err(|e| PlatformError::Ocr(format!("提交图像数据失败：{e}")))?
                .get()
                .map_err(|e| PlatformError::Ocr(format!("等待图像写入失败：{e}")))?;
            writer
                .DetachStream()
                .map_err(|e| PlatformError::Ocr(format!("分离流失败：{e}")))?;
        }
        stream
            .Seek(0)
            .map_err(|e| PlatformError::Ocr(format!("重置流指针失败：{e}")))?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .map_err(|e| PlatformError::Ocr(format!("创建 BitmapDecoder 失败：{e}")))?
            .get()
            .map_err(|e| PlatformError::Ocr(format!("解码图片失败：{e}")))?;

        let raw_bitmap = decoder
            .GetSoftwareBitmapAsync()
            .map_err(|e| PlatformError::Ocr(format!("获取位图失败：{e}")))?
            .get()
            .map_err(|e| PlatformError::Ocr(format!("等待位图失败：{e}")))?;

        let bitmap = if raw_bitmap.BitmapPixelFormat().ok() != Some(BitmapPixelFormat::Bgra8)
            || raw_bitmap.BitmapAlphaMode().ok() != Some(BitmapAlphaMode::Premultiplied)
        {
            SoftwareBitmap::ConvertWithAlpha(
                &raw_bitmap,
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
            )
            .unwrap_or(raw_bitmap)
        } else {
            raw_bitmap
        };

        let result = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| PlatformError::Ocr(format!("启动 OCR 失败：{e}")))?
            .get()
            .map_err(|e| PlatformError::Ocr(format!("OCR 执行失败：{e}")))?;

        let mut lines_out = Vec::new();
        let lines = result
            .Lines()
            .map_err(|e| PlatformError::Ocr(format!("读取 OCR 行失败：{e}")))?;
        let count = lines
            .Size()
            .map_err(|e| PlatformError::Ocr(format!("读取 OCR 行数失败：{e}")))?;
        for i in 0..count {
            if let Ok(line) = lines.GetAt(i) {
                if let Ok(text) = line.Text() {
                    let s = text.to_string_lossy();
                    if !s.trim().is_empty() {
                        lines_out.push(s);
                    }
                }
            }
        }
        Ok(lines_out.join("\n"))
    }

    fn create_engine(preferred_lang: &str) -> PlatformResult<OcrEngine> {
        let candidates = [preferred_lang.trim(), "zh-Hans-CN", "zh-CN", "en-US"];
        for tag in candidates {
            if tag.is_empty() {
                continue;
            }
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
                if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                    if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                        return Ok(engine);
                    }
                }
            }
        }
        OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
            PlatformError::Ocr(format!(
                "未找到可用的 Windows OCR 语言包（请在系统设置 → 语言 → 添加“中文(简体)”OCR 组件）：{e}"
            ))
        })
    }
}
