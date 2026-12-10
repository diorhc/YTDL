//! Translate a transcript into another language, keeping subtitle timings:
//! each segment's text is translated, start/end stay as is. The result is
//! saved as a new transcript ("Title [ES]") so both versions can be exported
//! as SRT/VTT or embedded into a video.
//!
//! Engines (setting `translate_provider`):
//! - `auto` (default): OpenAI when an API key is set; otherwise offline
//!   (Bergamot in the webview, see `offline_translate`) when the language
//!   pair has models; otherwise Google Translate's free web endpoint.
//! - `openai`, `offline`, `free`: only that engine.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::db::Database;
use crate::subtitles::Segment;

/// Lines per request and a soft character budget, so a long video becomes
/// several small requests whose answers can be checked line by line.
const BATCH_LINES: usize = 40;
const BATCH_CHARS: usize = 6000;
const DEFAULT_MODEL: &str = "gpt-4o-mini";

/// Groups line indexes into batches of at most `BATCH_LINES` lines and about
/// `BATCH_CHARS` characters (a single long line still gets its own batch).
pub fn batches(lines: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = 0;
    for (i, line) in lines.iter().enumerate() {
        let full = i - start >= BATCH_LINES || (chars + line.len() > BATCH_CHARS && i > start);
        if full {
            out.push(start..i);
            start = i;
            chars = 0;
        }
        chars += line.len();
    }
    if start < lines.len() {
        out.push(start..lines.len());
    }
    out
}

/// Reads `{"lines": [...]}` from the model's answer; the count must match.
pub fn parse_lines(answer: &str, expected: usize) -> Result<Vec<String>, String> {
    let v: serde_json::Value = serde_json::from_str(answer.trim())
        .map_err(|_| "translation_bad_answer".to_string())?;
    let lines: Vec<String> = v
        .get("lines")
        .and_then(|l| l.as_array())
        .ok_or("translation_bad_answer")?
        .iter()
        .map(|x| x.as_str().unwrap_or("").to_string())
        .collect();
    if lines.len() != expected {
        return Err("translation_bad_answer".into());
    }
    Ok(lines)
}

async fn translate_batch(
    client: &reqwest::Client,
    api_key: &str,
    model: &str,
    language: &str,
    lines: &[String],
) -> Result<Vec<String>, String> {
    let numbered = serde_json::json!({ "lines": lines }).to_string();
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "response_format": { "type": "json_object" },
        "messages": [
            {
                "role": "system",
                "content": format!(
                    "You translate video subtitles into {language}. Translate every \
                     string in \"lines\" into natural {language}, keeping the order and \
                     the number of strings exactly the same: one output string per \
                     input string, never merge or split lines. Keep names, numbers and \
                     tone. Reply only with JSON: {{\"lines\": [...]}}."
                ),
            },
            { "role": "user", "content": numbered }
        ]
    });
    let resp = client
        .post("https://api.openai.com/v1/chat/completions")
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = resp.status();
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let msg = json["error"]["message"].as_str().unwrap_or("request failed");
        return Err(format!("OpenAI {}: {}", status.as_u16(), msg));
    }
    let answer = json["choices"][0]["message"]["content"].as_str().unwrap_or("");
    parse_lines(answer, lines.len())
}

/// Google Translate language code for one of ours (`pt-br`, `zh-cn` …).
pub fn google_code(code: &str) -> String {
    match code {
        "pt-br" => "pt".into(),
        "zh-cn" => "zh-CN".into(),
        "zh-tw" => "zh-TW".into(),
        other => other.into(),
    }
}

/// Joins the translated pieces of a `translate_a/single` answer
/// (`[[["Hola\n","Hello\n",…],["Adiós","Bye",…]],…]`).
pub fn parse_google_answer(json: &serde_json::Value) -> Option<String> {
    let parts = json.get(0)?.as_array()?;
    let mut out = String::new();
    for p in parts {
        if let Some(s) = p.get(0).and_then(|s| s.as_str()) {
            out.push_str(s);
        }
    }
    Some(out)
}

