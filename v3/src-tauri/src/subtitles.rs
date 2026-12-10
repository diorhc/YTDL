//! Timed transcript segments and the subtitle formats built from them.
//!
//! whisper.cpp writes an `.srt` next to its `.txt`; the OpenAI API returns
//! segments in `verbose_json`. Both become `Segment`s, stored with the
//! transcript, so it can be exported as SRT / VTT / text at any time.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// Seconds from the start.
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// "00:01:02,345" or "00:01:02.345" → seconds.
fn parse_timestamp(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec) = match parts.as_slice() {
        [h, m, sec] => (h.parse::<f64>().ok()?, m.parse::<f64>().ok()?, sec.parse::<f64>().ok()?),
        [m, sec] => (0.0, m.parse::<f64>().ok()?, sec.parse::<f64>().ok()?),
        _ => return None,
    };
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// Parses SRT (and the cue part of VTT) into segments; bad cues are skipped.
pub fn parse_srt(text: &str) -> Vec<Segment> {
    let normalized = text.replace("\r\n", "\n");
    let mut out = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        let Some(time_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let mut times = lines[time_idx].split("-->");
        let (Some(a), Some(b)) = (times.next(), times.next()) else {
            continue;
        };
        // VTT may add cue settings after the end time ("00:01.000 align:start").
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (parse_timestamp(a), parse_timestamp(b)) else {
            continue;
        };
        let body = lines[time_idx + 1..].join(" ").trim().to_string();
        if !body.is_empty() {
            out.push(Segment { start, end, text: body });
        }
    }
    out
}

/// Segments from an OpenAI `verbose_json` transcription response.
pub fn segments_from_openai(json: &serde_json::Value) -> Vec<Segment> {
    json["segments"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let text = s["text"].as_str()?.trim().to_string();
                    if text.is_empty() {
                        return None;
                    }
                    Some(Segment { start: s["start"].as_f64()?, end: s["end"].as_f64()?, text })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn fmt_time(secs: f64, sep: char) -> String {
    let total_ms = (secs.max(0.0) * 1000.0).round() as u64;
    let (h, rem) = (total_ms / 3_600_000, total_ms % 3_600_000);
    let (m, rem) = (rem / 60_000, rem % 60_000);
    let (s, ms) = (rem / 1000, rem % 1000);
    format!("{:02}:{:02}:{:02}{}{:03}", h, m, s, sep, ms)
}

pub fn to_srt(segments: &[Segment]) -> String {
    let mut out = String::new();
    for (i, s) in segments.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            fmt_time(s.start, ','),
            fmt_time(s.end, ','),
            s.text
        ));
    }
    out
}

pub fn to_vtt(segments: &[Segment]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for s in segments {
        out.push_str(&format!("{} --> {}\n{}\n\n", fmt_time(s.start, '.'), fmt_time(s.end, '.'), s.text));
    }
    out
}

/// Plain text with a timestamp per paragraph, for reading and quoting.
pub fn to_timed_text(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(|s| {
            let t = s.start.max(0.0) as u64;
            format!("[{:02}:{:02}:{:02}] {}", t / 3600, (t % 3600) / 60, t % 60, s.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\r\n00:00:00,000 --> 00:00:02,500\r\n Hello there.\r\n\r\n2\r\n00:00:02,500 --> 00:01:05,040\r\nSecond line\r\nwraps here\r\n\r\n";

    #[test]
    fn parses_whisper_srt() {
        let s = parse_srt(SRT);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0], Segment { start: 0.0, end: 2.5, text: "Hello there.".into() });
        assert!((s[1].end - 65.04).abs() < 1e-9);
        assert_eq!(s[1].text, "Second line wraps here");
    }

    #[test]
    fn round_trips_srt_and_writes_vtt() {
        let s = parse_srt(SRT);
        assert_eq!(parse_srt(&to_srt(&s)), s);
        let vtt = to_vtt(&s);
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:02.500\nHello there."));
        assert_eq!(parse_srt(&vtt), s);
        assert_eq!(to_timed_text(&s).lines().nth(1), Some("[00:00:02] Second line wraps here"));
    }

    #[test]
    fn reads_openai_segments() {
        let json = serde_json::json!({"text": "a b", "segments": [
            {"start": 0.0, "end": 1.2, "text": " a"},
            {"start": 1.2, "end": 2.0, "text": "  "},
            {"start": 2.0, "end": 3.4, "text": "b"}
        ]});
        let s = segments_from_openai(&json);
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].text, "b");
        assert!(segments_from_openai(&serde_json::json!({"text": "x"})).is_empty());
    }
}
