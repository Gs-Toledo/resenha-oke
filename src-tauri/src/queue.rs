use std::fs;
use std::path::{Path, PathBuf};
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
        self.reconcile_active_job_priority();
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
        self.reconcile_active_job_priority();
        self.items.len() != before
    }

    pub fn remove_by_video(&mut self, video_id: &str, mode: SongMode) -> bool {
        let matching_ids: Vec<String> = self
            .items
            .iter()
            .filter(|i| i.video_id == video_id && i.mode == mode)
            .map(|i| i.id.clone())
            .collect();
        let mut removed = false;
        for id in matching_ids {
            removed |= self.remove(&id);
        }
        removed
    }

    pub fn clear_all(&mut self) {
        if let Some(ref active) = self.active_job {
            active.control.cancel.store(true, Ordering::SeqCst);
            active.control.pause.store(false, Ordering::SeqCst);
        }
        self.items.clear();
    }

    pub fn reorder(&mut self, from_idx: usize, to_idx: usize) -> bool {
        if from_idx >= self.items.len() || to_idx >= self.items.len() || from_idx == to_idx {
            return false;
        }
        let item = self.items.remove(from_idx);
        self.items.insert(to_idx, item);
        self.reconcile_active_job_priority();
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
        self.reconcile_active_job_priority();
        self.items.first().cloned()
    }

    /// Ensures active job pause state ALWAYS matches its current index & `mic_active`:
    /// - Promoted to index 0 => unpause immediately and restore prior status.
    /// - Background (index >= 1) while `mic_active` => pause immediately.
    fn reconcile_active_job_priority(&mut self) {
        if let Some(ref mut job) = self.active_job {
            if let Some(idx) = self.items.iter().position(|i| i.id == job.item_id) {
                let should_pause = self.mic_active && idx > 0;
                if should_pause {
                    job.control.pause.store(true, Ordering::SeqCst);
                    if self.items[idx].status != QueueStatus::PausedForMic {
                        job.last_status_before_pause = Some(self.items[idx].status.clone());
                        self.items[idx].status = QueueStatus::PausedForMic;
                    }
                } else {
                    job.control.pause.store(false, Ordering::SeqCst);
                    if self.items[idx].status == QueueStatus::PausedForMic {
                        let prev = job
                            .last_status_before_pause
                            .take()
                            .unwrap_or(QueueStatus::Pending);
                        self.items[idx].status = prev;
                    }
                }
            }
        }
    }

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
        if let Some(ref mut job) = self.active_job {
            if job.item_id == item_id && job.control.pause.load(Ordering::SeqCst) {
                // Keep PausedForMic visible while paused, remembering the real next status for resume
                job.last_status_before_pause = Some(status);
                return;
            }
        }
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

    /// Unified cancel-cleanup: if the cancelled item is still in the queue (e.g. preempted by Play Now),
    /// reset it to `Pending` so the scheduler picks it back up later.
    pub fn cancel_and_finish_job(&mut self, item_id: &str) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) {
            if item.status != QueueStatus::Ready {
                item.status = QueueStatus::Pending;
            }
        }
        self.finish_job(item_id);
    }

    pub fn set_mic_active(&mut self, active: bool) {
        self.mic_active = active;
        self.reconcile_active_job_priority();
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

fn move_staged_file(src: &Path, dst: &Path) -> Result<PathBuf, String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Falha ao criar pasta final {:?}: {}", parent, e))?;
    }
    if fs::rename(src, dst).is_ok() {
        return Ok(dst.to_path_buf());
    }
    fs::copy(src, dst).map_err(|e| format!("Falha ao mover arquivo final {:?}: {}", dst, e))?;
    let _ = fs::remove_file(src);
    Ok(dst.to_path_buf())
}

