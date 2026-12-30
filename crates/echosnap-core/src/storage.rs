use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Local;
use directories::BaseDirs;
use serde::Serialize;
use serde_json::{Map, Value};
use tempfile::NamedTempFile;
use tracing::{info, warn};

use crate::error::{CoreError, Result};
use crate::models::{
    AppSettings, ImportReport, LegacyWordsLibrary, WordCategory, WordEntry, WordsLibrary,
};
use crate::validation::{sanitize_phrase, split_batch_lines, validate_phrase};

/// Resolves the EchoSnap data directory (`%LOCALAPPDATA%\EchoSnap` on Windows),
/// and keeps `legacy_library_path` pointing at `%LOCALAPPDATA%\ZuAnBot\wordsLibrary.json`
/// for seamless one-time migration from legacy releases.
#[derive(Debug, Clone)]
pub struct StoragePaths {
    pub data_dir: PathBuf,
    pub settings_path: PathBuf,
    pub library_path: PathBuf,
    pub history_path: PathBuf,
    pub legacy_library_path: Option<PathBuf>,
}

impl StoragePaths {
    pub fn resolve() -> Result<Self> {
        let base = BaseDirs::new()
            .ok_or_else(|| CoreError::Storage("无法定位系统用户数据目录".to_string()))?;
        #[cfg(target_os = "windows")]
        let (data_dir, legacy_dir) = (
            base.data_local_dir().join("EchoSnap"),
            base.data_local_dir().join("ZuAnBot"),
        );
        #[cfg(not(target_os = "windows"))]
        let (data_dir, legacy_dir) = (
            base.data_dir().join("EchoSnap"),
            base.data_dir().join("ZuAnBot"),
        );

        let mut paths = Self::from_dir(data_dir);
        paths.legacy_library_path = Some(legacy_dir.join("wordsLibrary.json"));
        Ok(paths)
    }

    pub fn from_dir(data_dir: PathBuf) -> Self {
        Self {
            settings_path: data_dir.join("settings.json"),
            library_path: data_dir.join("wordsLibrary.json"),
            history_path: data_dir.join("history.json"),
            data_dir,
            legacy_library_path: None,
        }
    }

    pub fn ensure_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        Ok(())
    }
}

/// Atomically writes UTF-8 content by creating a temp file in the **same directory**
/// and persisting (atomic rename on POSIX; replace-safe on Windows).
///
/// Fixes the original C# bug (`Path.GetTempFileName()` + `File.Copy` leaving
/// corrupt partial JSON on crash and leaking temp files).
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| CoreError::Storage("目标路径缺少父目录".to_string()))?;
    fs::create_dir_all(parent)?;

    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(target)
        .map_err(|e| CoreError::Storage(format!("原子写入失败 {}: {}", target.display(), e.error)))?;
    Ok(())
}

pub fn atomic_write_json<T: Serialize>(target: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    atomic_write_bytes(target, &bytes)
}

/// Backs up a corrupt file instead of silently deleting it (fixes original C# `File.Delete` data loss).
fn backup_corrupt_file(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let backup = path.with_file_name(format!("{file_name}.corrupt-{stamp}.bak"));
    match fs::rename(path, &backup) {
        Ok(()) => {
            warn!(?path, ?backup, "检测到损坏的数据文件，已备份隔离");
            Some(backup)
        }
        Err(err) => {
            warn!(?path, %err, "备份损坏文件失败");
            None
        }
    }
}

/// Strips optional UTF-8 BOM (original C# files were often saved with BOM).
fn strip_bom(raw: &str) -> &str {
    raw.strip_prefix('\u{FEFF}').unwrap_or(raw)
}