async fn google_translate(client: &reqwest::Client, code: &str, text: &str) -> Result<String, String> {
    let resp = client
        .post("https://translate.googleapis.com/translate_a/single")
        .query(&[("client", "gtx"), ("sl", "auto"), ("tl", code), ("dt", "t")])
        .form(&[("q", text)])
        .send()
        .await
        .map_err(|e| format!("network: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Google Translate {}", status.as_u16()));
    }
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    parse_google_answer(&json).ok_or_else(|| "translation_bad_answer".to_string())
}

/// Free engine: the whole batch in one request (lines joined by newlines,
/// which Google keeps); line by line if the answer comes back reflowed.
async fn translate_batch_free(
    client: &reqwest::Client,
    code: &str,
    lines: &[String],
) -> Result<Vec<String>, String> {
    let joined = lines.iter().map(|l| l.replace('\n', " ")).collect::<Vec<_>>().join("\n");
    let answer = google_translate(client, code, &joined).await?;
    let split: Vec<String> = answer.trim_end_matches('\n').split('\n').map(|s| s.trim().to_string()).collect();
    if split.len() == lines.len() {
        return Ok(split);
    }
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        out.push(google_translate(client, code, line).await?.trim().to_string());
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    Ok(out)
}

/// Which engine translates.
enum Engine {
    OpenAi { api_key: String, model: String },
    Free,
}

impl Engine {
    async fn batch(
        &self,
        client: &reqwest::Client,
        language: &str,
        code: &str,
        lines: &[String],
    ) -> Result<Vec<String>, String> {
        match self {
            Engine::OpenAi { api_key, model } => translate_batch(client, api_key, model, language, lines).await,
            Engine::Free => translate_batch_free(client, &google_code(code), lines).await,
        }
    }
}

/// `auto` uses OpenAI when a key is set; `openai` requires one; `free` never
/// sends anything to OpenAI.
fn pick_engine(provider: &str, api_key: &str, model: String) -> Result<Engine, String> {
    let has_key = !api_key.trim().is_empty();
    match provider.trim() {
        "free" => Ok(Engine::Free),
        "offline" => Err("offline_unsupported".into()),
        "openai" if !has_key => Err("no_api_key".into()),
        "openai" => Ok(Engine::OpenAi { api_key: api_key.to_string(), model }),
        _ if has_key => Ok(Engine::OpenAi { api_key: api_key.to_string(), model }),
        _ => Ok(Engine::Free),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationStarted {
    pub id: String,
    pub title: String,
    pub source: String,
    /// Set when the webview must translate (offline engine).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offline: Option<OfflineJob>,
}

/// Work for the offline translator in the webview: the models to load and
/// the lines to translate (blank lines stay blank).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineJob {
    pub models: Vec<crate::offline_translate::OfflineModel>,
    pub lines: Vec<String>,
}

/// Starts translating transcript `id` into `language` (an English language
/// name such as "Spanish"; `code` like "es" labels the copy). Returns the new
/// transcript at once; progress arrives as "transcription-progress" events.
#[tauri::command]
pub async fn translate_transcript(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    id: String,
    language: String,
    code: String,
) -> Result<TranslationStarted, String> {
    let code = code.trim().to_lowercase();
    if language.trim().is_empty() || code.is_empty() || code.len() > 12 {
        return Err("bad_language".into());
    }
    let (api_key, model, provider, content, source_language) = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let key = db_lock.get_setting("openai_api_key").ok().flatten().unwrap_or_default();
        let provider = db_lock.get_setting("translate_provider").ok().flatten().unwrap_or_default();
        let model = db_lock
            .get_setting("openai_translate_model")
            .ok()
            .flatten()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_MODEL.to_string());
        let content = db_lock
            .get_transcript_content(&id)
            .map_err(|e| e.to_string())?
            .ok_or("not_found")?;
        let source_language = db_lock.get_transcript_language(&id);
        (key, model, provider, content, source_language)
    };
    let provider = provider.trim().to_string();
    let wants_offline = provider == "offline"
        || ((provider.is_empty() || provider == "auto") && api_key.trim().is_empty());
    let offline_models = match (&source_language, wants_offline) {
        (Some(from), true) => crate::offline_translate::plan(&app, from, &code).await,
        _ => None,
    };
    let engine = match offline_models {
        Some(_) => None,
        None => Some(pick_engine(&provider, &api_key, model)?),
    };
    let (source, title, text, segments_json) = content;
    let segments: Vec<Segment> = serde_json::from_str(&segments_json).unwrap_or_default();
    if segments.is_empty() && text.trim().is_empty() {
        return Err("empty".into());
    }

    let new_id = uuid::Uuid::new_v4().to_string();
    let new_title = format!("{} [{}]", title, code.to_uppercase());
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock.insert_transcript(&new_id, &source, &new_title).map_err(|e| e.to_string())?;
        let _ = db_lock.update_transcript_status(&new_id, "processing", 0.0);
    }

    let Some(engine) = engine else {
        let models = offline_models.unwrap_or_default();
        return Ok(TranslationStarted {
            id: new_id,
            title: new_title,
            source,
            offline: Some(OfflineJob { models, lines: source_lines(&text, &segments) }),
        });
    };

    let db = db.inner().clone();
    let task_id = new_id.clone();
    tokio::spawn(async move {
        let result = run(&app, &task_id, &engine, &language, &code, &text, &segments).await;
        complete(&app, &db, &task_id, &code, result);
    });

    Ok(TranslationStarted { id: new_id, title: new_title, source, offline: None })
}

