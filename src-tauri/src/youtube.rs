use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use regex::Regex;
use serde_json::Value;

use crate::models::SearchResult;
use crate::paths::AppPaths;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone)]
pub struct DownloadedMedia {
    pub audio_wav: PathBuf,
    pub video_mp4: Option<PathBuf>,
    pub subtitles_vtt: Option<PathBuf>,
}

pub fn hidden_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Runs a subprocess while polling `cancel` every 50 ms, killing the child immediately on cancellation.
pub fn run_command_cancellable(
    cmd: &mut Command,
    cancel: Option<&AtomicBool>,
) -> Result<Output, String> {
    if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
        return Err("CANCELLED".to_string());
    }

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Não foi possível iniciar processo auxiliar: {}", e))?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let status = loop {
        if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_handle.join();
            let _ = err_handle.join();
            return Err("CANCELLED".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Erro aguardando processo auxiliar: {}", e));
            }
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

pub fn extract_youtube_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let patterns = [
        r"(?i)^(?:https?://)?(?:www\.|m\.|music\.)?youtube\.com/watch\?(?:[^#\s]*&)?v=([A-Za-z0-9_-]{11})(?:$|[&#?/])",
        r"(?i)^(?:https?://)?(?:www\.)?youtu\.be/([A-Za-z0-9_-]{11})(?:$|[&#?/])",
        r"(?i)^(?:https?://)?(?:www\.|m\.)?youtube\.com/shorts/([A-Za-z0-9_-]{11})(?:$|[&#?/])",
        r"(?i)^(?:https?://)?(?:www\.)?youtube\.com/embed/([A-Za-z0-9_-]{11})(?:$|[&#?/])",
        r"(?i)^(?:https?://)?(?:www\.)?youtube\.com/live/([A-Za-z0-9_-]{11})(?:$|[&#?/])",
    ];

    for pat in patterns {
        if let Ok(re) = Regex::new(pat) {
            if let Some(caps) = re.captures(trimmed) {
                if let Some(m) = caps.get(1) {
                    return Some(m.as_str().to_string());
                }
            }
        }
    }
    None
}

pub fn is_likely_karaoke(title: &str) -> bool {
    let lower = title.to_lowercase();
    let markers = [
        "karaoke",
        "karaokê",
        "playback",
        "instrumental",
        "sing along",
        "sem voz",
        "versão karaokê",
        "versao karaoke",
    ];
    markers.iter().any(|m| lower.contains(m))
}

fn strip_unbracketed_suffix(s: &str) -> String {
    let suffix_re = Regex::new(
        r"(?i)(?:\s*[-–—|]\s*(?:clipe oficial|v[ií]deo oficial|official music video|official video|official audio|ao vivo|lyric video|letra|dvd|ac[uú]stico|hd|4k|remastered))+?\s*$",
    )
    .expect("valid regex");
    let feat_re = Regex::new(r"(?i)\s+\b(?:feat\.?|ft\.?)\b.*$").expect("valid regex");
    let step1 = suffix_re.replace_all(s.trim(), "");
    let step2 = feat_re.replace_all(step1.trim(), "");
    step2.trim().to_string()
}

pub fn clean_title_for_lyrics(title: &str) -> (Option<String>, String) {
    let bracket_re = Regex::new(
        r"(?i)[\(\[\{][^\)\]\}]*\b(official|oficial|video|v[ií]deo|clipe|audio|[aá]udio|lyric|lyrics|letra|hd|4k|remaster|remastered|ao vivo|live|dvd|ac[uú]stico|acoustic|karaoke|karaok[eê]|playback|hq|explicit|feat|ft)\b[^\)\]\}]*[\)\]\}]",
    )
    .expect("valid regex");
    let cleaned = bracket_re.replace_all(title, " ");

    let ws_re = Regex::new(r"\s+").expect("valid regex");
    let normalized = strip_unbracketed_suffix(&ws_re.replace_all(cleaned.trim(), " "));

    for sep in [" - ", " – ", " — ", " | "] {
        if let Some((left, right)) = normalized.split_once(sep) {
            let artist = strip_unbracketed_suffix(left);
            let track = strip_unbracketed_suffix(right);
            if !artist.is_empty() && !track.is_empty() {
                return (Some(artist), track);
            }
        }
    }

    (None, normalized)
}

