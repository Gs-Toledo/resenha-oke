pub mod audio;
pub mod commands;
pub mod library;
pub mod lyrics;
pub mod models;
pub mod paths;
pub mod queue;
pub mod separation;
pub mod settings;
pub mod tools;
pub mod youtube;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{Emitter, Manager};
use tokio::sync::Notify;

use crate::audio::AudioEngine;
use crate::commands::AppState;
use crate::library::LibraryStore;
use crate::models::MicMode;
use crate::paths::AppPaths;
use crate::queue::{prepare_queue_item, QueueManager};
use crate::settings::load_settings;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = AppPaths::default_windows().expect("falha ao resolver %LOCALAPPDATA%");
    let _ = paths.ensure_dirs();
    let initial_settings = load_settings(&paths);
    let library = Arc::new(Mutex::new(LibraryStore::load(&paths)));
    let queue = Arc::new(Mutex::new(QueueManager::new()));
    let settings = Arc::new(Mutex::new(initial_settings.clone()));
    let audio = Arc::new(AudioEngine::new());
    let queue_notify = Arc::new(Notify::new());

    if initial_settings.mic_mode == MicMode::Notebook {
        match audio.configure_mic(
            MicMode::Notebook,
            initial_settings.mic_input_device.clone(),
            initial_settings.audio_output_device.clone(),
        ) {
            Ok(()) => {
                audio.set_mic_settings(initial_settings.mic_volume, initial_settings.mic_reverb);
                if let Ok(mut q) = queue.lock() {
                    q.set_mic_active(true);
                }
            }
            Err(_) => {
                // Saved mic unavailable at startup (e.g. unplugged USB mic): fall back safely to Speaker
                if let Ok(mut s) = settings.lock() {
                    s.mic_mode = MicMode::Speaker;
                }
            }
        }
    }

    let state = AppState {
        paths: paths.clone(),
        settings: Arc::clone(&settings),
        library: Arc::clone(&library),
        queue: Arc::clone(&queue),
        audio: Arc::clone(&audio),
        queue_notify: Arc::clone(&queue_notify),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(move |app| {
            let handle = app.handle().clone();

            // Background queue worker: prepares item 0 first, then pre-converts item 1 when mic is off
            let w_handle = handle.clone();
            let w_paths = paths.clone();
            let w_queue = Arc::clone(&queue);
            let w_lib = Arc::clone(&library);
            let w_settings = Arc::clone(&settings);
            let w_notify = Arc::clone(&queue_notify);

            tauri::async_runtime::spawn(async move {
                loop {
                    let next = w_queue.lock().ok().and_then(|mut q| q.next_job_to_prepare());
                    if let Some((item, control)) = next {
                        let current_settings = w_settings
                            .lock()
                            .map(|s| s.clone())
                            .unwrap_or_default();
                        prepare_queue_item(
                            w_handle.clone(),
                            w_paths.clone(),
                            Arc::clone(&w_queue),
                            Arc::clone(&w_lib),
                            current_settings,
                            item,
                            control,
                        )
                        .await;
                    } else {
                        tokio::select! {
                            _ = w_notify.notified() => {},
                            _ = tokio::time::sleep(Duration::from_millis(500)) => {},
                        }
                    }
                }
            });

            // Master playback clock ticker (50 ms) for smooth lyrics & video drift sync
            let t_handle = handle.clone();
            let t_audio = Arc::clone(&audio);
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_millis(50));
                loop {
                    interval.tick().await;
                    let snap = t_audio.snapshot();
                    if snap.is_playing || snap.finished {
                        let _ = t_handle.emit("playback-tick", snap);
                    }
                }
            });

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Resenha-okê");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::install_tools,
            commands::update_yt_dlp_cmd,
            commands::search_youtube,
            commands::get_queue,
            commands::enqueue_song,
            commands::play_song_now,
            commands::remove_queue_item,
            commands::reorder_queue,
            commands::skip_next,
            commands::load_current_audio,
            commands::player_play,
            commands::player_pause,
            commands::player_stop,
            commands::player_seek,
            commands::player_set_volumes,
            commands::get_playback_snapshot,
            commands::get_song_lyrics,
            commands::set_lyrics_offset,
            commands::apply_lrclib_candidate,
            commands::regenerate_lyrics_whisper,
            commands::list_library,
            commands::delete_library_song,
            commands::clear_library_cache,
            commands::get_library_size,
            commands::get_settings,
            commands::save_settings_cmd,
            commands::list_audio_devices_cmd,
            commands::set_mic_mode_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Resenha-okê");
}