/// Parses either the new v2 camelCase library or the legacy C# PascalCase JSON.
/// Sanitizes corrupt `\0` bytes rather than crashing on load.
pub fn parse_library_json(raw: &str) -> Result<(WordsLibrary, bool, ImportReport)> {
    let raw = strip_bom(raw);
    let mut report = ImportReport::default();

    // Try v2 schema first if it has lowercase `categories`.
    if let Ok(value) = serde_json::from_str::<Value>(raw) {
        if value.get("categories").is_some() {
            let mut lib: WordsLibrary = serde_json::from_value(value)?;
            for cat in &mut lib.categories {
                sanitize_category_words(cat, &mut report);
            }
            lib.ensure_default_categories();
            return Ok((lib, false, report));
        }
        if value.get("Categories").is_some() {
            let legacy: LegacyWordsLibrary = serde_json::from_value(value)?;
            let mut lib = migrate_legacy(legacy, &mut report);
            lib.ensure_default_categories();
            return Ok((lib, true, report));
        }
    }

    Err(CoreError::Storage("无法识别词库 JSON 格式".to_string()))
}

fn migrate_legacy(legacy: LegacyWordsLibrary, report: &mut ImportReport) -> WordsLibrary {
    let categories = legacy
        .categories
        .into_iter()
        .map(|lc| {
            let name = sanitize_phrase(&lc.category_name);
            let words = lc
                .words
                .into_iter()
                .map(|w| WordEntry::new(w.content))
                .collect();
            let mut cat = WordCategory::new(
                if name.is_empty() {
                    "未命名分类".to_string()
                } else {
                    name
                },
                words,
            );
            sanitize_category_words(&mut cat, report);
            cat
        })
        .collect();
    WordsLibrary {
        schema_version: 2,
        categories,
    }
}

fn sanitize_category_words(cat: &mut WordCategory, report: &mut ImportReport) {
    let mut seen = HashSet::new();
    let mut kept = Vec::with_capacity(cat.words.len());
    for mut entry in std::mem::take(&mut cat.words) {
        let orig = entry.content.clone();
        let cleaned = sanitize_phrase(&orig);
        if cleaned != orig {
            report.sanitized_count += 1;
        }
        if cleaned.is_empty() {
            report.skipped_empty += 1;
            continue;
        }
        if !seen.insert(cleaned.clone()) {
            report.skipped_duplicate += 1;
            continue;
        }
        entry.content = cleaned;
        kept.push(entry);
        report.added += 1;
    }
    cat.words = kept;
}

/// Loads the library from disk, seeding from embedded JSON when missing,
/// auto-migrating legacy C# format, and backing up (never deleting!) corrupt files.
pub fn load_or_init_library(
    paths: &StoragePaths,
    embedded_seed_json: Option<&str>,
) -> Result<(WordsLibrary, Option<String>)> {
    paths.ensure_dir()?;

    if paths.library_path.exists() {
        match fs::read_to_string(&paths.library_path) {
            Ok(raw) => match parse_library_json(&raw) {
                Ok((lib, migrated, report)) => {
                    let notice = if migrated {
                        atomic_write_json(&paths.library_path, &lib)?;
                        info!(added = report.added, sanitized = report.sanitized_count, "已自动迁移旧版词库");
                        Some(format!(
                            "已从旧版词库无缝迁移 {} 条词条（清洗异常字符 {} 条）",
                            report.added, report.sanitized_count
                        ))
                    } else {
                        None
                    };
                    return Ok((lib, notice));
                }
                Err(err) => {
                    let backup = backup_corrupt_file(&paths.library_path);
                    let mut fallback = seed_library(embedded_seed_json);
                    fallback.ensure_default_categories();
                    atomic_write_json(&paths.library_path, &fallback)?;
                    let msg = match backup {
                        Some(p) => format!("词库文件损坏（{err}），已备份至 {} 并重建默认词库", p.display()),
                        None => format!("词库文件损坏（{err}），已重建默认词库"),
                    };
                    return Ok((fallback, Some(msg)));
                }
            },
            Err(err) => return Err(CoreError::Io(err)),
        }
    }

    // Migrate automatically from legacy `%LOCALAPPDATA%\ZuAnBot\wordsLibrary.json` on first launch.
    if let Some(legacy_path) = &paths.legacy_library_path {
        if legacy_path.exists() {
            if let Ok(raw) = fs::read_to_string(legacy_path) {
                if let Ok((lib, _, report)) = parse_library_json(&raw) {
                    atomic_write_json(&paths.library_path, &lib)?;
                    info!(added = report.added, sanitized = report.sanitized_count, "已从旧版 ZuAnBot 目录自动迁移词库");
                    return Ok((
                        lib,
                        Some(format!(
                            "已自动迁移旧版词库 {} 条（清洗异常字符 {} 条）",
                            report.added, report.sanitized_count
                        )),
                    ));
                }
            }
        }
    }

    let mut lib = seed_library(embedded_seed_json);
    lib.ensure_default_categories();
    atomic_write_json(&paths.library_path, &lib)?;
    Ok((lib, None))
}

