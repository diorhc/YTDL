//! Offline subtitle translation with Bergamot (the engine behind Firefox
//! translations). Translation itself runs in the webview (WebAssembly
//! worker); this module finds the models and downloads them once into the
//! app data folder, checking each file's SHA-256.
//!
//! Models exist for English <-> bg, cs, de, es, et, fr, it, pt, ru, uk; other
//! pairs among these go through English (two models).

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};

const REGISTRY_URL: &str = "https://bergamot.s3.amazonaws.com/models/index.json";
const MODEL_PREFIX: &str = "https://bergamot.s3.amazonaws.com/models/";
const PIVOT: &str = "en";
/// The registry is refreshed after a week; a stale copy is used offline.
const REGISTRY_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub name: String,
    pub expected_sha256_hash: String,
    #[serde(default)]
    pub size: u64,
}

/// `"enru" -> {"model": {...}, "lex": {...}, "vocab": {...}, "config": {...}}`
pub type Registry = HashMap<String, HashMap<String, serde_json::Value>>;

/// One model the webview must load, with its files and Marian options.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OfflineModel {
    pub from: String,
    pub to: String,
    pub files: HashMap<String, ModelFile>,
    pub config: serde_json::Value,
}

/// "pt-BR" -> "pt", "Russian" stays unusable (None).
pub fn base_code(code: &str) -> Option<String> {
    let c = code.trim().to_lowercase();
    let base = c.split(['-', '_']).next().unwrap_or("");
    (base.len() == 2 && base.chars().all(|ch| ch.is_ascii_lowercase())).then(|| base.to_string())
}

/// Registry keys to translate `from` -> `to`: one direct model, or two
/// through English. `None` when the pair isn't covered.
pub fn route(registry: &Registry, from: &str, to: &str) -> Option<Vec<String>> {
    if from == to {
        return None;
    }
    let direct = format!("{from}{to}");
    if registry.contains_key(&direct) {
        return Some(vec![direct]);
    }
    let (a, b) = (format!("{from}{PIVOT}"), format!("{PIVOT}{to}"));
    (registry.contains_key(&a) && registry.contains_key(&b)).then(|| vec![a, b])
}

/// The models for a route, with only files we know how to load.
pub fn models(registry: &Registry, keys: &[String]) -> Option<Vec<OfflineModel>> {
    keys.iter()
        .map(|key| {
            let entry = registry.get(key)?;
            let mut files = HashMap::new();
            for part in ["model", "lex", "vocab", "srcvocab", "trgvocab", "qualityModel"] {
                if let Some(v) = entry.get(part) {
                    let file: ModelFile = serde_json::from_value(v.clone()).ok()?;
                    if !file.name.starts_with(MODEL_PREFIX) || !is_sha256(&file.expected_sha256_hash) {
                        return None;
                    }
                    files.insert(part.to_string(), file);
                }
            }
            let has_vocab = files.contains_key("vocab")
                || (files.contains_key("srcvocab") && files.contains_key("trgvocab"));
            if !files.contains_key("model") || !files.contains_key("lex") || !has_vocab {
                return None;
            }
            let mut config = entry.get("config").cloned().unwrap_or(serde_json::json!({}));
            // int8 "intgemm8" models need this precision in the WASM build.
            if files["model"].name.ends_with("intgemm8.bin") {
                config["gemm-precision"] = serde_json::json!("int8shiftAll");
            }
            Some(OfflineModel {
                from: key[..2].to_string(),
                to: key[2..].to_string(),
                files,
                config,
            })
        })
        .collect()
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn models_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("translation-models");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

/// The model list, cached on disk for a week.
pub async fn registry(app: &AppHandle) -> Result<Registry, String> {
    let path = models_dir(app)?.join("index.json");
    let cached = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Registry>(&b).ok());
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < REGISTRY_MAX_AGE);
    if let (Some(reg), true) = (&cached, fresh) {
        return Ok(reg.clone());
    }
    let fetched = async {
        let bytes = client()?
            .get(REGISTRY_URL)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        let reg: Registry = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let _ = std::fs::write(&path, &bytes);
        Ok::<_, String>(reg)
    }
    .await;
    match (fetched, cached) {
        (Ok(reg), _) => Ok(reg),
        (Err(_), Some(reg)) => Ok(reg),
        (Err(e), None) => Err(e),
    }
}

