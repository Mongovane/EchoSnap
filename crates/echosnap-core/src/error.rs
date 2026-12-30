use thiserror::Error;

pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{0}")]
    Validation(String),

    #[error("存储错误：{0}")]
    Storage(String),

    #[error("词库不存在：{0}")]
    CategoryNotFound(String),

    #[error("词库为空：{0}")]
    CategoryEmpty(String),

    #[error("词条不存在：{0}")]
    WordNotFound(String),

    #[error("AI 请求失败：{0}")]
    Ai(String),

    #[error("OCR 识别失败：{0}")]
    Ocr(String),

    #[error("更新检查失败：{0}")]
    Update(String),

    #[error("操作已取消")]
    Cancelled,

    #[error("I/O 错误：{0}")]
    Io(#[from] std::io::Error),

    #[error("JSON 错误：{0}")]
    Json(#[from] serde_json::Error),

    #[error("网络错误：{0}")]
    Http(#[from] reqwest::Error),
}
