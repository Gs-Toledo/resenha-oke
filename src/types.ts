export type SongMode = "already_karaoke" | "converted";
export type MicMode = "speaker" | "notebook";
export type ToolId =
  | "yt_dlp"
  | "ffmpeg"
  | "onnx_runtime"
  | "mdx_model"
  | "whisper_cli"
  | "whisper_model";
export type LyricsSource = "lrclib" | "you_tube_captions" | "whisper" | "none";

export interface AppSettings {
  micMode: MicMode;
  micInputDevice: string | null;
  audioOutputDevice: string | null;
  micVolume: number;
  micReverb: boolean;
  guideVocalDefault: number;
  downloadVideoForConverted: boolean;
  useDirectml: boolean;
  cookiesFile: string | null;
}

export interface ToolStatus {
  id: ToolId;
  label: string;
  installed: boolean;
  requiredForKaraoke: boolean;
  path: string;
}

export interface ToolProgressEvent {
  id: ToolId;
  label: string;
  downloadedBytes: number;
  totalBytes: number | null;
  stage: string;
  done: boolean;
  error: string | null;
}

export interface BootstrapState {
  tools: ToolStatus[];
  karaokeReady: boolean;
  allReady: boolean;
}

export interface SearchResult {
  videoId: string;
  title: string;
  channel: string;
  durationSec: number | null;
  thumbnailUrl: string;
  suggestedKaraoke: boolean;
}

export interface LyricsLine {
  timeSec: number;
  text: string;
}

export interface LyricsCandidate {
  id: number;
  trackName: string;
  artistName: string;
  durationSec: number | null;
  syncedLyrics: string | null;
}

export interface SongMeta {
  videoId: string;
  mode: SongMode;
  title: string;
  channel: string;
  durationSec: number | null;
  thumbnailUrl: string;
  videoPath: string | null;
  instrumentalPath: string | null;
  vocalsPath: string | null;
  lyricsPath: string | null;
  lyricsSource: LyricsSource;
  lyricsOffsetSec: number;
  lyricsCandidates: LyricsCandidate[];
  updatedAt: string;
}

export type QueueStatus =
  | { stage: "pending" }
  | { stage: "downloading" }
  | { stage: "separating"; progress: number }
  | { stage: "fetching_lyrics" }
  | { stage: "paused_for_mic" }
  | { stage: "ready" }
  | { stage: "error"; message: string };

export interface QueueItem {
  id: string;
  videoId: string;
  title: string;
  channel: string;
  durationSec: number | null;
  thumbnailUrl: string;
  mode: SongMode;
  status: QueueStatus;
  songMeta: SongMeta | null;
}

export interface EnqueueRequest {
  videoId: string;
  title: string;
  channel: string;
  durationSec: number | null;
  thumbnailUrl: string;
  mode: SongMode;
}

export interface AudioDeviceInfo {
  name: string;
  isDefault: boolean;
}

export interface AudioDevicesResponse {
  inputs: AudioDeviceInfo[];
  outputs: AudioDeviceInfo[];
}

export interface PlaybackSnapshot {
  isPlaying: boolean;
  positionSec: number;
  durationSec: number;
  finished: boolean;
  micActive: boolean;
}