pub fn classify_yt_dlp_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("confirm your age") || lower.contains("age-restricted") {
        return "Este vídeo tem restrição de idade no YouTube. Se quiser liberá-lo, importe um arquivo cookies.txt nas Configurações.".to_string();
    }
    if lower.contains("not a bot") || lower.contains("sign in to confirm") {
        return "O YouTube pediu verificação anti-bot para este vídeo. Importe um arquivo cookies.txt nas Configurações ou tente atualizar o yt-dlp.".to_string();
    }
    if lower.contains("video unavailable") || lower.contains("private video") {
        return "Este vídeo está indisponível ou privado no YouTube.".to_string();
    }
    let last_err = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Erro desconhecido ao acessar o YouTube.");
    format!("Falha ao acessar o YouTube: {}", last_err.trim())
}

fn apply_common_yt_dlp_args(cmd: &mut Command, paths: &AppPaths, cookies: Option<&Path>) {
    cmd.arg("--no-warnings")
        .arg("--ffmpeg-location")
        .arg(paths.tools_dir());
    if let Some(cookie_path) = cookies {
        if cookie_path.exists() {
            cmd.arg("--cookies").arg(cookie_path);
        }
    }
}

pub fn search_or_resolve(
    paths: &AppPaths,
    query: &str,
    cookies: Option<&Path>,
) -> Result<Vec<SearchResult>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let mut cmd = hidden_command(&paths.yt_dlp_path());
    apply_common_yt_dlp_args(&mut cmd, paths, cookies);

    if let Some(video_id) = extract_youtube_id(trimmed) {
        cmd.arg("--no-playlist")
            .arg("--dump-json")
            .arg(format!("https://www.youtube.com/watch?v={}", video_id));
    } else {
        cmd.arg("--flat-playlist")
            .arg("--dump-json")
            .arg(format!("ytsearch10:{}", trimmed));
    }

    let output = cmd
        .output()
        .map_err(|e| format!("Não foi possível executar yt-dlp.exe: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_yt_dlp_error(&stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(video_id) = val.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Sem título")
            .to_string();
        let channel = val
            .get("channel")
            .or_else(|| val.get("uploader"))
            .and_then(|v| v.as_str())
            .unwrap_or("YouTube")
            .to_string();
        let duration_sec = val.get("duration").and_then(|v| v.as_f64());
        let thumbnail_url = val
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                val.get("thumbnails")
                    .and_then(|arr| arr.as_array())
                    .and_then(|arr| arr.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|u| u.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", video_id));
        let suggested_karaoke = is_likely_karaoke(&title);

        results.push(SearchResult {
            video_id: video_id.to_string(),
            title,
            channel,
            duration_sec,
            thumbnail_url,
            suggested_karaoke,
        });
    }

    Ok(results)
}

pub fn download_karaoke_video(
    paths: &AppPaths,
    video_id: &str,
    out_dir: &Path,
    cookies: Option<&Path>,
    cancel: Option<&AtomicBool>,
) -> Result<PathBuf, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Falha ao criar pasta de saída {:?}: {}", out_dir, e))?;

    let target_mp4 = out_dir.join("video.mp4");
    let _ = fs::remove_file(&target_mp4);

    let url = format!("https://www.youtube.com/watch?v={}", video_id);
    let mut cmd = hidden_command(&paths.yt_dlp_path());
    apply_common_yt_dlp_args(&mut cmd, paths, cookies);
    cmd.arg("--no-playlist")
        .arg("-f")
        .arg("bestvideo[height<=720][vcodec^=avc1]+bestaudio[ext=m4a]/best[height<=720][ext=mp4]/best[height<=720]/best")
        .arg("--merge-output-format")
        .arg("mp4")
        .arg("-o")
        .arg(&target_mp4)
        .arg(&url);

    let output = run_command_cancellable(&mut cmd, cancel)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_yt_dlp_error(&stderr));
    }

    if !target_mp4.exists() {
        return Err("Download concluído, mas video.mp4 não foi encontrado.".to_string());
    }

    Ok(target_mp4)
}