/// The models to translate `from` -> `to` offline, or `None`.
pub async fn plan(app: &AppHandle, from: &str, to: &str) -> Option<Vec<OfflineModel>> {
    let (from, to) = (base_code(from)?, base_code(to)?);
    let registry = registry(app).await.ok()?;
    models(&registry, &route(&registry, &from, &to)?)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelProgress {
    url: String,
    received: u64,
    total: u64,
}

/// Bytes of one model file: from the disk cache, or downloaded once and
/// checked against its SHA-256. Sent raw (an ArrayBuffer in the webview).
#[tauri::command]
pub async fn translation_model_file(
    app: AppHandle,
    url: String,
    sha256: String,
) -> Result<tauri::ipc::Response, String> {
    if !url.starts_with(MODEL_PREFIX) || url.contains("..") || !is_sha256(&sha256) {
        return Err("bad_model".into());
    }
    let sha256 = sha256.to_lowercase();
    let path = models_dir(&app)?.join(&sha256);
    if let Ok(bytes) = tokio::fs::read(&path).await {
        if hex(&Sha256::digest(&bytes)) == sha256 {
            return Ok(tauri::ipc::Response::new(bytes));
        }
        let _ = tokio::fs::remove_file(&path).await;
    }

    let mut resp = client()?
        .get(&url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("model_download: {e}"))?;
    let total = resp.content_length().unwrap_or(0);
    let mut bytes = Vec::with_capacity(total as usize);
    let mut last_report = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("model_download: {e}"))? {
        bytes.extend_from_slice(&chunk);
        let received = bytes.len() as u64;
        if received - last_report > 512 * 1024 || received == total {
            last_report = received;
            let _ = app.emit(
                "translation-model-progress",
                ModelProgress { url: url.clone(), received, total },
            );
        }
    }
    if hex(&Sha256::digest(&bytes)) != sha256 {
        return Err("model_checksum".into());
    }
    let tmp = path.with_extension("part");
    tokio::fs::write(&tmp, &bytes).await.map_err(|e| e.to_string())?;
    tokio::fs::rename(&tmp, &path).await.map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Languages that can be translated offline (for the settings hint).
#[tauri::command]
pub async fn offline_translation_languages(app: AppHandle) -> Result<Vec<String>, String> {
    let registry = registry(&app).await?;
    let mut langs: Vec<String> = registry
        .keys()
        .flat_map(|k| [k[..2].to_string(), k[2..].to_string()])
        .collect();
    langs.sort();
    langs.dedup();
    Ok(langs)
}

/// Size of the downloaded models, and a way to delete them.
#[tauri::command]
pub async fn offline_models_size(app: AppHandle) -> Result<u64, String> {
    let dir = models_dir(&app)?;
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name() != "index.json" {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Ok(total)
}

#[tauri::command]
pub async fn clear_offline_models(app: AppHandle) -> Result<(), String> {
    let dir = models_dir(&app)?;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name() != "index.json" {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> serde_json::Value {
        serde_json::json!({
            "name": format!("{MODEL_PREFIX}{name}"),
            "expectedSha256Hash": "a".repeat(64),
            "size": 10
        })
    }

    fn reg() -> Registry {
        let mut r = Registry::new();
        for key in ["enru", "ruen", "ende", "deen"] {
            let mut e = HashMap::new();
            e.insert("model".into(), file(&format!("{key}/model.bin")));
            e.insert("lex".into(), file(&format!("{key}/lex.bin")));
            e.insert("vocab".into(), file(&format!("{key}/vocab.spm")));
            r.insert(key.into(), e);
        }
        let mut uk = HashMap::new();
        uk.insert("model".into(), file("uken/model.intgemm8.bin"));
        uk.insert("lex".into(), file("uken/lex.bin"));
        uk.insert("srcvocab".into(), file("uken/src.spm"));
        uk.insert("trgvocab".into(), file("uken/trg.spm"));
        r.insert("uken".into(), uk);
        r
    }

    #[test]
    fn routes_directly_or_through_english() {
        let r = reg();
        assert_eq!(route(&r, "en", "ru"), Some(vec!["enru".into()]));
        assert_eq!(route(&r, "de", "ru"), Some(vec!["deen".into(), "enru".into()]));
        assert_eq!(route(&r, "uk", "de"), Some(vec!["uken".into(), "ende".into()]));
        assert_eq!(route(&r, "ja", "en"), None);
        assert_eq!(route(&r, "ru", "ru"), None);
    }

    #[test]
    fn models_carry_files_and_precision() {
        let r = reg();
        let m = models(&r, &["uken".into(), "enru".into()]).unwrap();
        assert_eq!(m[0].from, "uk");
        assert!(m[0].files.contains_key("srcvocab"));
        assert_eq!(m[0].config["gemm-precision"], "int8shiftAll");
        assert_eq!(m[1].to, "ru");
        assert!(m[1].config.get("gemm-precision").is_none());
    }

    #[test]
    fn foreign_hosts_are_refused() {
        let mut r = reg();
        r.get_mut("enru").unwrap().insert(
            "model".into(),
            serde_json::json!({"name": "https://evil.example/model.bin", "expectedSha256Hash": "a".repeat(64)}),
        );
        assert!(models(&r, &["enru".into()]).is_none());
    }

    #[test]
    fn language_codes() {
        assert_eq!(base_code("pt-BR").as_deref(), Some("pt"));
        assert_eq!(base_code("RU").as_deref(), Some("ru"));
        assert_eq!(base_code("Russian"), None);
        assert_eq!(base_code(""), None);
    }
}