fn seed_library(embedded_seed_json: Option<&str>) -> WordsLibrary {
    embedded_seed_json
        .and_then(|s| parse_library_json(s).ok())
        .map(|(lib, _, _)| lib)
        .unwrap_or_default()
}

pub fn save_library(paths: &StoragePaths, library: &WordsLibrary) -> Result<()> {
    atomic_write_json(&paths.library_path, library)
}

pub const MAX_HISTORY_ITEMS: usize = 50;

pub fn load_history(paths: &StoragePaths) -> Vec<crate::models::HistoryItem> {
    if !paths.history_path.exists() {
        return Vec::new();
    }
    fs::read_to_string(&paths.history_path)
        .ok()
        .and_then(|raw| serde_json::from_str(strip_bom(&raw)).ok())
        .unwrap_or_default()
}

pub fn save_history(paths: &StoragePaths, items: &[crate::models::HistoryItem]) -> Result<()> {
    let capped = if items.len() > MAX_HISTORY_ITEMS {
        &items[..MAX_HISTORY_ITEMS]
    } else {
        items
    };
    atomic_write_json(&paths.history_path, &capped)
}

/// Computes a **sparse** JSON object containing only fields that differ from `default`
/// (mirroring `tern`'s `settings.json` design).
pub fn diff_sparse_json(current: &Value, default: &Value) -> Value {
    match (current, default) {
        (Value::Object(cur), Value::Object(def)) => {
            let mut out = Map::new();
            for (k, v) in cur {
                match def.get(k) {
                    Some(dv) if dv == v => {}
                    Some(dv) => {
                        let sub = diff_sparse_json(v, dv);
                        if !matches!(&sub, Value::Object(m) if m.is_empty()) {
                            out.insert(k.clone(), sub);
                        }
                    }
                    None => {
                        out.insert(k.clone(), v.clone());
                    }
                }
            }
            Value::Object(out)
        }
        _ => current.clone(),
    }
}

