use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;

use crate::models::{LyricsSource, SongMeta, SongMode};
use crate::paths::AppPaths;

#[derive(Debug, Clone)]
pub struct LibraryStore {
    paths: AppPaths,
    entries: HashMap<String, SongMeta>,
}

fn cache_key(video_id: &str, mode: SongMode) -> String {
    let suffix = match mode {
        SongMode::AlreadyKaraoke => "karaoke",
        SongMode::Converted => "converted",
    };
    format!("{}_{}", video_id, suffix)
}

fn is_valid_file(path: &Option<String>) -> bool {
    path.as_deref()
        .map(|p| fs::metadata(p).map(|m| m.is_file() && m.len() > 0).unwrap_or(false))
        .unwrap_or(false)
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(read) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in read.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

impl LibraryStore {
    pub fn load(paths: &AppPaths) -> Self {
        let _ = paths.ensure_dirs();
        let index_path = paths.library_dir().join("index.json");
        let entries = fs::read_to_string(&index_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<HashMap<String, SongMeta>>(&raw).ok())
            .unwrap_or_default();

        Self {
            paths: paths.clone(),
            entries,
        }
    }

    fn save_index(&self) -> Result<(), String> {
        self.paths.ensure_dirs()?;
        let target = self.paths.library_dir().join("index.json");
        let tmp = target.with_extension("json.tmp");
        let raw = serde_json::to_string_pretty(&self.entries)
            .map_err(|e| format!("Falha ao serializar índice da biblioteca: {}", e))?;
        fs::write(&tmp, raw)
            .map_err(|e| format!("Falha ao gravar índice temporário: {}", e))?;
        fs::rename(&tmp, &target).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Falha ao salvar índice da biblioteca: {}", e)
        })?;
        Ok(())
    }

    pub fn song_dir(&self, video_id: &str, mode: SongMode) -> PathBuf {
        self.paths.library_dir().join(cache_key(video_id, mode))
    }

    fn sanitize_meta(meta: &SongMeta) -> Option<SongMeta> {
        if !Self::is_meta_intact(meta) {
            return None;
        }
        let mut clean = meta.clone();
        if clean.mode == SongMode::Converted && !is_valid_file(&clean.video_path) {
            clean.video_path = None;
        }
        if !is_valid_file(&clean.lyrics_path) {
            clean.lyrics_path = None;
        }
        Some(clean)
    }

    pub fn list(&self) -> Vec<SongMeta> {
        let mut items: Vec<SongMeta> = self
            .entries
            .values()
            .filter_map(Self::sanitize_meta)
            .collect();
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        items
    }

    fn is_meta_intact(meta: &SongMeta) -> bool {
        match meta.mode {
            SongMode::AlreadyKaraoke => is_valid_file(&meta.video_path),
            SongMode::Converted => {
                is_valid_file(&meta.instrumental_path) && is_valid_file(&meta.vocals_path)
            }
        }
    }

    pub fn get_valid_cache(&self, video_id: &str, mode: SongMode) -> Option<SongMeta> {
        let key = cache_key(video_id, mode);
        let meta = self.entries.get(&key)?;
        Self::sanitize_meta(meta)
    }

    pub fn upsert(&mut self, mut meta: SongMeta) -> Result<(), String> {
        if meta.updated_at.is_empty() {
            meta.updated_at = Utc::now().to_rfc3339();
        }
        let key = cache_key(&meta.video_id, meta.mode);
        let song_dir = self.song_dir(&meta.video_id, meta.mode);
        let _ = fs::create_dir_all(&song_dir);
        if let Ok(json) = serde_json::to_string_pretty(&meta) {
            let _ = fs::write(song_dir.join("meta.json"), json);
        }
        self.entries.insert(key, meta);
        self.save_index()
    }

    pub fn update_lyrics(
        &mut self,
        video_id: &str,
        mode: SongMode,
        lrc_text: &str,
        source: LyricsSource,
        offset_sec: f64,
    ) -> Result<SongMeta, String> {
        let key = cache_key(video_id, mode);
        let song_dir = self.song_dir(video_id, mode);
        let meta = self
            .entries
            .get_mut(&key)
            .ok_or_else(|| "Música não encontrada na biblioteca local.".to_string())?;

        fs::create_dir_all(&song_dir)
            .map_err(|e| format!("Falha ao criar pasta da música: {}", e))?;
        let lrc_path = song_dir.join("lyrics.lrc");
        fs::write(&lrc_path, lrc_text)
            .map_err(|e| format!("Falha ao salvar lyrics.lrc: {}", e))?;

        meta.lyrics_path = Some(lrc_path.to_string_lossy().to_string());
        meta.lyrics_source = source;
        meta.lyrics_offset_sec = offset_sec;
        meta.updated_at = Utc::now().to_rfc3339();
        let cloned = meta.clone();

        if let Ok(json) = serde_json::to_string_pretty(&cloned) {
            let _ = fs::write(song_dir.join("meta.json"), json);
        }
        self.save_index()?;
        Ok(cloned)
    }

    pub fn update_lyrics_offset(
        &mut self,
        video_id: &str,
        mode: SongMode,
        offset_sec: f64,
    ) -> Result<SongMeta, String> {
        let key = cache_key(video_id, mode);
        let song_dir = self.song_dir(video_id, mode);
        let meta = self
            .entries
            .get_mut(&key)
            .ok_or_else(|| "Música não encontrada na biblioteca local.".to_string())?;
        meta.lyrics_offset_sec = offset_sec;
        meta.updated_at = Utc::now().to_rfc3339();
        let cloned = meta.clone();
        if let Ok(json) = serde_json::to_string_pretty(&cloned) {
            let _ = fs::write(song_dir.join("meta.json"), json);
        }
        self.save_index()?;
        Ok(cloned)
    }

    pub fn delete_song(&mut self, video_id: &str, mode: SongMode) -> Result<(), String> {
        let key = cache_key(video_id, mode);
        let dir = self.song_dir(video_id, mode);
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .map_err(|e| format!("Falha ao remover arquivos da música (feche/pare a reprodução primeiro): {}", e))?;
        }
        self.entries.remove(&key);
        self.save_index()
    }

    pub fn clear_all(&mut self) -> Result<(), String> {
        let lib_dir = self.paths.library_dir();
        let mut errors = Vec::new();
        if lib_dir.exists() {
            for entry in fs::read_dir(&lib_dir).into_iter().flatten().flatten() {
                let p = entry.path();
                if p.file_name().and_then(|n| n.to_str()) == Some("index.json") {
                    continue;
                }
                let res = if p.is_dir() {
                    fs::remove_dir_all(&p)
                } else {
                    fs::remove_file(&p)
                };
                if let Err(e) = res {
                    errors.push(format!("{:?}: {}", p.file_name().unwrap_or_default(), e));
                }
            }
        }
        self.entries.retain(|_, meta| Self::is_meta_intact(meta));
        self.save_index()?;
        if !errors.is_empty() {
            return Err(format!(
                "Alguns arquivos estavam em uso e não puderam ser apagados: {}",
                errors.join("; ")
            ));
        }
        Ok(())
    }

    pub fn total_size_bytes(&self) -> u64 {
        dir_size_bytes(&self.paths.library_dir())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_meta(paths: &AppPaths, video_id: &str, mode: SongMode) -> SongMeta {
        let suffix = match mode {
            SongMode::AlreadyKaraoke => "karaoke",
            SongMode::Converted => "converted",
        };
        let dir = paths.library_dir().join(format!("{}_{}", video_id, suffix));
        fs::create_dir_all(&dir).unwrap();
        let (video_path, inst_path, voc_path, lrc_path) = match mode {
            SongMode::AlreadyKaraoke => {
                let vp = dir.join("video.mp4");
                fs::write(&vp, b"fake-mp4-data").unwrap();
                (Some(vp.to_string_lossy().to_string()), None, None, None)
            }
            SongMode::Converted => {
                let ip = dir.join("instrumental.wav");
                let vp = dir.join("vocals.wav");
                let lp = dir.join("lyrics.lrc");
                fs::write(&ip, b"fake-inst-1234567890").unwrap();
                fs::write(&vp, b"fake-voc-1234567890").unwrap();
                fs::write(&lp, "[00:01.00]Teste\n").unwrap();
                (
                    None,
                    Some(ip.to_string_lossy().to_string()),
                    Some(vp.to_string_lossy().to_string()),
                    Some(lp.to_string_lossy().to_string()),
                )
            }
        };

        SongMeta {
            video_id: video_id.to_string(),
            mode,
            title: "Evidências".into(),
            channel: "Chitãozinho".into(),
            duration_sec: Some(240.0),
            thumbnail_url: "https://i.ytimg.com/vi/abc/hqdefault.jpg".into(),
            video_path,
            instrumental_path: inst_path,
            vocals_path: voc_path,
            lyrics_path: lrc_path,
            lyrics_source: LyricsSource::Lrclib,
            lyrics_offset_sec: 0.0,
            lyrics_candidates: vec![],
            updated_at: "2026-12-31T12:00:00Z".into(),
        }
    }

    #[test]
    fn test_upsert_and_reload_persists_song_meta() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let meta = sample_meta(&paths, "vid12345678", SongMode::Converted);
        store.upsert(meta).unwrap();

        let reloaded = LibraryStore::load(&paths);
        let hit = reloaded.get_valid_cache("vid12345678", SongMode::Converted);
        assert!(hit.is_some());
        assert_eq!(hit.unwrap().title, "Evidências");
    }

    #[test]
    fn test_missing_stem_file_invalidates_cache_hit() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let meta = sample_meta(&paths, "vid12345678", SongMode::Converted);
        let voc = meta.vocals_path.clone().unwrap();
        store.upsert(meta).unwrap();

        fs::remove_file(voc).unwrap();
        assert!(store
            .get_valid_cache("vid12345678", SongMode::Converted)
            .is_none());
    }

    #[test]
    fn test_karaoke_and_converted_modes_do_not_collide() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let meta = sample_meta(&paths, "vid12345678", SongMode::AlreadyKaraoke);
        store.upsert(meta).unwrap();

        assert!(store
            .get_valid_cache("vid12345678", SongMode::AlreadyKaraoke)
            .is_some());
        assert!(store
            .get_valid_cache("vid12345678", SongMode::Converted)
            .is_none());
    }

    #[test]
    fn test_update_lyrics_persists_lrc_and_offset() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let meta = sample_meta(&paths, "vid12345678", SongMode::Converted);
        store.upsert(meta).unwrap();

        let updated = store
            .update_lyrics(
                "vid12345678",
                SongMode::Converted,
                "[00:05.00]Nova letra\n",
                LyricsSource::Whisper,
                0.5,
            )
            .unwrap();
        assert_eq!(updated.lyrics_source, LyricsSource::Whisper);
        assert!((updated.lyrics_offset_sec - 0.5).abs() < 1e-6);
        let content = fs::read_to_string(updated.lyrics_path.unwrap()).unwrap();
        assert!(content.contains("Nova letra"));
    }

    #[test]
    fn test_delete_song_and_total_size() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let meta = sample_meta(&paths, "vid12345678", SongMode::Converted);
        store.upsert(meta).unwrap();

        let before = store.total_size_bytes();
        assert!(before > 0);
        store.delete_song("vid12345678", SongMode::Converted).unwrap();
        assert!(store.list().is_empty());
        let after = store.total_size_bytes();
        assert!(after < before);
    }

    #[test]
    fn test_deleted_optional_video_on_converted_song_sanitizes_video_path() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let mut store = LibraryStore::load(&paths);
        let mut meta = sample_meta(&paths, "vid12345678", SongMode::Converted);
        let video_file = paths
            .library_dir()
            .join("vid12345678_converted")
            .join("video.mp4");
        fs::write(&video_file, b"mp4").unwrap();
        meta.video_path = Some(video_file.to_string_lossy().to_string());
        store.upsert(meta).unwrap();

        fs::remove_file(&video_file).unwrap();
        let hit = store
            .get_valid_cache("vid12345678", SongMode::Converted)
            .expect("stems still intact, should still cache-hit");
        assert_eq!(hit.video_path, None);
    }
}
