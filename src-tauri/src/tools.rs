use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use zip::ZipArchive;

use crate::models::{BootstrapState, ToolId, ToolProgressEvent, ToolStatus};
use crate::paths::AppPaths;

const YT_DLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const FFMPEG_ZIP_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const ONNX_DIRECTML_NUPKG_URL: &str =
    "https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime.DirectML/1.22.1";
const DIRECTML_NUPKG_URL: &str =
    "https://www.nuget.org/api/v2/package/Microsoft.AI.DirectML/1.15.4";
const MDX_MODEL_URL: &str =
    "https://huggingface.co/seanghay/uvr_models/resolve/main/UVR-MDX-NET-Inst_HQ_3.onnx";
const WHISPER_ZIP_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/latest/download/whisper-bin-x64.zip";
const WHISPER_MODEL_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";

pub fn check_tools_status(paths: &AppPaths) -> Vec<ToolStatus> {
    vec![
        ToolStatus {
            id: ToolId::YtDlp,
            label: "YouTube (yt-dlp)".to_string(),
            installed: is_non_empty_file(&paths.yt_dlp_path()),
            required_for_karaoke: true,
            path: paths.yt_dlp_path().to_string_lossy().to_string(),
        },
        ToolStatus {
            id: ToolId::Ffmpeg,
            label: "Conversor de mídia (FFmpeg)".to_string(),
            installed: is_non_empty_file(&paths.ffmpeg_path()),
            required_for_karaoke: true,
            path: paths.ffmpeg_path().to_string_lossy().to_string(),
        },
        ToolStatus {
            id: ToolId::OnnxRuntime,
            label: "Motor de IA (ONNX Runtime DirectML)".to_string(),
            installed: is_non_empty_file(&paths.onnxruntime_dll_path()),
            required_for_karaoke: false,
            path: paths.onnxruntime_dll_path().to_string_lossy().to_string(),
        },
        ToolStatus {
            id: ToolId::MdxModel,
            label: "Modelo de remoção de voz (MDX-Net)".to_string(),
            installed: is_non_empty_file(&paths.mdx_model_path()),
            required_for_karaoke: false,
            path: paths.mdx_model_path().to_string_lossy().to_string(),
        },
        ToolStatus {
            id: ToolId::WhisperCli,
            label: "Transcrição local (whisper.cpp)".to_string(),
            installed: is_non_empty_file(&paths.whisper_cli_path()),
            required_for_karaoke: false,
            path: paths.whisper_cli_path().to_string_lossy().to_string(),
        },
        ToolStatus {
            id: ToolId::WhisperModel,
            label: "Modelo de voz para letras (Whisper base)".to_string(),
            installed: is_non_empty_file(&paths.whisper_model_path()),
            required_for_karaoke: false,
            path: paths.whisper_model_path().to_string_lossy().to_string(),
        },
    ]
}

pub fn karaoke_ready(statuses: &[ToolStatus]) -> bool {
    statuses
        .iter()
        .filter(|s| s.required_for_karaoke)
        .all(|s| s.installed)
}

pub fn all_tools_ready(statuses: &[ToolStatus]) -> bool {
    statuses.iter().all(|s| s.installed)
}

pub fn bootstrap_state(paths: &AppPaths) -> BootstrapState {
    let tools = check_tools_status(paths);
    let kr = karaoke_ready(&tools);
    let all = all_tools_ready(&tools);
    BootstrapState {
        tools,
        karaoke_ready: kr,
        all_ready: all,
    }
}

fn is_non_empty_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

pub fn extract_files_from_zip(
    zip_bytes: &[u8],
    dest_dir: &Path,
    wanted_names: &[&str],
    include_dlls: bool,
) -> Result<Vec<PathBuf>, String> {
    extract_files_from_zip_filtered(zip_bytes, dest_dir, wanted_names, include_dlls, None)
}

