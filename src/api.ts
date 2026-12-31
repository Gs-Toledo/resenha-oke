import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppSettings,
  AudioDevicesResponse,
  BootstrapState,
  EnqueueRequest,
  LyricsLine,
  MicMode,
  PlaybackSnapshot,
  QueueItem,
  SearchResult,
  SongMeta,
  SongMode,
  ToolProgressEvent,
} from "./types";

export function toAssetUrl(path: string | null | undefined): string | null {
  if (!path) return null;
  return convertFileSrc(path);
}

export const api = {
  getBootstrapState: () => invoke<BootstrapState>("get_bootstrap_state"),
  installTools: () => invoke<BootstrapState>("install_tools"),
  updateYtDlp: () => invoke<BootstrapState>("update_yt_dlp_cmd"),

  searchYoutube: (query: string) =>
    invoke<SearchResult[]>("search_youtube", { query }),

  getQueue: () => invoke<QueueItem[]>("get_queue"),
  enqueueSong: (req: EnqueueRequest) =>
    invoke<QueueItem[]>("enqueue_song", { req }),
  playSongNow: (req: EnqueueRequest) =>
    invoke<QueueItem[]>("play_song_now", { req }),
  removeQueueItem: (itemId: string) =>
    invoke<QueueItem[]>("remove_queue_item", { itemId }),
  reorderQueue: (fromIdx: number, toIdx: number) =>
    invoke<QueueItem[]>("reorder_queue", { fromIdx, toIdx }),
  skipNext: () => invoke<QueueItem[]>("skip_next"),

  loadCurrentAudio: () => invoke<PlaybackSnapshot>("load_current_audio"),
  playerPlay: () => invoke<PlaybackSnapshot>("player_play"),
  playerPause: () => invoke<PlaybackSnapshot>("player_pause"),
  playerStop: () => invoke<PlaybackSnapshot>("player_stop"),
  playerSeek: (sec: number) => invoke<PlaybackSnapshot>("player_seek", { sec }),
  playerSetVolumes: (
    music: number,
    guideVocal: number,
    mic: number,
    micMuted: boolean,
    micReverb: boolean
  ) =>
    invoke<void>("player_set_volumes", {
      music,
      guideVocal,
      mic,
      micMuted,
      micReverb,
    }),
  getPlaybackSnapshot: () => invoke<PlaybackSnapshot>("get_playback_snapshot"),

  getSongLyrics: (videoId: string, mode: SongMode) =>
    invoke<LyricsLine[]>("get_song_lyrics", { videoId, mode }),
  setLyricsOffset: (videoId: string, mode: SongMode, offsetSec: number) =>
    invoke<SongMeta>("set_lyrics_offset", { videoId, mode, offsetSec }),
  applyLrclibCandidate: (
    videoId: string,
    mode: SongMode,
    candidateId: number
  ) =>
    invoke<SongMeta>("apply_lrclib_candidate", {
      videoId,
      mode,
      candidateId,
    }),
  regenerateLyricsWhisper: (videoId: string, mode: SongMode) =>
    invoke<SongMeta>("regenerate_lyrics_whisper", { videoId, mode }),

  listLibrary: () => invoke<SongMeta[]>("list_library"),
  deleteLibrarySong: (videoId: string, mode: SongMode) =>
    invoke<SongMeta[]>("delete_library_song", { videoId, mode }),
  clearLibraryCache: () => invoke<number>("clear_library_cache"),
  getLibrarySize: () => invoke<number>("get_library_size"),

  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings_cmd", { settings }),
  listAudioDevices: () =>
    invoke<AudioDevicesResponse>("list_audio_devices_cmd"),
  setMicMode: (
    mode: MicMode,
    inputDevice?: string | null,
    outputDevice?: string | null
  ) =>
    invoke<AppSettings>("set_mic_mode_cmd", {
      mode,
      inputDevice: inputDevice ?? null,
      outputDevice: outputDevice ?? null,
    }),

  pickCookiesFile: async (): Promise<string | null> => {
    const selected = await open({
      multiple: false,
      title: "Selecionar arquivo cookies.txt do YouTube",
      filters: [{ name: "Cookies", extensions: ["txt"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  toggleWindowFullscreen: async (): Promise<boolean> => {
    const win = getCurrentWindow();
    const next = !(await win.isFullscreen());
    await win.setFullscreen(next);
    return next;
  },

  onToolsProgress: (
    cb: (ev: ToolProgressEvent) => void
  ): Promise<UnlistenFn> =>
    listen<ToolProgressEvent>("tools-progress", (e) => cb(e.payload)),
  onQueueUpdated: (cb: (items: QueueItem[]) => void): Promise<UnlistenFn> =>
    listen<QueueItem[]>("queue-updated", (e) => cb(e.payload)),
  onLibraryUpdated: (cb: () => void): Promise<UnlistenFn> =>
    listen<void>("library-updated", () => cb()),
  onPlaybackTick: (
    cb: (snap: PlaybackSnapshot) => void
  ): Promise<UnlistenFn> =>
    listen<PlaybackSnapshot>("playback-tick", (e) => cb(e.payload)),
};