pub fn download_normal_media(
    paths: &AppPaths,
    video_id: &str,
    out_dir: &Path,
    download_video: bool,
    cookies: Option<&Path>,
    cancel: Option<&AtomicBool>,
) -> Result<DownloadedMedia, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Falha ao criar pasta de trabalho {:?}: {}", out_dir, e))?;

    let url = format!("https://www.youtube.com/watch?v={}", video_id);
    let audio_wav = out_dir.join("source_44k.wav");
    let raw_media_template = out_dir.join("raw_media.%(ext)s");
    let video_mp4_target = out_dir.join("video.mp4");

    // 1. Download media cleanly without subtitle failures aborting the song
    let mut cmd = hidden_command(&paths.yt_dlp_path());
    apply_common_yt_dlp_args(&mut cmd, paths, cookies);
    cmd.arg("--no-playlist");

    if download_video {
        cmd.arg("-f")
            .arg("bestvideo[height<=720][vcodec^=avc1]+bestaudio[ext=m4a]/best[height<=720][ext=mp4]/best[height<=720]/best")
            .arg("--merge-output-format")
            .arg("mp4")
            .arg("-o")
            .arg(&video_mp4_target);
    } else {
        cmd.arg("-f")
            .arg("bestaudio/best")
            .arg("-o")
            .arg(&raw_media_template);
    }
    cmd.arg(&url);

    let output = run_command_cancellable(&mut cmd, cancel)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_yt_dlp_error(&stderr));
    }

    let source_media = if download_video && video_mp4_target.exists() {
        video_mp4_target.clone()
    } else {
        find_first_file_with_prefix(out_dir, "raw_media.")
            .ok_or_else(|| "Arquivo de mídia baixado não encontrado.".to_string())?
    };

    // 2. Best-effort subtitle fetch with explicit language codes (never fails media download on HTTP 429)
    let sub_dir = out_dir.join("subs");
    let _ = fs::create_dir_all(&sub_dir);
    let mut sub_cmd = hidden_command(&paths.yt_dlp_path());
    apply_common_yt_dlp_args(&mut sub_cmd, paths, cookies);
    sub_cmd
        .arg("--no-playlist")
        .arg("--skip-download")
        .arg("--ignore-errors")
        .arg("--write-subs")
        .arg("--write-auto-subs")
        .arg("--sub-langs")
        .arg("pt-BR,pt,pt-PT,en,en-US")
        .arg("--sub-format")
        .arg("vtt/srt/best")
        .arg("-o")
        .arg(sub_dir.join("sub.%(ext)s"))
        .arg(&url);
    let _ = run_command_cancellable(&mut sub_cmd, cancel);
    if cancel.map(|c| c.load(Ordering::SeqCst)).unwrap_or(false) {
        return Err("CANCELLED".to_string());
    }
    let subtitles_vtt = pick_best_subtitle_file(&sub_dir);

    // 3. Convert audio to exact 44100 Hz stereo 16-bit PCM WAV for MDX-Net
    let mut ff = hidden_command(&paths.ffmpeg_path());
    ff.arg("-y")
        .arg("-i")
        .arg(&source_media)
        .arg("-vn")
        .arg("-ac")
        .arg("2")
        .arg("-ar")
        .arg("44100")
        .arg("-c:a")
        .arg("pcm_s16le")
        .arg(&audio_wav);

    let ff_out = run_command_cancellable(&mut ff, cancel)?;
    if !ff_out.status.success() || !audio_wav.exists() {
        let stderr = String::from_utf8_lossy(&ff_out.stderr);
        return Err(format!("FFmpeg falhou ao converter áudio para WAV: {}", stderr));
    }

    if !download_video {
        let _ = fs::remove_file(&source_media);
    }

    Ok(DownloadedMedia {
        audio_wav,
        video_mp4: if download_video && video_mp4_target.exists() {
            Some(video_mp4_target)
        } else {
            None
        },
        subtitles_vtt,
    })
}

fn find_first_file_with_prefix(dir: &Path, prefix: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(prefix) && !name.ends_with(".vtt") && !name.ends_with(".srt") {
            return Some(entry.path());
        }
    }
    None
}