/// Saves a finished (or failed) translation and tells the UI.
fn complete(
    app: &AppHandle,
    db: &Arc<Mutex<Database>>,
    task_id: &str,
    code: &str,
    result: Result<(String, Vec<Segment>), String>,
) {
    match result {
        Ok((text, segments)) => {
            let seg_json = if segments.is_empty() {
                String::new()
            } else {
                serde_json::to_string(&segments).unwrap_or_default()
            };
            if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_transcript_complete(task_id, &text, code, &seg_json);
            }
            let _ = app.emit(
                "transcription-progress",
                serde_json::json!({
                    "id": task_id, "progress": 100.0, "status": "completed",
                    "text": text, "language": code, "hasSegments": !segments.is_empty()
                }),
            );
        }
        Err(e) => {
            if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_transcript_error(task_id, &e);
            }
            let _ = app.emit(
                "transcription-progress",
                serde_json::json!({ "id": task_id, "progress": 0.0, "status": "error", "error": e }),
            );
        }
    }
}

/// Progress of an offline translation running in the webview.
#[tauri::command]
pub fn offline_translation_progress(app: AppHandle, id: String, progress: f64) {
    let _ = app.emit(
        "transcription-progress",
        serde_json::json!({ "id": id, "progress": progress.clamp(0.0, 99.0), "status": "processing" }),
    );
}

/// The webview finished an offline translation of `source_id` into the
/// copy `id`: `lines` match the job's lines one to one, or `error` says why not.
#[tauri::command]
pub fn finish_offline_translation(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    id: String,
    source_id: String,
    code: String,
    lines: Option<Vec<String>>,
    error: Option<String>,
) -> Result<(), String> {
    let code = code.trim().to_lowercase();
    let result = match (lines, error) {
        (_, Some(e)) => Err(e),
        (None, None) => Err("translation_bad_answer".into()),
        (Some(lines), None) => {
            let (_, _, text, segments_json) = db
                .lock()
                .map_err(|e| e.to_string())?
                .get_transcript_content(&source_id)
                .map_err(|e| e.to_string())?
                .ok_or("not_found")?;
            let segments: Vec<Segment> = serde_json::from_str(&segments_json).unwrap_or_default();
            if lines.len() != source_lines(&text, &segments).len() {
                Err("translation_bad_answer".into())
            } else {
                Ok(assemble(&segments, lines))
            }
        }
    };
    complete(&app, db.inner(), &id, &code, result);
    Ok(())
}

/// What gets translated: subtitle segments one by one, or plain text by line.
fn source_lines(text: &str, segments: &[Segment]) -> Vec<String> {
    if segments.is_empty() {
        text.lines().map(str::to_string).collect()
    } else {
        segments.iter().map(|s| s.text.clone()).collect()
    }
}

/// Puts translated lines back on the original timings.
fn assemble(segments: &[Segment], out: Vec<String>) -> (String, Vec<Segment>) {
    if segments.is_empty() {
        (out.join("\n"), Vec::new())
    } else {
        let translated: Vec<Segment> = segments
            .iter()
            .zip(out)
            .map(|(s, text)| Segment { start: s.start, end: s.end, text })
            .collect();
        let text = translated.iter().map(|s| s.text.trim()).collect::<Vec<_>>().join(" ");
        (text, translated)
    }
}