pub fn extract_files_from_zip_filtered(
    zip_bytes: &[u8],
    dest_dir: &Path,
    wanted_names: &[&str],
    include_dlls: bool,
    path_contains: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Falha ao criar pasta de extração {:?}: {}", dest_dir, e))?;

    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("Arquivo ZIP inválido: {}", e))?;
    let mut extracted = Vec::new();
    let filter_lower = path_contains.map(|s| s.to_lowercase());

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Erro ao ler entrada ZIP: {}", e))?;
        if entry.is_dir() {
            continue;
        }
        let full_name = entry.name().replace('\\', "/");
        if let Some(ref needle) = filter_lower {
            if !full_name.to_lowercase().contains(needle) {
                continue;
            }
        }
        let Some(file_name) = Path::new(&full_name).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower_name = file_name.to_lowercase();
        let wanted_match = wanted_names
            .iter()
            .any(|w| w.eq_ignore_ascii_case(file_name));
        let dll_match = include_dlls && lower_name.ends_with(".dll");

        if !wanted_match && !dll_match {
            continue;
        }

        let target = dest_dir.join(file_name);
        let tmp = dest_dir.join(format!("{}.part", file_name));
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("Erro ao extrair {}: {}", file_name, e))?;
        fs::write(&tmp, &buf)
            .map_err(|e| format!("Erro ao gravar {}: {}", file_name, e))?;
        let _ = fs::remove_file(&target);
        fs::rename(&tmp, &target)
            .map_err(|e| format!("Erro ao finalizar {}: {}", file_name, e))?;
        extracted.push(target);
    }

    Ok(extracted)
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Resenha-oke/0.1.0 (https://github.com/Gs-Toledo/resenha-oke)")
        .build()
        .map_err(|e| format!("Falha ao inicializar cliente HTTP: {}", e))
}

async fn download_to_file<F>(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    id: ToolId,
    label: &str,
    on_progress: &F,
) -> Result<(), String>
where
    F: Fn(ToolProgressEvent) + Send + Sync,
{
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Falha ao criar pasta {:?}: {}", parent, e))?;
    }
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Falha ao baixar {}: {}", label, e))?
        .error_for_status()
        .map_err(|e| format!("Servidor retornou erro ao baixar {}: {}", label, e))?;

    let total = resp.content_length();
    let tmp = dest.with_extension("part");
    let mut file =
        fs::File::create(&tmp).map_err(|e| format!("Falha ao criar arquivo {:?}: {}", tmp, e))?;

    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut last_reported: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Erro durante download de {}: {}", label, e))?;
        file.write_all(&bytes)
            .map_err(|e| format!("Erro ao gravar {}: {}", label, e))?;
        downloaded += bytes.len() as u64;
        if downloaded.saturating_sub(last_reported) >= 256 * 1024 || total == Some(downloaded) {
            last_reported = downloaded;
            on_progress(ToolProgressEvent {
                id,
                label: label.to_string(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                stage: "downloading".to_string(),
                done: false,
                error: None,
            });
        }
    }
    file.flush()
        .map_err(|e| format!("Erro ao finalizar gravação de {}: {}", label, e))?;
    drop(file);

    let _ = fs::remove_file(dest);
    fs::rename(&tmp, dest).map_err(|e| format!("Erro ao mover {} para destino: {}", label, e))?;

    on_progress(ToolProgressEvent {
        id,
        label: label.to_string(),
        downloaded_bytes: downloaded,
        total_bytes: total.or(Some(downloaded)),
        stage: "done".to_string(),
        done: true,
        error: None,
    });
    Ok(())
}

async fn download_bytes<F>(
    client: &reqwest::Client,
    url: &str,
    id: ToolId,
    label: &str,
    on_progress: &F,
) -> Result<Vec<u8>, String>
where
    F: Fn(ToolProgressEvent) + Send + Sync,
{
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Falha ao baixar {}: {}", label, e))?
        .error_for_status()
        .map_err(|e| format!("Servidor retornou erro ao baixar {}: {}", label, e))?;

    let total = resp.content_length();
    let mut out = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut stream = resp.bytes_stream();
    let mut last_reported: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Erro durante download de {}: {}", label, e))?;
        out.extend_from_slice(&bytes);
        let downloaded = out.len() as u64;
        if downloaded.saturating_sub(last_reported) >= 256 * 1024 || total == Some(downloaded) {
            last_reported = downloaded;
            on_progress(ToolProgressEvent {
                id,
                label: label.to_string(),
                downloaded_bytes: downloaded,
                total_bytes: total,
                stage: "downloading".to_string(),
                done: false,
                error: None,
            });
        }
    }
    Ok(out)
}

