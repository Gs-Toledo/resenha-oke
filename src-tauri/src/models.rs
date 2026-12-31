use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SongMode {
    AlreadyKaraoke,
    Converted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicMode {
    Speaker,
    Notebook,
}

impl Default for MicMode {
    fn default() -> Self {
        Self::Speaker
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub mic_mode: MicMode,
    pub mic_input_device: Option<String>,
    pub audio_output_device: Option<String>,
    pub mic_volume: f32,
    pub mic_reverb: bool,
    pub guide_vocal_default: f32,
    pub download_video_for_converted: bool,
    pub use_directml: bool,
    pub cookies_file: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mic_mode: MicMode::Speaker,
            mic_input_device: None,
            audio_output_device: None,
            mic_volume: 0.85,
            mic_reverb: false,
            guide_vocal_default: 0.0,
            download_video_for_converted: true,
            use_directml: true,
            cookies_file: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolId {
    YtDlp,
    Ffmpeg,
    OnnxRuntime,
    MdxModel,
    WhisperCli,
    WhisperModel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub id: ToolId,
    pub label: String,
    pub installed: bool,
    pub required_for_karaoke: bool,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgressEvent {
    pub id: ToolId,
    pub label: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub stage: String,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub tools: Vec<ToolStatus>,
    pub karaoke_ready: bool,
    pub all_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_sec: Option<f64>,
    pub thumbnail_url: String,
    pub suggested_karaoke: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLine {
    pub time_sec: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsCandidate {
    pub id: i64,
    pub track_name: String,
    pub artist_name: String,
    pub duration_sec: Option<f64>,
    pub synced_lyrics: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsSource {
    Lrclib,
    YouTubeCaptions,
    Whisper,
    None,
}

impl Default for LyricsSource {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongMeta {
    pub video_id: String,
    pub mode: SongMode,
    pub title: String,
    pub channel: String,
    pub duration_sec: Option<f64>,
    pub thumbnail_url: String,
    pub video_path: Option<String>,
    pub instrumental_path: Option<String>,
    pub vocals_path: Option<String>,
    pub lyrics_path: Option<String>,
    pub lyrics_source: LyricsSource,
    pub lyrics_offset_sec: f64,
    pub lyrics_candidates: Vec<LyricsCandidate>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum QueueStatus {
    Pending,
    Downloading,
    Separating { progress: f32 },
    FetchingLyrics,
    PausedForMic,
    Ready,
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_sec: Option<f64>,
    pub thumbnail_url: String,
    pub mode: SongMode,
    pub status: QueueStatus,
    pub song_meta: Option<SongMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSnapshot {
    pub is_playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub finished: bool,
    pub mic_active: bool,
}
