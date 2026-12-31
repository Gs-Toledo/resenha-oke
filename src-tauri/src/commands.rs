use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Notify;

use crate::audio::{list_audio_devices, AudioEngine};
use crate::library::LibraryStore;
use crate::lyrics::{parse_lrc, serialize_lrc, transcribe_vocals_with_whisper};
use crate::models::{
    AppSettings, AudioDeviceInfo, BootstrapState, LyricsLine, LyricsSource, MicMode,
    PlaybackSnapshot, QueueItem, SearchResult, SongMeta, SongMode,
};
use crate::paths::AppPaths;
use crate::queue::{emit_queue_update, EnqueueRequest, QueueManager};
use crate::settings::{load_settings, save_settings};
use crate::tools::{bootstrap_state, install_missing_tools, update_yt_dlp};
use crate::youtube::search_or_resolve;

pub struct AppState {
    pub paths: AppPaths,
    pub settings: Arc<Mutex<AppSettings>>,
    pub library: Arc<Mutex<LibraryStore>>,
    pub queue: Arc<Mutex<QueueManager>>,
    pub audio: Arc<AudioEngine>,
    pub queue_notify: Arc<Notify>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevicesResponse {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, AppState>) -> BootstrapState {
    bootstrap_state(&state.paths)
}

#[tauri::command]
pub async fn install_tools(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    let paths = state.paths.clone();
    let app_clone = app.clone();
    install_missing_tools(&paths, move |ev| {
        let _ = app_clone.emit("tools-progress", ev);
    })
    .await?;
    Ok(bootstrap_state(&paths))
}

#[tauri::command]
pub async fn update_yt_dlp_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BootstrapState, String> {
    let paths = state.paths.clone();
    let app_clone = app.clone();
    update_yt_dlp(&paths, move |ev| {
        let _ = app_clone.emit("tools-progress", ev);
    })
    .await?;
    Ok(bootstrap_state(&paths))
}

#[tauri::command]
pub async fn search_youtube(
    query: String,
    state: State<'_, AppState>,
) -> Result<Vec<SearchResult>, String> {
    let paths = state.paths.clone();
    let cookies: Option<PathBuf> = state
        .settings
        .lock()
        .ok()
        .and_then(|s| s.cookies_file.clone())
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);

    tokio::task::spawn_blocking(move || search_or_resolve(&paths, &query, cookies.as_deref()))
        .await
        .map_err(|e| format!("Falha interna na busca: {}", e))?
}

#[tauri::command]
pub fn get_queue(state: State<'_, AppState>) -> Vec<QueueItem> {
    state
        .queue
        .lock()
        .map(|q| q.items())
        .unwrap_or_default()
}

