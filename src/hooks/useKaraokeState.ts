import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import type {
  AppSettings,
  AudioDevicesResponse,
  BootstrapState,
  EnqueueRequest,
  MicMode,
  PlaybackSnapshot,
  QueueItem,
  SearchResult,
  SongMeta,
  SongMode,
  ToolId,
  ToolProgressEvent,
} from "../types";

export interface ToastMessage {
  id: number;
  kind: "error" | "info" | "success";
  text: string;
}

const DEFAULT_SETTINGS: AppSettings = {
  micMode: "speaker",
  micInputDevice: null,
  audioOutputDevice: null,
  micVolume: 0.85,
  micReverb: false,
  guideVocalDefault: 0.0,
  downloadVideoForConverted: true,
  useDirectml: true,
  cookiesFile: null,
};

const DEFAULT_PLAYBACK: PlaybackSnapshot = {
  isPlaying: false,
  positionSec: 0,
  durationSec: 0,
  finished: false,
  micActive: false,
};

export function useKaraokeState() {
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [toolProgress, setToolProgress] = useState<
    Partial<Record<ToolId, ToolProgressEvent>>
  >({});
  const [installingTools, setInstallingTools] = useState(false);
  const [bypassSetupForKaraoke, setBypassSetupForKaraoke] = useState(false);

  const [queue, setQueue] = useState<QueueItem[]>([]);
  const [library, setLibrary] = useState<SongMeta[]>([]);
  const [librarySizeBytes, setLibrarySizeBytes] = useState(0);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [devices, setDevices] = useState<AudioDevicesResponse>({
    inputs: [],
    outputs: [],
  });
  const [playback, setPlayback] = useState<PlaybackSnapshot>(DEFAULT_PLAYBACK);

  const [searchResults, setSearchResults] = useState<SearchResult[] | null>(
    null
  );
  const [searching, setSearching] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  const showToast = useCallback(
    (text: string, kind: "error" | "info" | "success" = "info") => {
      const id = Date.now();
      setToast({ id, kind, text });
      setTimeout(() => {
        setToast((curr) => (curr?.id === id ? null : curr));
      }, 5000);
    },
    []
  );

  const refreshLibrary = useCallback(async () => {
    try {
      const [items, size] = await Promise.all([
        api.listLibrary(),
        api.getLibrarySize(),
      ]);
      setLibrary(items);
      setLibrarySizeBytes(size);
    } catch {
      // ignore initial refresh failure
    }
  }, []);

  const refreshDevices = useCallback(async () => {
    try {
      const res = await api.listAudioDevices();
      setDevices(res);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const [boot, q, s, snap] = await Promise.all([
          api.getBootstrapState(),
          api.getQueue(),
          api.getSettings(),
          api.getPlaybackSnapshot(),
        ]);
        if (!active) return;
        setBootstrap(boot);
        setQueue(q);
        setSettings(s);
        setPlayback(snap);
        await Promise.all([refreshLibrary(), refreshDevices()]);
      } catch (e) {
        if (active) showToast(String(e), "error");
      }
    })();

    const unlisteners: Array<() => void> = [];
    api
      .onToolsProgress((ev) => {
        setToolProgress((prev) => ({ ...prev, [ev.id]: ev }));
        if (ev.done) {
          api.getBootstrapState().then(setBootstrap).catch(() => {});
        }
      })
      .then((u) => unlisteners.push(u));

    api
      .onQueueUpdated((items) => {
        setQueue(items);
      })
      .then((u) => unlisteners.push(u));

    api
      .onLibraryUpdated(() => {
        refreshLibrary();
      })
      .then((u) => unlisteners.push(u));

    api
      .onPlaybackTick((snap) => {
        setPlayback(snap);
      })
      .then((u) => unlisteners.push(u));

    return () => {
      active = false;
      unlisteners.forEach((u) => u());
    };
  }, [refreshLibrary, refreshDevices, showToast]);

  const runInstallTools = useCallback(async () => {
    setInstallingTools(true);
    try {
      const next = await api.installTools();
      setBootstrap(next);
      showToast("Ferramentas e modelos prontos para cantar!", "success");
    } catch (e) {
      showToast(String(e), "error");
    } finally {
      setInstallingTools(false);
    }
  }, [showToast]);

  const runSearch = useCallback(
    async (query: string) => {
      if (!query.trim()) return;
      setSearching(true);
      try {
        const results = await api.searchYoutube(query);
        setSearchResults(results);
        if (results.length === 0) {
          showToast("Nenhum vídeo encontrado no YouTube para essa busca.", "info");
        }
      } catch (e) {
        showToast(String(e), "error");
      } finally {
        setSearching(false);
      }
    },
    [showToast]
  );

  const enqueueSong = useCallback(
    async (req: EnqueueRequest) => {
      try {
        const items = await api.enqueueSong(req);
        setQueue(items);
        showToast(`"${req.title}" adicionada à fila.`, "success");
      } catch (e) {
        showToast(String(e), "error");
      }
    },
    [showToast]
  );

  const resetPlaybackClock = useCallback(() => {
    setPlayback((prev) => ({
      isPlaying: false,
      positionSec: 0,
      durationSec: 0,
      finished: false,
      micActive: prev.micActive,
    }));
  }, []);

  const playSongNow = useCallback(
    async (req: EnqueueRequest) => {
      try {
        resetPlaybackClock();
        const items = await api.playSongNow(req);
        setQueue(items);
      } catch (e) {
        showToast(String(e), "error");
      }
    },
    [resetPlaybackClock, showToast]
  );

  const removeQueueItem = useCallback(
    async (itemId: string) => {
      if (queue[0]?.id === itemId) {
        resetPlaybackClock();
      }
      const items = await api.removeQueueItem(itemId);
      setQueue(items);
    },
    [queue, resetPlaybackClock]
  );

  const reorderQueue = useCallback(async (fromIdx: number, toIdx: number) => {
    const items = await api.reorderQueue(fromIdx, toIdx);
    setQueue(items);
  }, []);

  const skipNext = useCallback(async () => {
    resetPlaybackClock();
    const items = await api.skipNext();
    setQueue(items);
  }, [resetPlaybackClock]);

  const saveSettings = useCallback(
    async (next: AppSettings) => {
      try {
        const saved = await api.saveSettings(next);
        setSettings(saved);
        showToast("Configurações salvas.", "success");
      } catch (e) {
        showToast(String(e), "error");
      }
    },
    [showToast]
  );

  const setMicMode = useCallback(
    async (mode: MicMode) => {
      try {
        const saved = await api.setMicMode(
          mode,
          settings.micInputDevice,
          settings.audioOutputDevice
        );
        setSettings(saved);
        showToast(
          mode === "notebook"
            ? "Microfone no notebook ativado (pré-conversão da fila pausada)."
            : "Modo microfone na caixinha ativado.",
          "info"
        );
      } catch (e) {
        showToast(String(e), "error");
      }
    },
    [settings.micInputDevice, settings.audioOutputDevice, showToast]
  );

  const deleteLibrarySong = useCallback(
    async (videoId: string, mode: SongMode) => {
      try {
        const items = await api.deleteLibrarySong(videoId, mode);
        setLibrary(items);
        setLibrarySizeBytes(await api.getLibrarySize());
      } catch (e) {
        showToast(String(e), "error");
      }
    },
    [showToast]
  );

  const clearLibraryCache = useCallback(async () => {
    try {
      const size = await api.clearLibraryCache();
      setLibrary([]);
      setLibrarySizeBytes(size);
      showToast("Cache local limpo.", "success");
    } catch (e) {
      showToast(String(e), "error");
    }
  }, [showToast]);

  const updateYtDlp = useCallback(async () => {
    try {
      showToast("Atualizando yt-dlp...", "info");
      const next = await api.updateYtDlp();
      setBootstrap(next);
      showToast("yt-dlp atualizado com sucesso!", "success");
    } catch (e) {
      showToast(String(e), "error");
    }
  }, [showToast]);

  return {
    bootstrap,
    toolProgress,
    installingTools,
    bypassSetupForKaraoke,
    setBypassSetupForKaraoke,
    runInstallTools,
    queue,
    library,
    librarySizeBytes,
    settings,
    devices,
    playback,
    setPlayback,
    searchResults,
    setSearchResults,
    searching,
    runSearch,
    enqueueSong,
    playSongNow,
    removeQueueItem,
    reorderQueue,
    skipNext,
    saveSettings,
    setMicMode,
    deleteLibrarySong,
    clearLibraryCache,
    updateYtDlp,
    refreshDevices,
    toast,
    showToast,
  };
}