/// Deep-merges a sparse JSON patch on top of a default JSON value.
pub fn merge_json(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(existing) => merge_json(existing, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

pub fn load_settings(paths: &StoragePaths) -> (AppSettings, Option<String>) {
    if !paths.settings_path.exists() {
        return (AppSettings::default(), None);
    }
    let raw = match fs::read_to_string(&paths.settings_path) {
        Ok(r) => r,
        Err(err) => return (AppSettings::default(), Some(format!("读取设置失败：{err}"))),
    };
    let patch: Value = match serde_json::from_str(strip_bom(&raw)) {
        Ok(v) => v,
        Err(err) => {
            let backup = backup_corrupt_file(&paths.settings_path);
            let msg = match backup {
                Some(p) => format!("设置文件损坏（{err}），已备份至 {}", p.display()),
                None => format!("设置文件损坏（{err}），已回退为默认设置"),
            };
            return (AppSettings::default(), Some(msg));
        }
    };
    let mut merged = serde_json::to_value(AppSettings::default()).unwrap_or(Value::Object(Map::new()));
    merge_json(&mut merged, &patch);
    match serde_json::from_value::<AppSettings>(merged) {
        Ok(settings) => (settings, None),
        Err(err) => (
            AppSettings::default(),
            Some(format!("设置字段不兼容（{err}），已回退为默认设置")),
        ),
    }
}

pub fn save_settings_sparse(paths: &StoragePaths, settings: &AppSettings) -> Result<()> {
    let cur = serde_json::to_value(settings)?;
    let def = serde_json::to_value(AppSettings::default())?;
    let sparse = diff_sparse_json(&cur, &def);
    atomic_write_json(&paths.settings_path, &sparse)
}

/// Inserts multi-line text into a category in natural order, deduplicating and reporting stats.
/// Fixes the original C# reverse-insertion & `\0` bug.
pub fn batch_import_into_category(
    cat: &mut WordCategory,
    raw_text: &str,
    insert_after_id: Option<&str>,
) -> ImportReport {
    let mut report = ImportReport::default();
    let existing: HashSet<String> = cat.words.iter().map(|w| w.content.clone()).collect();
    let mut seen = existing;
    let mut new_entries = Vec::new();

    for line in split_batch_lines(raw_text) {
        let cleaned = sanitize_phrase(line);
        if cleaned != line {
            report.sanitized_count += 1;
        }
        if cleaned.is_empty() {
            report.skipped_empty += 1;
            continue;
        }
        if validate_phrase(&cleaned).is_err() {
            report.skipped_too_long += 1;
            continue;
        }
        if !seen.insert(cleaned.clone()) {
            report.skipped_duplicate += 1;
            continue;
        }
        new_entries.push(WordEntry::new(cleaned));
        report.added += 1;
    }

    let insert_idx = insert_after_id
        .and_then(|id| cat.words.iter().position(|w| w.id == id))
        .map(|i| i + 1)
        .unwrap_or(cat.words.len());

    cat.words.splice(insert_idx..insert_idx, new_entries);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_pascal_case_and_strips_nul_bytes() {
        let legacy = "\u{FEFF}{\"Categories\":[{\"CategoryName\":\"默认词库\",\"Words\":[{\"Content\":\"你好\\u0000世界\"},{\"Content\":\"你好世界\"},{\"Content\":\"   \"}]},{\"CategoryName\":\"自定义词库\",\"Words\":[]}]}";
        let (lib, migrated, report) = parse_library_json(legacy).unwrap();
        assert!(migrated);
        assert_eq!(report.added, 1);
        assert_eq!(report.skipped_duplicate, 1);
        assert_eq!(report.skipped_empty, 1);
        assert_eq!(report.sanitized_count, 1);
        assert_eq!(lib.categories[0].words[0].content, "你好世界");
    }

    #[test]
    fn corrupt_library_is_backed_up_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_dir(dir.path().to_path_buf());
        fs::write(&paths.library_path, "{ broken json").unwrap();

        let (lib, notice) = load_or_init_library(&paths, None).unwrap();
        assert!(notice.is_some());
        assert_eq!(lib.categories.len(), 2);
        let has_backup = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
        assert!(has_backup, "expected corrupt backup file to be preserved");
    }

    #[test]
    fn sparse_settings_only_stores_changed_fields() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StoragePaths::from_dir(dir.path().to_path_buf());
        let mut s = AppSettings::default();
        s.send.is_all_chat = true;
        save_settings_sparse(&paths, &s).unwrap();

        let raw: Value = serde_json::from_str(&fs::read_to_string(&paths.settings_path).unwrap()).unwrap();
        let obj = raw.as_object().unwrap();
        assert_eq!(obj.len(), 1);
        assert_eq!(obj["send"]["isAllChat"], Value::Bool(true));

        let (loaded, notice) = load_settings(&paths);
        assert!(notice.is_none());
        assert!(loaded.send.is_all_chat);
        assert_eq!(loaded.ai.model, s.ai.model);
    }

    #[test]
    fn batch_import_preserves_order_and_deduplicates() {
        let mut cat = WordCategory::new("测试", vec![WordEntry::new("已有")]);
        let report = batch_import_into_category(&mut cat, "已有\n第一句\n第二句\n\n第二句\n", None);
        assert_eq!(report.added, 2);
        assert_eq!(report.skipped_duplicate, 2);
        assert_eq!(cat.words[1].content, "第一句");
        assert_eq!(cat.words[2].content, "第二句");
    }
}