#[tauri::command]
pub fn enqueue_song(
    req: EnqueueRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Vec<QueueItem> {
    let items = if let Ok(mut q) = state.queue.lock() {
        q.enqueue(req);
        q.items()
    } else {
        Vec::new()
    };
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    items
}

#[tauri::command]
pub fn play_song_now(
    req: EnqueueRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Vec<QueueItem> {
    state.audio.stop();
    let items = if let Ok(mut q) = state.queue.lock() {
        q.play_now(req);
        q.items()
    } else {
        Vec::new()
    };
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    items
}

#[tauri::command]
pub fn remove_queue_item(
    item_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Vec<QueueItem> {
    let was_head = state
        .queue
        .lock()
        .ok()
        .and_then(|q| q.items().first().map(|i| i.id == item_id))
        .unwrap_or(false);
    if was_head {
        state.audio.stop();
    }
    let items = if let Ok(mut q) = state.queue.lock() {
        q.remove(&item_id);
        q.items()
    } else {
        Vec::new()
    };
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    items
}

#[tauri::command]
pub fn reorder_queue(
    from_idx: usize,
    to_idx: usize,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Vec<QueueItem> {
    let items = if let Ok(mut q) = state.queue.lock() {
        q.reorder(from_idx, to_idx);
        q.items()
    } else {
        Vec::new()
    };
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    items
}

#[tauri::command]
pub fn skip_next(app: AppHandle, state: State<'_, AppState>) -> Vec<QueueItem> {
    state.audio.stop();
    let items = if let Ok(mut q) = state.queue.lock() {
        q.advance_next();
        q.items()
    } else {
        Vec::new()
    };
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    items
}

#[tauri::command]
pub fn load_current_audio(state: State<'_, AppState>) -> Result<PlaybackSnapshot, String> {
    let head = state
        .queue
        .lock()
        .ok()
        .and_then(|q| q.items().first().cloned());

    let Some(item) = head else {
        state.audio.stop();
        return Ok(state.audio.snapshot());
    };

    if item.mode == SongMode::AlreadyKaraoke {
        state.audio.stop();
        return Ok(state.audio.snapshot());
    }

    let Some(meta) = item.song_meta else {
        return Err("A música ainda está sendo preparada.".to_string());
    };
    let inst = meta
        .instrumental_path
        .as_deref()
        .ok_or_else(|| "Faixa instrumental ausente.".to_string())?;
    let voc = meta
        .vocals_path
        .as_deref()
        .ok_or_else(|| "Faixa vocal ausente.".to_string())?;

    let output_dev = state
        .settings
        .lock()
        .ok()
        .and_then(|s| s.audio_output_device.clone());

    state
        .audio
        .load_stems(std::path::Path::new(inst), std::path::Path::new(voc), output_dev)?;
    Ok(state.audio.snapshot())
}

#[tauri::command]
pub fn player_play(state: State<'_, AppState>) -> PlaybackSnapshot {
    state.audio.play();
    state.audio.snapshot()
}

#[tauri::command]
pub fn player_pause(state: State<'_, AppState>) -> PlaybackSnapshot {
    state.audio.pause();
    state.audio.snapshot()
}

#[tauri::command]
pub fn player_stop(state: State<'_, AppState>) -> PlaybackSnapshot {
    state.audio.stop();
    state.audio.snapshot()
}

#[tauri::command]
pub fn player_seek(sec: f64, state: State<'_, AppState>) -> PlaybackSnapshot {
    state.audio.seek(sec);
    state.audio.snapshot()
}

#[tauri::command]
pub fn player_set_volumes(
    music: f32,
    guide_vocal: f32,
    mic: f32,
    mic_muted: bool,
    mic_reverb: bool,
    state: State<'_, AppState>,
) {
    state
        .audio
        .set_volumes(music, guide_vocal, mic, mic_muted, mic_reverb);
}

#[tauri::command]
pub fn get_playback_snapshot(state: State<'_, AppState>) -> PlaybackSnapshot {
    state.audio.snapshot()
}

#[tauri::command]
pub fn get_song_lyrics(
    video_id: String,
    mode: SongMode,
    state: State<'_, AppState>,
) -> Result<Vec<LyricsLine>, String> {
    let meta = state
        .library
        .lock()
        .ok()
        .and_then(|lib| lib.get_valid_cache(&video_id, mode));
    let Some(lrc_path) = meta.and_then(|m| m.lyrics_path) else {
        return Ok(Vec::new());
    };
    let raw = fs::read_to_string(&lrc_path).unwrap_or_default();
    Ok(parse_lrc(&raw))
}

#[tauri::command]
pub fn set_lyrics_offset(
    video_id: String,
    mode: SongMode,
    offset_sec: f64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SongMeta, String> {
    let updated = state
        .library
        .lock()
        .map_err(|_| "Erro ao acessar biblioteca.".to_string())?
        .update_lyrics_offset(&video_id, mode, offset_sec)?;
    if let Ok(mut q) = state.queue.lock() {
        q.sync_meta_for_video(&updated);
    }
    emit_queue_update(&app, &state.queue);
    Ok(updated)
}

#[tauri::command]
pub fn apply_lrclib_candidate(
    video_id: String,
    mode: SongMode,
    candidate_id: i64,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SongMeta, String> {
    let mut lib = state
        .library
        .lock()
        .map_err(|_| "Erro ao acessar biblioteca.".to_string())?;
    let meta = lib
        .get_valid_cache(&video_id, mode)
        .ok_or_else(|| "Música não encontrada na biblioteca.".to_string())?;
    let cand = meta
        .lyrics_candidates
        .iter()
        .find(|c| c.id == candidate_id)
        .ok_or_else(|| "Candidato de letra não encontrado.".to_string())?;
    let synced = cand
        .synced_lyrics
        .as_deref()
        .ok_or_else(|| "Este resultado não possui letra sincronizada.".to_string())?;
    let lines = parse_lrc(synced);
    let lrc_text = serialize_lrc(&lines);
    let updated = lib.update_lyrics(&video_id, mode, &lrc_text, LyricsSource::Lrclib, 0.0)?;
    drop(lib);

    if let Ok(mut q) = state.queue.lock() {
        q.sync_meta_for_video(&updated);
    }
    emit_queue_update(&app, &state.queue);
    Ok(updated)
}

#[tauri::command]
pub async fn regenerate_lyrics_whisper(
    video_id: String,
    mode: SongMode,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SongMeta, String> {
    let vocals_path = {
        let lib = state
            .library
            .lock()
            .map_err(|_| "Erro ao acessar biblioteca.".to_string())?;
        let meta = lib
            .get_valid_cache(&video_id, mode)
            .ok_or_else(|| "Música não encontrada na biblioteca.".to_string())?;
        meta.vocals_path
            .ok_or_else(|| "Faixa de voz isolada não encontrada para transcrição.".to_string())?
    };

    let paths = state.paths.clone();
    let work_dir = paths
        .temp_dir()
        .join(format!("whisper_{}_{}", video_id, uuid::Uuid::new_v4()));
    let voc_buf = PathBuf::from(vocals_path);
    let lines = tokio::task::spawn_blocking(move || {
        let res = transcribe_vocals_with_whisper(&paths, &voc_buf, &work_dir, None);
        let _ = fs::remove_dir_all(&work_dir);
        res
    })
    .await
    .map_err(|e| format!("Erro interno ao rodar Whisper: {}", e))??;

    if lines.is_empty() {
        return Err("O Whisper não conseguiu reconhecer trechos cantados nesta faixa; a letra anterior foi mantida.".to_string());
    }

    let lrc_text = serialize_lrc(&lines);
    let updated = {
        let mut lib = state
            .library
            .lock()
            .map_err(|_| "Erro ao acessar biblioteca.".to_string())?;
        lib.update_lyrics(&video_id, mode, &lrc_text, LyricsSource::Whisper, 0.0)?
    };
    if let Ok(mut q) = state.queue.lock() {
        q.sync_meta_for_video(&updated);
    }
    emit_queue_update(&app, &state.queue);
    Ok(updated)
}

#[tauri::command]
pub fn list_library(state: State<'_, AppState>) -> Vec<SongMeta> {
    state
        .library
        .lock()
        .map(|lib| lib.list())
        .unwrap_or_default()
}

#[tauri::command]
pub fn delete_library_song(
    video_id: String,
    mode: SongMode,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<SongMeta>, String> {
    let head_matches = state
        .queue
        .lock()
        .ok()
        .and_then(|q| {
            q.items()
                .first()
                .map(|i| i.video_id == video_id && i.mode == mode)
        })
        .unwrap_or(false);
    if head_matches {
        state.audio.stop();
    }
    if let Ok(mut q) = state.queue.lock() {
        q.remove_by_video(&video_id, mode);
    }
    emit_queue_update(&app, &state.queue);

    let mut lib = state
        .library
        .lock()
        .map_err(|_| "Erro ao acessar biblioteca.".to_string())?;
    lib.delete_song(&video_id, mode)?;
    let _ = app.emit("library-updated", ());
    Ok(lib.list())
}

#[tauri::command]
pub fn clear_library_cache(app: AppHandle, state: State<'_, AppState>) -> Result<u64, String> {
    state.audio.stop();
    if let Ok(mut q) = state.queue.lock() {
        q.clear_all();
    }
    emit_queue_update(&app, &state.queue);

    let mut lib = state
        .library
        .lock()
        .map_err(|_| "Erro ao acessar biblioteca.".to_string())?;
    let res = lib.clear_all();
    let size = lib.total_size_bytes();
    let _ = app.emit("library-updated", ());
    res?;
    Ok(size)
}

#[tauri::command]
pub fn get_library_size(state: State<'_, AppState>) -> u64 {
    state
        .library
        .lock()
        .map(|lib| lib.total_size_bytes())
        .unwrap_or(0)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_else(|_| load_settings(&state.paths))
}

#[tauri::command]
pub fn save_settings_cmd(
    settings: AppSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettings, String> {
    // Validate and configure hardware mic BEFORE persisting settings (prevents split-brain on failure)
    state.audio.configure_mic(
        settings.mic_mode,
        settings.mic_input_device.clone(),
        settings.audio_output_device.clone(),
    )?;
    state
        .audio
        .set_mic_settings(settings.mic_volume, settings.mic_reverb);
    save_settings(&state.paths, &settings)?;
    if let Ok(mut guard) = state.settings.lock() {
        *guard = settings.clone();
    }
    if let Ok(mut q) = state.queue.lock() {
        q.set_mic_active(settings.mic_mode == MicMode::Notebook);
    }
    state.queue_notify.notify_one();
    emit_queue_update(&app, &state.queue);
    Ok(settings)
}

#[tauri::command]
pub fn list_audio_devices_cmd() -> AudioDevicesResponse {
    let (inputs, outputs) = list_audio_devices();
    AudioDevicesResponse { inputs, outputs }
}

#[tauri::command]
pub fn set_mic_mode_cmd(
    mode: MicMode,
    input_device: Option<String>,
    output_device: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppSettings, String> {
    let mut updated = get_settings(state.clone());
    updated.mic_mode = mode;
    if input_device.is_some() {
        updated.mic_input_device = input_device;
    }
    if output_device.is_some() {
        updated.audio_output_device = output_device;
    }
    save_settings_cmd(updated, app, state)
}