fn subtitle_priority_key(path: &Path) -> (u8, String) {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    // Exact preferred languages before auto-translated pairs like pt-en
    let rank = if name.contains(".pt-br.") || name.ends_with(".pt-br.vtt") || name.ends_with(".pt-br.srt") {
        0
    } else if name.contains(".pt.") || name.ends_with(".pt.vtt") || name.ends_with(".pt.srt") {
        1
    } else if name.contains(".pt-pt.") {
        2
    } else if name.contains(".en.") || name.contains(".en-us.") {
        3
    } else {
        4
    };
    (rank, name)
}

fn pick_best_subtitle_file(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut subs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("vtt") || e.eq_ignore_ascii_case("srt"))
                .unwrap_or(false)
        })
        .collect();
    subs.sort_by_key(|p| subtitle_priority_key(p));
    subs.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_youtube_id_standard_short_shorts_and_playlist_params() {
        assert_eq!(
            extract_youtube_id(
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDdQw4w9WgXcQ&t=42s"
            ),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            extract_youtube_id("https://youtu.be/dQw4w9WgXcQ?si=abc123"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/shorts/dQw4w9WgXcQ?feature=share"),
            Some("dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            extract_youtube_id("https://music.youtube.com/watch?v=aBcDeF12345&feature=share"),
            Some("aBcDeF12345".to_string())
        );
        assert_eq!(extract_youtube_id("Evidências Chitãozinho"), None);
    }

    #[test]
    fn test_is_likely_karaoke() {
        assert!(is_likely_karaoke("Evidências - Karaokê (Tom Original)"));
        assert!(is_likely_karaoke("Bohemian Rhapsody Karaoke Instrumental"));
        assert!(is_likely_karaoke("Tempo Perdido (Playback)"));
        assert!(!is_likely_karaoke("Evidências (Clipe Oficial)"));
    }

    #[test]
    fn test_clean_title_for_lyrics_strips_noise_and_splits_artist() {
        let (artist, track) = clean_title_for_lyrics(
            "Chitãozinho & Xororó - Evidências (Ao Vivo) [Clipe Oficial HD]",
        );
        assert_eq!(artist.as_deref(), Some("Chitãozinho & Xororó"));
        assert_eq!(track, "Evidências");

        let (artist2, track2) =
            clean_title_for_lyrics("Bohemian Rhapsody (Official Video Remastered 4K)");
        assert_eq!(artist2, None);
        assert_eq!(track2, "Bohemian Rhapsody");
    }

    #[test]
    fn test_classify_yt_dlp_error_age_and_bot_checks() {
        let bot =
            classify_yt_dlp_error("ERROR: [youtube] xyz: Sign in to confirm you’re not a bot.");
        assert!(bot.to_lowercase().contains("cookies.txt"));

        let age = classify_yt_dlp_error(
            "ERROR: Sign in to confirm your age. This video may be inappropriate",
        );
        assert!(age.to_lowercase().contains("idade"));
        assert!(age.to_lowercase().contains("cookies.txt"));
    }

    #[test]
    fn test_extract_youtube_id_rejects_overlong_ids_and_non_youtube_hosts() {
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQEXTRA"),
            None
        );
        assert_eq!(
            extract_youtube_id("https://notyoutube.com/watch?v=dQw4w9WgXcQ"),
            None
        );
    }

    #[test]
    fn test_clean_title_preserves_normal_words_and_strips_unbracketed_noise() {
        let (_a, t1) = clean_title_for_lyrics("Happy Birthday (Acoustic Version)");
        assert!(t1.contains("Birthday"), "should not strip 'Birthday': {}", t1);

        let (a2, t2) = clean_title_for_lyrics("Legião Urbana - Tempo Perdido - Clipe Oficial");
        assert_eq!(a2.as_deref(), Some("Legião Urbana"));
        assert_eq!(t2, "Tempo Perdido");
    }

    #[test]
    fn test_pick_best_subtitle_prefers_pt_br_over_auto_translated() {
        let dir = tempfile::tempdir().unwrap();
        let auto_tr = dir.path().join("raw.pt-en.vtt");
        let pt_br = dir.path().join("raw.pt-BR.vtt");
        fs::write(&auto_tr, "WEBVTT").unwrap();
        fs::write(&pt_br, "WEBVTT").unwrap();
        let picked = pick_best_subtitle_file(dir.path()).unwrap();
        assert_eq!(picked.file_name().unwrap(), "raw.pt-BR.vtt");
    }
}