fn abort_cancelled(
    app: &AppHandle,
    queue: &Arc<Mutex<QueueManager>>,
    item_id: &str,
    work_dir: &Path,
) {
    let _ = fs::remove_dir_all(work_dir);
    if let Ok(mut q) = queue.lock() {
        q.cancel_and_finish_job(item_id);
    }
    emit_queue_update(app, queue);
}

/// Runs the preparation pipeline (Path A or Path B) for a single queue item,
/// staging all files inside `work_dir` and committing into `song_dir` only on full success.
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
    let _ = fs::create_dir_all(&work_dir);

    let result: Result<SongMeta, String> = match item.mode {
        SongMode::AlreadyKaraoke => {
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Downloading);
            }
            emit_queue_update(&app, &queue);

            let p_clone = paths.clone();
            let vid = item.video_id.clone();
            let stage_dir = work_dir.clone();
            let ck = cookies.clone();
            let cancel_flag = Arc::clone(&control.cancel);
            let dl_res = tokio::task::spawn_blocking(move || {
                download_karaoke_video(&p_clone, &vid, &stage_dir, ck.as_deref(), Some(&cancel_flag))
            })
            .await
            .map_err(|e| format!("Erro interno no download: {}", e))
            .and_then(|r| r);

            if control.cancel.load(Ordering::SeqCst)
                || dl_res.as_ref().err().map(|s| s == "CANCELLED").unwrap_or(false)
            {
                abort_cancelled(&app, &queue, &item.id, &work_dir);
                return;
            }

            dl_res.and_then(|staged_mp4| {
                let final_mp4 = move_staged_file(&staged_mp4, &song_dir.join("video.mp4"))?;
                Ok(SongMeta {
                    video_id: item.video_id.clone(),
                    mode: SongMode::AlreadyKaraoke,
                    title: item.title.clone(),
                    channel: item.channel.clone(),
                    duration_sec: item.duration_sec,
                    thumbnail_url: item.thumbnail_url.clone(),
                    video_path: Some(final_mp4.to_string_lossy().to_string()),
                    instrumental_path: None,
                    vocals_path: None,
                    lyrics_path: None,
                    lyrics_source: LyricsSource::None,
                    lyrics_offset_sec: 0.0,
                    lyrics_candidates: Vec::new(),
                    updated_at: Utc::now().to_rfc3339(),
                })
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
            let cancel_flag = Arc::clone(&control.cancel);

            let media_res = tokio::task::spawn_blocking(move || {
                download_normal_media(
                    &p_clone,
                    &vid,
                    &dl_dir,
                    dl_video,
                    ck.as_deref(),
                    Some(&cancel_flag),
                )
            })
            .await
            .map_err(|e| format!("Erro interno no download: {}", e))
            .and_then(|r| r);

            if control.cancel.load(Ordering::SeqCst)
                || media_res
                    .as_ref()
                    .err()
                    .map(|s| s == "CANCELLED")
                    .unwrap_or(false)
            {
                abort_cancelled(&app, &queue, &item.id, &work_dir);
                return;
            }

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

            // 2. Vocal Separation staged inside work_dir (never leaves partial files in library/)
            if let Ok(mut q) = queue.lock() {
                q.update_status(&item.id, QueueStatus::Separating { progress: 0.0 });
            }
            emit_queue_update(&app, &queue);

            let staged_inst = work_dir.join("instrumental.wav");
            let staged_voc = work_dir.join("vocals.wav");

            let p_sep = paths.clone();
            let audio_in = media.audio_wav.clone();
            let inst_out = staged_inst.clone();
            let voc_out = staged_voc.clone();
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
                            q.update_status(
                                &item_id_prog,
                                QueueStatus::Separating { progress: pct },
                            );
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
                    abort_cancelled(&app, &queue, &item.id, &work_dir);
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
                abort_cancelled(&app, &queue, &item.id, &work_dir);
                return;
            }

            // 3. Synced lyrics cascade (respects pause/cancel before running local Whisper)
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
                &staged_voc,
                &work_dir,
                Some(control.clone()),
            )
            .await;

            if control.cancel.load(Ordering::SeqCst) {
                abort_cancelled(&app, &queue, &item.id, &work_dir);
                return;
            }

            // 4. Commit all staged files atomically into final `song_dir`
            let commit_res: Result<SongMeta, String> = (|| {
                let final_inst = move_staged_file(&staged_inst, &song_dir.join("instrumental.wav"))?;
                let final_voc = move_staged_file(&staged_voc, &song_dir.join("vocals.wav"))?;
                let final_video = if let Some(ref src_mp4) = media.video_mp4 {
                    Some(move_staged_file(src_mp4, &song_dir.join("video.mp4"))?)
                } else {
                    None
                };
                let lrc_path = song_dir.join("lyrics.lrc");
                let lrc_text = serialize_lrc(&lyrics_res.lines);
                fs::write(&lrc_path, lrc_text)
                    .map_err(|e| format!("Falha ao gravar lyrics.lrc: {}", e))?;

                Ok(SongMeta {
                    video_id: item.video_id.clone(),
                    mode: SongMode::Converted,
                    title: item.title.clone(),
                    channel: item.channel.clone(),
                    duration_sec: item.duration_sec,
                    thumbnail_url: item.thumbnail_url.clone(),
                    video_path: final_video.map(|p| p.to_string_lossy().to_string()),
                    instrumental_path: Some(final_inst.to_string_lossy().to_string()),
                    vocals_path: Some(final_voc.to_string_lossy().to_string()),
                    lyrics_path: Some(lrc_path.to_string_lossy().to_string()),
                    lyrics_source: lyrics_res.source,
                    lyrics_offset_sec: 0.0,
                    lyrics_candidates: lyrics_res.candidates,
                    updated_at: Utc::now().to_rfc3339(),
                })
            })();

            if commit_res.is_err() {
                let _ = fs::remove_dir_all(&song_dir);
            }
            commit_res
        }
    };

    let _ = fs::remove_dir_all(&work_dir);

    match result {
        Ok(meta) => {
            if let Ok(mut lib) = library.lock() {
                let _ = lib.upsert(meta.clone());
            }
            let _ = app.emit("library-updated", ());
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

    #[test]
    fn test_promoting_paused_background_job_to_head_unpauses_it() {
        let mut q = QueueManager::new();
        let head = q.enqueue(req("a", SongMode::Converted));
        q.mark_ready(&head.id, ready_meta("a", SongMode::Converted));
        let bg = q.enqueue(req("b", SongMode::Converted));

        let (_job, bg_ctrl) = q.next_job_to_prepare().unwrap();
        q.set_mic_active(true);
        assert!(bg_ctrl.pause.load(Ordering::SeqCst));
        assert_eq!(q.items()[1].status, QueueStatus::PausedForMic);

        q.advance_next();
        assert_eq!(q.items()[0].id, bg.id);
        assert!(!bg_ctrl.pause.load(Ordering::SeqCst));
        assert_ne!(q.items()[0].status, QueueStatus::PausedForMic);
    }

    #[test]
    fn test_cancel_and_reset_if_present_makes_preempted_item_runnable_again() {
        let mut q = QueueManager::new();
        let head = q.enqueue(req("a", SongMode::Converted));
        q.mark_ready(&head.id, ready_meta("a", SongMode::Converted));
        let bg = q.enqueue(req("b", SongMode::Converted));

        let (_job, _ctrl) = q.next_job_to_prepare().unwrap();
        q.update_status(&bg.id, QueueStatus::Downloading);
        let _urgent = q.play_now(req("c", SongMode::Converted));

        q.cancel_and_finish_job(&bg.id);
        let bg_now = q.items().into_iter().find(|i| i.id == bg.id).unwrap();
        assert_eq!(bg_now.status, QueueStatus::Pending);
    }
}