async fn run(
    app: &AppHandle,
    id: &str,
    engine: &Engine,
    language: &str,
    code: &str,
    text: &str,
    segments: &[Segment],
) -> Result<(String, Vec<Segment>), String> {
    // Subtitles translate segment by segment; plain text paragraph by paragraph.
    let lines = source_lines(text, segments);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;

    let plan = batches(&lines);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    for (n, range) in plan.iter().enumerate() {
        let chunk = &lines[range.clone()];
        // Blank lines need no translation and confuse the line count.
        let (idx, todo): (Vec<usize>, Vec<String>) = chunk
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| (i, l.clone()))
            .unzip();
        let mut translated = chunk.to_vec();
        if !todo.is_empty() {
            let mut attempt = engine.batch(&client, language, code, &todo).await;
            if attempt.is_err() {
                attempt = engine.batch(&client, language, code, &todo).await;
            }
            for (i, line) in idx.into_iter().zip(attempt?) {
                translated[i] = line;
            }
        }
        out.extend(translated);
        let _ = app.emit(
            "transcription-progress",
            serde_json::json!({
                "id": id,
                "progress": ((n + 1) as f64 / plan.len() as f64 * 100.0).min(99.0),
                "status": "processing"
            }),
        );
    }

    Ok(assemble(segments, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_respect_line_and_char_limits() {
        let lines: Vec<String> = (0..95).map(|i| format!("line {i}")).collect();
        let b = batches(&lines);
        assert_eq!(b, vec![0..40, 40..80, 80..95]);

        let long = vec!["x".repeat(5000), "y".repeat(5000), "z".into()];
        assert_eq!(batches(&long), vec![0..1, 1..3]);
        assert!(batches(&[]).is_empty());
    }

    #[test]
    fn google_answers_and_codes() {
        let json = serde_json::json!([[["Hola\n", "Hello\n", null], ["Adiós", "Bye", null]], null, "en"]);
        assert_eq!(parse_google_answer(&json).as_deref(), Some("Hola\nAdiós"));
        assert_eq!(parse_google_answer(&serde_json::json!({})), None);
        assert_eq!(google_code("pt-br"), "pt");
        assert_eq!(google_code("zh-cn"), "zh-CN");
        assert_eq!(google_code("ru"), "ru");
    }

    #[test]
    fn engine_follows_key_and_setting() {
        let m = || "gpt".to_string();
        assert!(matches!(pick_engine("", "", m()), Ok(Engine::Free)));
        assert!(matches!(pick_engine("auto", "sk-1", m()), Ok(Engine::OpenAi { .. })));
        assert!(matches!(pick_engine("free", "sk-1", m()), Ok(Engine::Free)));
        assert_eq!(pick_engine("openai", " ", m()).err().as_deref(), Some("no_api_key"));
        assert_eq!(pick_engine("offline", "sk-1", m()).err().as_deref(), Some("offline_unsupported"));
    }

    #[test]
    fn translated_lines_keep_timings() {
        let segs = vec![
            Segment { start: 0.0, end: 1.5, text: "Hello".into() },
            Segment { start: 1.5, end: 3.0, text: "World".into() },
        ];
        assert_eq!(source_lines("ignored", &segs), ["Hello", "World"]);
        let (text, out) = assemble(&segs, vec!["Привет".into(), "мир".into()]);
        assert_eq!(text, "Привет мир");
        assert_eq!((out[1].start, out[1].end, out[1].text.as_str()), (1.5, 3.0, "мир"));
        assert_eq!(source_lines("a\nb", &[]), ["a", "b"]);
        assert_eq!(assemble(&[], vec!["x".into(), "y".into()]).0, "x\ny");
    }

    #[test]
    fn answers_must_keep_the_line_count() {
        assert_eq!(parse_lines(r#"{"lines":["Hola","Adiós"]}"#, 2).unwrap(), ["Hola", "Adiós"]);
        assert!(parse_lines(r#"{"lines":["Hola"]}"#, 2).is_err());
        assert!(parse_lines("not json", 1).is_err());
    }
}
