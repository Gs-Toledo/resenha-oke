use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::library::LibraryStore;
use crate::lyrics::{resolve_lyrics_cascade, serialize_lrc};
use crate::models::{AppSettings, LyricsSource, QueueItem, QueueStatus, SongMeta, SongMode};
use crate::paths::AppPaths;
use crate::separation::{separate_vocals, SeparationControl, SeparationError};
use crate::youtube::{download_karaoke_video, download_normal_media};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueRequest {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_sec: Option<f64>,
    pub thumbnail_url: String,
    pub mode: SongMode,
}

#[derive(Debug, Clone)]
struct ActiveJob {
    item_id: String,
    control: SeparationControl,
    last_status_before_pause: Option<QueueStatus>,
}

#[derive(Debug, Default)]
pub struct QueueManager {
    items: Vec<QueueItem>,
    active_job: Option<ActiveJob>,
    mic_active: bool,
}

impl QueueManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> Vec<QueueItem> {
        self.items.clone()
    }

    pub fn enqueue(&mut self, req: EnqueueRequest) -> QueueItem {
        let item = QueueItem {
            id: Uuid::new_v4().to_string(),
            video_id: req.video_id,
            title: req.title,
            channel: req.channel,
            duration_sec: req.duration_sec,
            thumbnail_url: req.thumbnail_url,
            mode: req.mode,
            status: QueueStatus::Pending,
            song_meta: None,
        };
        self.items.push(item.clone());
        item
    }

    pub fn play_now(&mut self, req: EnqueueRequest) -> QueueItem {
        // Cancel any currently running preparation job so the urgent song starts immediately
        if let Some(ref active) = self.active_job {
            active.control.cancel.store(true, Ordering::SeqCst);
            active.control.pause.store(false, Ordering::SeqCst);
        }

        let item = QueueItem {
            id: Uuid::new_v4().to_string(),
            video_id: req.video_id,
            title: req.title,
            channel: req.channel,
            duration_sec: req.duration_sec,
            thumbnail_url: req.thumbnail_url,
            mode: req.mode,
            status: QueueStatus::Pending,
            song_meta: None,
        };
        self.items.insert(0, item.clone());
        item
    }

    pub fn remove(&mut self, item_id: &str) -> bool {
        if let Some(ref active) = self.active_job {
            if active.item_id == item_id {
                active.control.cancel.store(true, Ordering::SeqCst);
                active.control.pause.store(false, Ordering::SeqCst);
            }
        }
        let before = self.items.len();
        self.items.retain(|i| i.id != item_id);
        self.items.len() != before
    }

    pub fn reorder(&mut self, from_idx: usize, to_idx: usize) -> bool {
        if from_idx >= self.items.len() || to_idx >= self.items.len() || from_idx == to_idx {
            return false;
        }
        let item = self.items.remove(from_idx);
        self.items.insert(to_idx, item);
        true
    }

    pub fn advance_next(&mut self) -> Option<QueueItem> {
        if !self.items.is_empty() {
            let removed = self.items.remove(0);
            if let Some(ref active) = self.active_job {
                if active.item_id == removed.id {
                    active.control.cancel.store(true, Ordering::SeqCst);
                    active.control.pause.store(false, Ordering::SeqCst);
                }
            }
        }
        self.items.first().cloned()
    }

    /// Selects the highest-priority item needing preparation:
    /// - Index 0 (current song) always prepares (even if mic is active).
    /// - Index 1 (next song) pre-converts in background only when `mic_active == false`.
    pub fn next_job_to_prepare(&mut self) -> Option<(QueueItem, SeparationControl)> {
        if self.active_job.is_some() {
            return None;
        }
        let max_idx = if self.mic_active { 1 } else { 2 };
        for idx in 0..self.items.len().min(max_idx) {
            let needs_prep = matches!(
                self.items[idx].status,
                QueueStatus::Pending | QueueStatus::PausedForMic
            );
            if needs_prep {
                if idx > 0 && self.mic_active {
                    self.items[idx].status = QueueStatus::PausedForMic;
                    continue;
                }
                let control = SeparationControl::default();
                let item = self.items[idx].clone();
                self.active_job = Some(ActiveJob {
                    item_id: item.id.clone(),
                    control: control.clone(),
                    last_status_before_pause: None,
                });
                return Some((item, control));
            }
        }
        None
    }

    pub fn update_status(&mut self, item_id: &str, status: QueueStatus) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) {
            item.status = status;
        }
    }

    pub fn mark_ready(&mut self, item_id: &str, meta: SongMeta) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) {
            item.song_meta = Some(meta);
            item.status = QueueStatus::Ready;
        }
    }

    pub fn sync_meta_for_video(&mut self, meta: &SongMeta) {
        for item in &mut self.items {
            if item.video_id == meta.video_id && item.mode == meta.mode {
                item.song_meta = Some(meta.clone());
            }
        }
    }

    pub fn finish_job(&mut self, item_id: &str) {
        if let Some(ref active) = self.active_job {
            if active.item_id == item_id {
                self.active_job = None;
            }
        }
    }

    pub fn set_mic_active(&mut self, active: bool) {
        self.mic_active = active;
        if let Some(ref mut job) = self.active_job {
            let idx = self.items.iter().position(|i| i.id == job.item_id);
            let is_background = idx.map(|i| i > 0).unwrap_or(false);
            if is_background {
                if active {
                    job.control.pause.store(true, Ordering::SeqCst);
                    if let Some(i) = idx {
                        if self.items[i].status != QueueStatus::PausedForMic {
                            job.last_status_before_pause = Some(self.items[i].status.clone());
                            self.items[i].status = QueueStatus::PausedForMic;
                        }
                    }
                } else {
                    job.control.pause.store(false, Ordering::SeqCst);
                    if let Some(i) = idx {
                        if self.items[i].status == QueueStatus::PausedForMic {
                            let prev = job
                                .last_status_before_pause
                                .take()
                                .unwrap_or(QueueStatus::Pending);
                            self.items[i].status = prev;
                        }
                    }
                }
            }
        }
    }

    pub fn is_mic_active(&self) -> bool {
        self.mic_active
    }

    pub fn active_control_for(&self, item_id: &str) -> Option<SeparationControl> {
        self.active_job
            .as_ref()
            .filter(|j| j.item_id == item_id)
            .map(|j| j.control.clone())
    }
}