pub async fn install_missing_tools<F>(paths: &AppPaths, on_progress: F) -> Result<(), String>
where
    F: Fn(ToolProgressEvent) + Send + Sync,
{
    paths.ensure_dirs()?;
    let client = http_client()?;
    let statuses = check_tools_status(paths);

    for status in statuses {
        if status.installed {
            on_progress(ToolProgressEvent {
                id: status.id,
                label: status.label.clone(),
                downloaded_bytes: 1,
                total_bytes: Some(1),
                stage: "done".to_string(),
                done: true,
                error: None,
            });
            continue;
        }

        let res = match status.id {
            ToolId::YtDlp => {
                download_to_file(
                    &client,
                    YT_DLP_URL,
                    &paths.yt_dlp_path(),
                    ToolId::YtDlp,
                    &status.label,
                    &on_progress,
                )
                .await
            }
            ToolId::Ffmpeg => {
                let bytes =
                    download_bytes(&client, FFMPEG_ZIP_URL, ToolId::Ffmpeg, &status.label, &on_progress)
                        .await?;
                on_progress(ToolProgressEvent {
                    id: ToolId::Ffmpeg,
                    label: status.label.clone(),
                    downloaded_bytes: bytes.len() as u64,
                    total_bytes: Some(bytes.len() as u64),
                    stage: "extracting".to_string(),
                    done: false,
                    error: None,
                });
                let extracted =
                    extract_files_from_zip(&bytes, &paths.tools_dir(), &["ffmpeg.exe"], false)?;
                if extracted.is_empty() {
                    Err("ffmpeg.exe não encontrado no pacote baixado.".to_string())
                } else {
                    on_progress(ToolProgressEvent {
                        id: ToolId::Ffmpeg,
                        label: status.label.clone(),
                        downloaded_bytes: bytes.len() as u64,
                        total_bytes: Some(bytes.len() as u64),
                        stage: "done".to_string(),
                        done: true,
                        error: None,
                    });
                    Ok(())
                }
            }
            ToolId::OnnxRuntime => {
                let ort_bytes = download_bytes(
                    &client,
                    ONNX_DIRECTML_NUPKG_URL,
                    ToolId::OnnxRuntime,
                    &status.label,
                    &on_progress,
                )
                .await?;
                on_progress(ToolProgressEvent {
                    id: ToolId::OnnxRuntime,
                    label: status.label.clone(),
                    downloaded_bytes: ort_bytes.len() as u64,
                    total_bytes: Some(ort_bytes.len() as u64),
                    stage: "extracting".to_string(),
                    done: false,
                    error: None,
                });
                let extracted = extract_files_from_zip_filtered(
                    &ort_bytes,
                    &paths.tools_dir(),
                    &["onnxruntime.dll", "onnxruntime_providers_shared.dll"],
                    false,
                    Some("win-x64/native"),
                )?;
                // DirectML companion DLL (best effort — CPU still works if unavailable)
                if let Ok(dml_bytes) = download_bytes(
                    &client,
                    DIRECTML_NUPKG_URL,
                    ToolId::OnnxRuntime,
                    "DirectML (aceleração GPU Windows)",
                    &on_progress,
                )
                .await
                {
                    let _ = extract_files_from_zip_filtered(
                        &dml_bytes,
                        &paths.tools_dir(),
                        &["DirectML.dll"],
                        false,
                        Some("x64-win"),
                    );
                }
                if extracted.is_empty() {
                    Err("onnxruntime.dll (win-x64) não encontrada no pacote NuGet.".to_string())
                } else {
                    on_progress(ToolProgressEvent {
                        id: ToolId::OnnxRuntime,
                        label: status.label.clone(),
                        downloaded_bytes: ort_bytes.len() as u64,
                        total_bytes: Some(ort_bytes.len() as u64),
                        stage: "done".to_string(),
                        done: true,
                        error: None,
                    });
                    Ok(())
                }
            }
            ToolId::MdxModel => {
                download_to_file(
                    &client,
                    MDX_MODEL_URL,
                    &paths.mdx_model_path(),
                    ToolId::MdxModel,
                    &status.label,
                    &on_progress,
                )
                .await
            }
            ToolId::WhisperCli => {
                let bytes = download_bytes(
                    &client,
                    WHISPER_ZIP_URL,
                    ToolId::WhisperCli,
                    &status.label,
                    &on_progress,
                )
                .await?;
                on_progress(ToolProgressEvent {
                    id: ToolId::WhisperCli,
                    label: status.label.clone(),
                    downloaded_bytes: bytes.len() as u64,
                    total_bytes: Some(bytes.len() as u64),
                    stage: "extracting".to_string(),
                    done: false,
                    error: None,
                });
                let extracted = extract_files_from_zip(
                    &bytes,
                    &paths.tools_dir(),
                    &["whisper-cli.exe"],
                    true,
                )?;
                if !extracted
                    .iter()
                    .any(|p| p.file_name().and_then(|n| n.to_str()) == Some("whisper-cli.exe"))
                {
                    Err("whisper-cli.exe não encontrado no pacote baixado.".to_string())
                } else {
                    on_progress(ToolProgressEvent {
                        id: ToolId::WhisperCli,
                        label: status.label.clone(),
                        downloaded_bytes: bytes.len() as u64,
                        total_bytes: Some(bytes.len() as u64),
                        stage: "done".to_string(),
                        done: true,
                        error: None,
                    });
                    Ok(())
                }
            }
            ToolId::WhisperModel => {
                download_to_file(
                    &client,
                    WHISPER_MODEL_URL,
                    &paths.whisper_model_path(),
                    ToolId::WhisperModel,
                    &status.label,
                    &on_progress,
                )
                .await
            }
        };

        if let Err(err) = res {
            on_progress(ToolProgressEvent {
                id: status.id,
                label: status.label.clone(),
                downloaded_bytes: 0,
                total_bytes: None,
                stage: "error".to_string(),
                done: false,
                error: Some(err.clone()),
            });
            return Err(err);
        }
    }

    Ok(())
}

