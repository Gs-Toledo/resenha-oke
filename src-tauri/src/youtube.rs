use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

pub fn extract_youtube_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Bare 11-char ID is only matched inside URLs so normal words aren't misclassified
    let patterns = [
        r"(?:youtube\.com/watch\?(?:[^#\s]*&)?v=)([A-Za-z0-9_-]{11})",
        r"(?:youtu\.be/)([A-Za-z0-9_-]{11})",
        r"(?:youtube\.com/shorts/)([A-Za-z0-9_-]{11})",
        r"(?:youtube\.com/embed/)([A-Za-z0-9_-]{11})",
        r"(?:youtube\.com/live/)([A-Za-z0-9_-]{11})",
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

pub fn clean_title_for_lyrics(title: &str) -> (Option<String>, String) {
    // Remove bracketed / parenthetical metadata noise (Official Video, Ao Vivo, HD, 4K, etc.)
    let bracket_re = Regex::new(r"(?i)[\(\[\{][^\)\]\}]*(official|oficial|video|vídeo|clipe|audio|áudio|lyric|letra|hd|4k|remaster|ao vivo|live|dvd|acústico|acustico|karaok|playback|hq|explicit|feat\.?|ft\.?)[^\)\]\}]*[\)\]\}]")
        .expect("valid regex");
    let cleaned = bracket_re.replace_all(title, " ");

    // Collapse extra whitespace and trailing separators
    let ws_re = Regex::new(r"\s+").expect("valid regex");
    let normalized = ws_re.replace_all(cleaned.trim(), " ").trim().to_string();

    // Split "Artist - Track" if present
    for sep in [" - ", " – ", " — ", " | "] {
        if let Some((left, right)) = normalized.split_once(sep) {
            let artist = left.trim();
            let track = right.trim();
            if !artist.is_empty() && !track.is_empty() {
                return (Some(artist.to_string()), track.to_string());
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

    let output = cmd
        .output()
        .map_err(|e| format!("Falha ao iniciar download do vídeo: {}", e))?;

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
) -> Result<DownloadedMedia, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Falha ao criar pasta de trabalho {:?}: {}", out_dir, e))?;

    let url = format!("https://www.youtube.com/watch?v={}", video_id);
    let audio_wav = out_dir.join("source_44k.wav");
    let raw_media_template = out_dir.join("raw_media.%(ext)s");
    let video_mp4_target = out_dir.join("video.mp4");

    // 1. Download media (with video if enabled, otherwise bestaudio) + try fetching subtitles
    let mut cmd = hidden_command(&paths.yt_dlp_path());
    apply_common_yt_dlp_args(&mut cmd, paths, cookies);
    cmd.arg("--no-playlist")
        .arg("--write-subs")
        .arg("--write-auto-subs")
        .arg("--sub-langs")
        .arg("pt.*,pt,en.*,en")
        .arg("--sub-format")
        .arg("vtt/srt/best");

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

    let output = cmd
        .output()
        .map_err(|e| format!("Falha ao executar yt-dlp para baixar a música: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_yt_dlp_error(&stderr));
    }

    // Locate downloaded media file and optional subtitle file
    let source_media = if download_video && video_mp4_target.exists() {
        video_mp4_target.clone()
    } else {
        find_first_file_with_prefix(out_dir, "raw_media.")
            .ok_or_else(|| "Arquivo de mídia baixado não encontrado.".to_string())?
    };

    let subtitles_vtt = pick_best_subtitle_file(out_dir);

    // 2. Convert audio to exact 44100 Hz stereo 16-bit PCM WAV for MDX-Net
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

    let ff_out = ff
        .output()
        .map_err(|e| format!("Falha ao executar ffmpeg.exe: {}", e))?;
    if !ff_out.status.success() || !audio_wav.exists() {
        let stderr = String::from_utf8_lossy(&ff_out.stderr);
        return Err(format!("FFmpeg falhou ao converter áudio para WAV: {}", stderr));
    }

    // Remove temporary audio-only raw file if video wasn't kept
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
    // Prefer Portuguese before English
    subs.sort_by_key(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        if name.contains(".pt") {
            0
        } else if name.contains(".en") {
            1
        } else {
            2
        }
    });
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
}