pub fn emit_queue_update(app: &AppHandle, queue: &Arc<Mutex<QueueManager>>) {
    if let Ok(q) = queue.lock() {
        let _ = app.emit("queue-updated", q.items());
    }
}

/// Runs the preparation pipeline (Path A or Path B) for a single queue item.
pub async fn prepare_queue_item(
    app: AppHandle,
    paths: AppPaths,
    queue: Arc<Mutex<QueueManager>>,
    library: Arc<Mutex<LibraryStore>>,
    settings: AppSettings,
    item: QueueItem,
    control: SeparationControl,
) {
    let cookies: Option<PathBuf> = settings
        .cookies_file
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);

    // 1. Check persistent local library cache first
    let cached = library
        .lock()
        .ok()
        .and_then(|lib| lib.get_valid_cache(&item.video_id, item.mode));
    if let Some(meta) = cached {
        if let Ok(mut q) = queue.lock() {
            q.mark_ready(&item.id, meta);
            q.finish_job(&item.id);
        }
        emit_queue_update(&app, &queue);
        return;
    }

    let song_dir = library
        .lock()
        .map(|lib| lib.song_dir(&item.video_id, item.mode))
        .unwrap_or_else(|_| paths.library_dir().join(&item.video_id));
    let work_dir = paths.temp_dir().join(&item.id);
    let _ = fs::create_dir_all(&song_dir);
    let _ = fs::create_dir_all(&work_dir);

    let result: Result<SongMeta, String> = match item.mode {
        SongMode::AlreadyKaraoke => {
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Downloading);
            }
            emit_queue_update(&app, &queue);

            let p_clone = paths.clone();
            let vid = item.video_id.clone();
            let out_dir = song_dir.clone();
            let ck = cookies.clone();
            let dl_res = tokio::task::spawn_blocking(move || {
                download_karaoke_video(&p_clone, &vid, &out_dir, ck.as_deref())
            })
            .await
            .map_err(|e| format!("Erro interno no download: {}", e))
            .and_then(|r| r);

            if control.cancel.load(Ordering::SeqCst) {
                let _ = fs::remove_dir_all(&work_dir);
                if let Ok(mut q) = queue.lock() {
                    q.finish_job(&item.id);
                }
                emit_queue_update(&app, &queue);
                return;
            }

            dl_res.map(|mp4_path| SongMeta {
                video_id: item.video_id.clone(),
                mode: SongMode::AlreadyKaraoke,
                title: item.title.clone(),
                channel: item.channel.clone(),
                duration_sec: item.duration_sec,
                thumbnail_url: item.thumbnail_url.clone(),
                video_path: Some(mp4_path.to_string_lossy().to_string()),
                instrumental_path: None,
                vocals_path: None,
                lyrics_path: None,
                lyrics_source: LyricsSource::None,
                lyrics_offset_sec: 0.0,
                lyrics_candidates: Vec::new(),
                updated_at: Utc::now().to_rfc3339(),
            })
        }
        SongMode::Converted => {
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Downloading);
            }
            emit_queue_update(&app, &queue);

            let p_clone = paths.clone();
            let vid = item.video_id.clone();
            let dl_dir = work_dir.clone();
            let dl_video = settings.download_video_for_converted;
            let ck = cookies.clone();

            let media_res = tokio::task::spawn_blocking(move || {
                download_normal_media(&p_clone, &vid, &dl_dir, dl_video, ck.as_deref())
            })
            .await
            .map_err(|e| format!("Erro interno no download: {}", e))
            .and_then(|r| r);

            let media = match media_res {
                Ok(m) => m,
                Err(e) => {
                    let _ = fs::remove_dir_all(&work_dir);
                    if let Ok(mut q) = queue.lock() {
                        q.update_status(&item.id, QueueStatus::Error { message: e });
                        q.finish_job(&item.id);
                    }
                    emit_queue_update(&app, &queue);
                    return;
                }
            };

            if control.cancel.load(Ordering::SeqCst) {
                let _ = fs::remove_dir_all(&work_dir);
                if let Ok(mut q) = queue.lock() {
                    q.finish_job(&item.id);
                }
                emit_queue_update(&app, &queue);
                return;
            }

            // Move optional background video into song_dir
            let final_video_path = if let Some(ref src_mp4) = media.video_mp4 {
                let dst = song_dir.join("video.mp4");
                let _ = fs::remove_file(&dst);
                if fs::rename(src_mp4, &dst).is_ok() {
                    Some(dst)
                } else if fs::copy(src_mp4, &dst).is_ok() {
                    Some(dst)
                } else {
                    None
                }
            } else {
                None
            };

            // 2. Vocal Separation (MDX-Net 2-stem)
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Separating { progress: 0.0 });
            }
            emit_queue_update(&app, &queue);

            let inst_path = song_dir.join("instrumental.wav");
            let voc_path = song_dir.join("vocals.wav");

            let p_sep = paths.clone();
            let audio_in = media.audio_wav.clone();
            let inst_out = inst_path.clone();
            let voc_out = voc_path.clone();
            let use_dml = settings.use_directml;
            let ctrl_sep = control.clone();
            let app_prog = app.clone();
            let q_prog = Arc::clone(&queue);
            let item_id_prog = item.id.clone();

            let sep_res = tokio::task::spawn_blocking(move || {
                separate_vocals(
                    &p_sep,
                    &audio_in,
                    &inst_out,
                    &voc_out,
                    use_dml,
                    &ctrl_sep,
                    |pct| {
                        if let Ok(mut q) = q_prog.lock() {
                            if !ctrl_sep.pause.load(Ordering::SeqCst) {
                                q.update_status(
                                    &item_id_prog,
                                    QueueStatus::Separating { progress: pct },
                                );
                            }
                        }
                        emit_queue_update(&app_prog, &q_prog);
                    },
                )
            })
            .await
            .map_err(|e| SeparationError::Failed(format!("Erro interno na separação: {}", e)))
            .and_then(|r| r);

            match sep_res {
                Ok(_) => {}
                Err(SeparationError::Cancelled) => {
                    let _ = fs::remove_dir_all(&work_dir);
                    if let Ok(mut q) = queue.lock() {
                        if q.items().iter().any(|i| i.id == item.id) {
                            q.update_status(&item.id, QueueStatus::Pending);
                        }
                        q.finish_job(&item.id);
                    }
                    emit_queue_update(&app, &queue);
                    return;
                }
                Err(e) => {
                    let _ = fs::remove_dir_all(&work_dir);
                    if let Ok(mut q) = queue.lock() {
                        q.update_status(
                            &item.id,
                            QueueStatus::Error {
                                message: e.to_string(),
                            },
                        );
                        q.finish_job(&item.id);
                    }
                    emit_queue_update(&app, &queue);
                    return;
                }
            }

            if control.cancel.load(Ordering::SeqCst) {
                let _ = fs::remove_dir_all(&work_dir);
                if let Ok(mut q) = queue.lock() {
                    q.finish_job(&item.id);
                }
                emit_queue_update(&app, &queue);
                return;
            }

            // 3. Synced lyrics cascade (LRCLIB -> YouTube captions -> Whisper local)
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::FetchingLyrics);
            }
            emit_queue_update(&app, &queue);

            let lyrics_res = resolve_lyrics_cascade(
                &paths,
                &item.title,
                &item.channel,
                item.duration_sec,
                media.subtitles_vtt.as_deref(),
                &voc_path,
                &work_dir,
            )
            .await;

            let lrc_path = song_dir.join("lyrics.lrc");
            let lrc_text = serialize_lrc(&lyrics_res.lines);
            let _ = fs::write(&lrc_path, lrc_text);

            Ok(SongMeta {
                video_id: item.video_id.clone(),
                mode: SongMode::Converted,
                title: item.title.clone(),
                channel: item.channel.clone(),
                duration_sec: item.duration_sec,
                thumbnail_url: item.thumbnail_url.clone(),
                video_path: final_video_path.map(|p| p.to_string_lossy().to_string()),
                instrumental_path: Some(inst_path.to_string_lossy().to_string()),
                vocals_path: Some(voc_path.to_string_lossy().to_string()),
                lyrics_path: Some(lrc_path.to_string_lossy().to_string()),
                lyrics_source: lyrics_res.source,
                lyrics_offset_sec: 0.0,
                lyrics_candidates: lyrics_res.candidates,
                updated_at: Utc::now().to_rfc3339(),
            })
        }
    };

    let _ = fs::remove_dir_all(&work_dir);

    match result {
        Ok(meta) => {
            if let Ok(mut lib) = library.lock() {
                let _ = lib.upsert(meta.clone());
            }
            if let Ok(mut q) = queue.lock() {
                q.mark_ready(&item.id, meta);
                q.finish_job(&item.id);
            }
        }
        Err(message) => {
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Error { message });
                q.finish_job(&item.id);
            }
        }
    }

    emit_queue_update(&app, &queue);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(id: &str, mode: SongMode) -> EnqueueRequest {
        EnqueueRequest {
            video_id: id.into(),
            title: format!("Song {}", id),
            channel: "Channel".into(),
            duration_sec: Some(180.0),
            thumbnail_url: "https://example.com/t.jpg".into(),
            mode,
        }
    }

    fn ready_meta(id: &str, mode: SongMode) -> SongMeta {
        SongMeta {
            video_id: id.into(),
            mode,
            title: format!("Song {}", id),
            channel: "Channel".into(),
            duration_sec: Some(180.0),
            thumbnail_url: "https://example.com/t.jpg".into(),
            video_path: None,
            instrumental_path: Some("inst.wav".into()),
            vocals_path: Some("voc.wav".into()),
            lyrics_path: None,
            lyrics_source: LyricsSource::None,
            lyrics_offset_sec: 0.0,
            lyrics_candidates: vec![],
            updated_at: "2026-12-31T12:00:00Z".into(),
        }
    }

    #[test]
    fn test_enqueue_and_reorder_preserves_playing_head() {
        let mut q = QueueManager::new();
        let a = q.enqueue(req("a", SongMode::Converted));
        let b = q.enqueue(req("b", SongMode::Converted));
        let c = q.enqueue(req("c", SongMode::AlreadyKaraoke));

        assert!(q.reorder(2, 1));
        let ids: Vec<String> = q.items().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![a.id, c.id, b.id]);
    }

    #[test]
    fn test_play_now_preempts_background_job() {
        let mut q = QueueManager::new();
        let head = q.enqueue(req("a", SongMode::Converted));
        q.mark_ready(&head.id, ready_meta("a", SongMode::Converted));
        let bg = q.enqueue(req("b", SongMode::Converted));

        let (job, bg_ctrl) = q.next_job_to_prepare().expect("bg job should start");
        assert_eq!(job.id, bg.id);
        assert!(!bg_ctrl.cancel.load(Ordering::SeqCst));

        let urgent = q.play_now(req("c", SongMode::Converted));
        assert!(bg_ctrl.cancel.load(Ordering::SeqCst));
        assert_eq!(q.items()[0].id, urgent.id);
    }

    #[test]
    fn test_mic_active_pauses_background_preconversion_and_resumes() {
        let mut q = QueueManager::new();
        let head = q.enqueue(req("a", SongMode::Converted));
        q.mark_ready(&head.id, ready_meta("a", SongMode::Converted));
        let bg = q.enqueue(req("b", SongMode::Converted));

        let (job, bg_ctrl) = q.next_job_to_prepare().unwrap();
        assert_eq!(job.id, bg.id);

        q.set_mic_active(true);
        assert!(bg_ctrl.pause.load(Ordering::SeqCst));
        assert_eq!(q.items()[1].status, QueueStatus::PausedForMic);

        q.set_mic_active(false);
        assert!(!bg_ctrl.pause.load(Ordering::SeqCst));
    }

    #[test]
    fn test_remove_preparing_item_triggers_cancel() {
        let mut q = QueueManager::new();
        let item = q.enqueue(req("a", SongMode::Converted));
        let (_job, ctrl) = q.next_job_to_prepare().unwrap();

        assert!(q.remove(&item.id));
        assert!(ctrl.cancel.load(Ordering::SeqCst));
        assert!(q.items().is_empty());
    }
}
