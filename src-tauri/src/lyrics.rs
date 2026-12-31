use std::fs;
use std::path::Path;

use regex::Regex;
use serde::Deserialize;

use crate::models::{LyricsCandidate, LyricsLine, LyricsSource};
use crate::paths::AppPaths;
use crate::youtube::{clean_title_for_lyrics, hidden_command};

#[derive(Debug, Clone)]
pub struct LyricsResolution {
    pub lines: Vec<LyricsLine>,
    pub source: LyricsSource,
    pub candidates: Vec<LyricsCandidate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibApiItem {
    id: i64,
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
}

pub fn parse_lrc(input: &str) -> Vec<LyricsLine> {
    let ts_re = Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").expect("valid regex");
    let mut lines = Vec::new();

    for raw_line in input.lines() {
        let mut timestamps = Vec::new();
        for caps in ts_re.captures_iter(raw_line) {
            let mins: f64 = caps[1].parse().unwrap_or(0.0);
            let secs: f64 = caps[2].parse().unwrap_or(0.0);
            let frac: f64 = match caps.get(3).map(|m| m.as_str()) {
                Some(f) if f.len() == 1 => f.parse::<f64>().unwrap_or(0.0) / 10.0,
                Some(f) if f.len() == 2 => f.parse::<f64>().unwrap_or(0.0) / 100.0,
                Some(f) => f.parse::<f64>().unwrap_or(0.0) / 1000.0,
                None => 0.0,
            };
            timestamps.push(mins * 60.0 + secs + frac);
        }
        if timestamps.is_empty() {
            continue;
        }
        let text = ts_re.replace_all(raw_line, "").trim().to_string();
        if text.is_empty() {
            continue;
        }
        for time_sec in timestamps {
            lines.push(LyricsLine {
                time_sec,
                text: text.clone(),
            });
        }
    }

    lines.sort_by(|a, b| {
        a.time_sec
            .partial_cmp(&b.time_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    lines
}

pub fn serialize_lrc(lines: &[LyricsLine]) -> String {
    let mut out = String::new();
    for line in lines {
        let t = line.time_sec.max(0.0);
        let mins = (t / 60.0).floor() as u64;
        let secs = t - (mins as f64) * 60.0;
        let whole_secs = secs.floor() as u64;
        let hundredths = ((secs - whole_secs as f64) * 100.0).round() as u64;
        let (mins, whole_secs, hundredths) = if hundredths >= 100 {
            let s = whole_secs + 1;
            if s >= 60 {
                (mins + 1, 0, 0)
            } else {
                (mins, s, 0)
            }
        } else {
            (mins, whole_secs, hundredths)
        };
        out.push_str(&format!(
            "[{:02}:{:02}.{:02}]{}\n",
            mins,
            whole_secs,
            hundredths,
            line.text.trim()
        ));
    }
    out
}

fn parse_hms_timestamp(ts: &str) -> Option<f64> {
    let cleaned = ts.trim().replace(',', ".");
    let parts: Vec<&str> = cleaned.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hh: f64 = h.parse().ok()?;
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = s.parse().ok()?;
            Some(hh * 3600.0 + mm * 60.0 + ss)
        }
        [m, s] => {
            let mm: f64 = m.parse().ok()?;
            let ss: f64 = s.parse().ok()?;
            Some(mm * 60.0 + ss)
        }
        _ => None,
    }
}

fn clean_subtitle_text(raw: &str) -> String {
    let tag_re = Regex::new(r"<[^>]+>").expect("valid regex");
    let no_tags = tag_re.replace_all(raw, "");
    let decoded = no_tags
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let ws_re = Regex::new(r"\s+").expect("valid regex");
    ws_re.replace_all(decoded.trim(), " ").trim().to_string()
}

pub fn parse_vtt_or_srt(input: &str) -> Vec<LyricsLine> {
    let cue_re = Regex::new(
        r"((?:\d{1,2}:)?\d{2}:\d{2}[.,]\d{3})\s*-->\s*((?:\d{1,2}:)?\d{2}:\d{2}[.,]\d{3})",
    )
    .expect("valid regex");

    let mut result: Vec<LyricsLine> = Vec::new();
    let mut current_start: Option<f64> = None;
    let mut buffer: Vec<String> = Vec::new();

    let flush = |start: &mut Option<f64>, buf: &mut Vec<String>, out: &mut Vec<LyricsLine>| {
        if let Some(time_sec) = start.take() {
            let joined = clean_subtitle_text(&buf.join(" "));
            buf.clear();
            if !joined.is_empty() {
                let duplicate = out
                    .last()
                    .map(|prev| prev.text.eq_ignore_ascii_case(&joined))
                    .unwrap_or(false);
                if !duplicate {
                    out.push(LyricsLine {
                        time_sec,
                        text: joined,
                    });
                }
            }
        } else {
            buf.clear();
        }
    };

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut current_start, &mut buffer, &mut result);
            continue;
        }
        if line.starts_with("WEBVTT")
            || line.starts_with("Kind:")
            || line.starts_with("Language:")
            || line.starts_with("NOTE")
        {
            continue;
        }
        if let Some(caps) = cue_re.captures(line) {
            flush(&mut current_start, &mut buffer, &mut result);
            current_start = parse_hms_timestamp(&caps[1]);
            continue;
        }
        // Ignore bare numeric SRT sequence counters before cue timestamp
        if current_start.is_none() && line.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if current_start.is_some() {
            buffer.push(line.to_string());
        }
    }
    flush(&mut current_start, &mut buffer, &mut result);

    result.sort_by(|a, b| {
        a.time_sec
            .partial_cmp(&b.time_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    result
}

pub fn select_best_lrclib_candidate(
    candidates: &[LyricsCandidate],
    target_duration_sec: Option<f64>,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;

    for (idx, cand) in candidates.iter().enumerate() {
        let has_synced = cand
            .synced_lyrics
            .as_deref()
            .map(|s| !parse_lrc(s).is_empty())
            .unwrap_or(false);
        if !has_synced {
            continue;
        }

        match (target_duration_sec, cand.duration_sec) {
            (Some(target), Some(dur)) => {
                let diff = (target - dur).abs();
                if diff <= 5.0 {
                    if best.map(|(_, b_diff)| diff < b_diff).unwrap_or(true) {
                        best = Some((idx, diff));
                    }
                }
            }
            (None, _) => {
                return Some(idx);
            }
            (Some(_), None) => {
                if best.is_none() {
                    best = Some((idx, 5.0));
                }
            }
        }
    }

    best.map(|(idx, _)| idx)
}

pub async fn fetch_lrclib_candidates(
    title: &str,
    channel: &str,
    _duration_sec: Option<f64>,
) -> Result<Vec<LyricsCandidate>, String> {
    let (parsed_artist, cleaned_track) = clean_title_for_lyrics(title);
    let query = match parsed_artist {
        Some(ref artist) => format!("{} {}", artist, cleaned_track),
        None if !channel.is_empty() && !channel.eq_ignore_ascii_case("YouTube") => {
            let clean_ch = channel.replace(" - Topic", "").replace("VEVO", "");
            format!("{} {}", clean_ch.trim(), cleaned_track)
        }
        None => cleaned_track.clone(),
    };

    let client = reqwest::Client::builder()
        .user_agent("Resenha-oke/0.1.0 (https://github.com/Gs-Toledo/resenha-oke)")
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| format!("Falha ao criar cliente LRCLIB: {}", e))?;

    let mut candidates = query_lrclib(&client, &query).await.unwrap_or_default();
    if candidates.is_empty() && query != cleaned_track {
        candidates = query_lrclib(&client, &cleaned_track)
            .await
            .unwrap_or_default();
    }

    Ok(candidates)
}

async fn query_lrclib(
    client: &reqwest::Client,
    q: &str,
) -> Result<Vec<LyricsCandidate>, String> {
    let resp = client
        .get("https://lrclib.net/api/search")
        .query(&[("q", q)])
        .send()
        .await
        .map_err(|e| format!("Erro na consulta LRCLIB: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("LRCLIB retornou status {}", resp.status()));
    }

    let items: Vec<LrclibApiItem> = resp
        .json()
        .await
        .map_err(|e| format!("Resposta inválida do LRCLIB: {}", e))?;

    Ok(items
        .into_iter()
        .filter(|i| i.synced_lyrics.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false))
        .take(8)
        .map(|i| LyricsCandidate {
            id: i.id,
            track_name: i.track_name.unwrap_or_else(|| "Desconhecida".into()),
            artist_name: i.artist_name.unwrap_or_else(|| "Desconhecido".into()),
            duration_sec: i.duration,
            synced_lyrics: i.synced_lyrics,
        })
        .collect())
}

pub fn transcribe_vocals_with_whisper(
    paths: &AppPaths,
    vocals_wav: &Path,
    work_dir: &Path,
) -> Result<Vec<LyricsLine>, String> {
    if !paths.whisper_cli_path().exists() || !paths.whisper_model_path().exists() {
        return Err("whisper.cpp ou modelo de voz não está instalado.".to_string());
    }
    fs::create_dir_all(work_dir)
        .map_err(|e| format!("Falha ao criar pasta temporária Whisper: {}", e))?;

    let wav_16k = work_dir.join("vocals_16k.wav");
    let mut ff = hidden_command(&paths.ffmpeg_path());
    ff.arg("-y")
        .arg("-i")
        .arg(vocals_wav)
        .arg("-ac")
        .arg("1")
        .arg("-ar")
        .arg("16000")
        .arg("-c:a")
        .arg("pcm_s16le")
        .arg(&wav_16k);

    let ff_out = ff
        .output()
        .map_err(|e| format!("Falha ao rodar FFmpeg para Whisper: {}", e))?;
    if !ff_out.status.success() || !wav_16k.exists() {
        return Err("FFmpeg não conseguiu preparar o áudio 16kHz para o Whisper.".to_string());
    }

    let out_prefix = work_dir.join("whisper_out");
    let mut wh = hidden_command(&paths.whisper_cli_path());
    wh.current_dir(paths.tools_dir())
        .arg("-m")
        .arg(paths.whisper_model_path())
        .arg("-f")
        .arg(&wav_16k)
        .arg("-l")
        .arg("auto")
        .arg("-osrt")
        .arg("-of")
        .arg(&out_prefix);

    let wh_out = wh
        .output()
        .map_err(|e| format!("Falha ao executar whisper-cli.exe: {}", e))?;
    if !wh_out.status.success() {
        let stderr = String::from_utf8_lossy(&wh_out.stderr);
        return Err(format!("Whisper falhou: {}", stderr.trim()));
    }

    let srt_path = work_dir.join("whisper_out.srt");
    let srt_text = fs::read_to_string(&srt_path)
        .map_err(|e| format!("Arquivo SRT gerado pelo Whisper não encontrado: {}", e))?;
    let _ = fs::remove_file(&wav_16k);
    let _ = fs::remove_file(&srt_path);

    Ok(parse_vtt_or_srt(&srt_text))
}

pub async fn resolve_lyrics_cascade(
    paths: &AppPaths,
    title: &str,
    channel: &str,
    duration_sec: Option<f64>,
    youtube_vtt: Option<&Path>,
    vocals_wav: &Path,
    work_dir: &Path,
) -> LyricsResolution {
    // 1. LRCLIB online lookup
    let candidates = fetch_lrclib_candidates(title, channel, duration_sec)
        .await
        .unwrap_or_default();

    if let Some(best_idx) = select_best_lrclib_candidate(&candidates, duration_sec) {
        if let Some(ref synced) = candidates[best_idx].synced_lyrics {
            let lines = parse_lrc(synced);
            if !lines.is_empty() {
                return LyricsResolution {
                    lines,
                    source: LyricsSource::Lrclib,
                    candidates,
                };
            }
        }
    }

    // 2. YouTube captions (VTT/SRT)
    if let Some(sub_path) = youtube_vtt {
        if let Ok(raw_sub) = fs::read_to_string(sub_path) {
            let lines = parse_vtt_or_srt(&raw_sub);
            if !lines.is_empty() {
                return LyricsResolution {
                    lines,
                    source: LyricsSource::YouTubeCaptions,
                    candidates,
                };
            }
        }
    }

    // 3. Local AI fallback (whisper-cli.exe on isolated vocals)
    let paths_clone = paths.clone();
    let vocals_clone = vocals_wav.to_path_buf();
    let work_clone = work_dir.to_path_buf();
    let whisper_res = tokio::task::spawn_blocking(move || {
        transcribe_vocals_with_whisper(&paths_clone, &vocals_clone, &work_clone)
    })
    .await
    .ok()
    .and_then(|r| r.ok());

    if let Some(lines) = whisper_res {
        if !lines.is_empty() {
            return LyricsResolution {
                lines,
                source: LyricsSource::Whisper,
                candidates,
            };
        }
    }

    LyricsResolution {
        lines: Vec::new(),
        source: LyricsSource::None,
        candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_lrc_multi_timestamp_sorts_chronologically() {
        let raw = "[01:05.50][00:12.25]Refrão\n[00:30.00]Verso\n[00:40.00]   \n";
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 3);
        assert!((lines[0].time_sec - 12.25).abs() < 0.01);
        assert_eq!(lines[0].text, "Refrão");
        assert!((lines[1].time_sec - 30.0).abs() < 0.01);
        assert_eq!(lines[1].text, "Verso");
        assert!((lines[2].time_sec - 65.50).abs() < 0.01);
        assert_eq!(lines[2].text, "Refrão");
    }

    #[test]
    fn test_parse_vtt_strips_html_tags_and_deduplicates_consecutive() {
        let vtt = "WEBVTT\nKind: captions\nLanguage: pt\n\n00:00:01.200 --> 00:00:03.500\n<00:00:01.500><c>Olá</c> mundo\n\n00:00:03.500 --> 00:00:05.000\nOlá mundo\n\n00:00:05.500 --> 00:00:08.000\nSegunda linha &amp; teste\n";
        let lines = parse_vtt_or_srt(vtt);
        assert_eq!(lines.len(), 2);
        assert!((lines[0].time_sec - 1.2).abs() < 0.01);
        assert_eq!(lines[0].text, "Olá mundo");
        assert!((lines[1].time_sec - 5.5).abs() < 0.01);
        assert_eq!(lines[1].text, "Segunda linha & teste");
    }

    #[test]
    fn test_select_best_lrclib_candidate_rejects_over_5s_mismatch() {
        let candidates = vec![
            LyricsCandidate {
                id: 1,
                track_name: "Evidências".into(),
                artist_name: "Chitãozinho & Xororó".into(),
                duration_sec: Some(240.0),
                synced_lyrics: Some("[00:10.00]Quando eu digo".into()),
            },
            LyricsCandidate {
                id: 2,
                track_name: "Evidências (Curta)".into(),
                artist_name: "Outro".into(),
                duration_sec: Some(195.0),
                synced_lyrics: Some("[00:05.00]Outra".into()),
            },
        ];
        assert_eq!(select_best_lrclib_candidate(&candidates, Some(238.0)), Some(0));
        assert_eq!(select_best_lrclib_candidate(&candidates, Some(215.0)), None);
    }

    #[test]
    fn test_serialize_and_reparse_lrc_roundtrip() {
        let orig = vec![
            LyricsLine {
                time_sec: 12.34,
                text: "Primeira linha".into(),
            },
            LyricsLine {
                time_sec: 125.78,
                text: "Segunda linha".into(),
            },
        ];
        let lrc = serialize_lrc(&orig);
        let parsed = parse_lrc(&lrc);
        assert_eq!(parsed.len(), 2);
        assert!((parsed[0].time_sec - 12.34).abs() < 0.02);
        assert_eq!(parsed[0].text, "Primeira linha");
        assert!((parsed[1].time_sec - 125.78).abs() < 0.02);
        assert_eq!(parsed[1].text, "Segunda linha");
    }
}