pub async fn update_yt_dlp<F>(paths: &AppPaths, on_progress: F) -> Result<(), String>
where
    F: Fn(ToolProgressEvent) + Send + Sync,
{
    paths.ensure_dirs()?;
    let client = http_client()?;
    download_to_file(
        &client,
        YT_DLP_URL,
        &paths.yt_dlp_path(),
        ToolId::YtDlp,
        "YouTube (yt-dlp)",
        &on_progress,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_karaoke_ready_requires_only_yt_dlp_and_ffmpeg() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        paths.ensure_dirs().unwrap();

        let empty = check_tools_status(&paths);
        assert!(!karaoke_ready(&empty));
        assert!(!all_tools_ready(&empty));

        fs::write(paths.yt_dlp_path(), b"fake").unwrap();
        fs::write(paths.ffmpeg_path(), b"fake").unwrap();

        let partial = check_tools_status(&paths);
        assert!(karaoke_ready(&partial));
        assert!(!all_tools_ready(&partial));
    }

    #[test]
    fn test_extract_binary_from_zip_finds_nested_exe() {
        let dir = tempdir().unwrap();
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            zw.start_file("ffmpeg-7.0/bin/ffmpeg.exe", opts).unwrap();
            zw.write_all(b"MZ-ffmpeg").unwrap();
            zw.start_file("whisper/Release/whisper-cli.exe", opts)
                .unwrap();
            zw.write_all(b"MZ-whisper").unwrap();
            zw.start_file("whisper/Release/ggml.dll", opts).unwrap();
            zw.write_all(b"MZ-dll").unwrap();
            zw.finish().unwrap();
        }
        let bytes = cursor.into_inner();
        let extracted = extract_files_from_zip(
            &bytes,
            dir.path(),
            &["ffmpeg.exe", "whisper-cli.exe"],
            true,
        )
        .unwrap();

        assert_eq!(extracted.len(), 3);
        assert!(dir.path().join("ffmpeg.exe").exists());
        assert!(dir.path().join("whisper-cli.exe").exists());
        assert!(dir.path().join("ggml.dll").exists());
    }

    #[test]
    fn test_extract_filtered_picks_only_win_x64_dll() {
        let dir = tempdir().unwrap();
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            zw.start_file("runtimes/win-x86/native/onnxruntime.dll", opts)
                .unwrap();
            zw.write_all(b"X86").unwrap();
            zw.start_file("runtimes/win-x64/native/onnxruntime.dll", opts)
                .unwrap();
            zw.write_all(b"X64").unwrap();
            zw.finish().unwrap();
        }
        let extracted = extract_files_from_zip_filtered(
            &cursor.into_inner(),
            dir.path(),
            &["onnxruntime.dll"],
            false,
            Some("win-x64/native"),
        )
        .unwrap();

        assert_eq!(extracted.len(), 1);
        assert_eq!(fs::read(dir.path().join("onnxruntime.dll")).unwrap(), b"X64");
    }
}
