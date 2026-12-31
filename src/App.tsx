import { useCallback, useEffect, useState } from "react";
import {
  Download,
  Laptop,
  Mic2,
  Settings,
  Speaker,
} from "lucide-react";
import { api } from "./api";
import { KaraokeStage } from "./components/KaraokeStage";
import { SearchBar } from "./components/SearchBar";
import { SearchResultsModal } from "./components/SearchResultsModal";
import { SettingsModal } from "./components/SettingsModal";
import { SetupScreen } from "./components/SetupScreen";
import { Sidebar } from "./components/Sidebar";
import { useKaraokeState } from "./hooks/useKaraokeState";

export default function App() {
  const state = useKaraokeState();
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);

  const toggleFullscreen = useCallback(async () => {
    try {
      const next = await api.toggleWindowFullscreen();
      setFullscreen(next);
    } catch {
      setFullscreen((f) => !f);
    }
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "F11") {
        e.preventDefault();
        toggleFullscreen();
      } else if (e.key === "Escape" && fullscreen) {
        toggleFullscreen();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [fullscreen, toggleFullscreen]);

  // Wait for initial bootstrap check
  if (!state.bootstrap) {
    return (
      <div className="flex h-screen items-center justify-center bg-zinc-950 text-zinc-300">
        <div className="text-center">
          <h1 className="text-2xl font-bold text-fuchsia-400">Resenha-okê</h1>
          <p className="mt-2 text-xs text-zinc-500">Verificando ferramentas locais...</p>
        </div>
      </div>
    );
  }

  // First-run setup gate (can be bypassed for "Já é karaokê" once yt-dlp + ffmpeg are ready)
  const needsSetup =
    !state.bootstrap.allReady &&
    !(state.bootstrap.karaokeReady && state.bypassSetupForKaraoke);

  if (needsSetup) {
    return (
      <SetupScreen
        bootstrap={state.bootstrap}
        progressMap={state.toolProgress}
        installing={state.installingTools}
        onStartInstall={state.runInstallTools}
        onContinueKaraokeOnly={() => state.setBypassSetupForKaraoke(true)}
      />
    );
  }

  const currentItem = state.queue[0] ?? null;

  return (
    <div className="flex h-screen flex-col bg-zinc-950 text-zinc-100">
      {/* Top navigation bar (hidden in fullscreen) */}
      {!fullscreen && (
        <header className="flex items-center gap-3 border-b border-zinc-800 bg-zinc-950 px-4 py-2.5">
          <div className="flex shrink-0 items-center gap-2 pr-2">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-fuchsia-600/20 text-fuchsia-400">
              <Mic2 className="h-4 w-4" />
            </div>
            <span className="text-base font-extrabold tracking-tight">
              Resenha-okê
            </span>
          </div>

          <SearchBar searching={state.searching} onSearch={state.runSearch} />

          {/* Quick Mic mode pill */}
          <button
            type="button"
            onClick={() =>
              state.setMicMode(
                state.settings.micMode === "speaker" ? "notebook" : "speaker"
              )
            }
            title="Alternar modo de microfone"
            className={`inline-flex shrink-0 items-center gap-1.5 rounded-xl border px-3 py-2 text-xs font-medium transition ${
              state.settings.micMode === "notebook"
                ? "border-emerald-500/50 bg-emerald-500/15 text-emerald-300"
                : "border-zinc-800 bg-zinc-900 text-zinc-300 hover:bg-zinc-800"
            }`}
          >
            {state.settings.micMode === "notebook" ? (
              <>
                <Laptop className="h-3.5 w-3.5" />
                Mic no notebook
              </>
            ) : (
              <>
                <Speaker className="h-3.5 w-3.5" />
                Mic na caixinha
              </>
            )}
          </button>

          {!state.bootstrap.allReady && (
            <button
              type="button"
              onClick={() => state.setBypassSetupForKaraoke(false)}
              title="Baixar modelos de IA para converter músicas normais"
              className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs font-medium text-amber-300 hover:bg-amber-500/20"
            >
              <Download className="h-3.5 w-3.5" />
              Baixar IA
            </button>
          )}

          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            title="Configurações"
            className="rounded-xl border border-zinc-800 bg-zinc-900 p-2 text-zinc-300 hover:bg-zinc-800 hover:text-white"
          >
            <Settings className="h-4 w-4" />
          </button>
        </header>
      )}

      {/* Main split workspace */}
      <main className="flex flex-1 overflow-hidden">
        <KaraokeStage
          currentItem={currentItem}
          playback={state.playback}
          setPlayback={state.setPlayback}
          settings={state.settings}
          fullscreen={fullscreen}
          onToggleFullscreen={toggleFullscreen}
          onSkipNext={state.skipNext}
          onNotify={state.showToast}
        />

        {!fullscreen && (
          <Sidebar
            queue={state.queue}
            library={state.library}
            onRemoveQueue={state.removeQueueItem}
            onReorderQueue={state.reorderQueue}
            onPlayLibrarySong={state.playSongNow}
            onEnqueueLibrarySong={state.enqueueSong}
            onDeleteLibrarySong={state.deleteLibrarySong}
          />
        )}
      </main>

      {/* Modals */}
      {state.searchResults && (
        <SearchResultsModal
          results={state.searchResults}
          aiToolsReady={state.bootstrap.allReady}
          onClose={() => state.setSearchResults(null)}
          onPlayNow={state.playSongNow}
          onEnqueue={state.enqueueSong}
        />
      )}

      {settingsOpen && (
        <SettingsModal
          settings={state.settings}
          devices={state.devices}
          librarySizeBytes={state.librarySizeBytes}
          onRefreshDevices={state.refreshDevices}
          onSave={state.saveSettings}
          onUpdateYtDlp={state.updateYtDlp}
          onClearCache={state.clearLibraryCache}
          onClose={() => setSettingsOpen(false)}
        />
      )}

      {/* Toast notification */}
      {state.toast && (
        <div
          className={`fixed bottom-5 right-5 z-50 max-w-sm rounded-xl border px-4 py-3 text-xs font-medium shadow-xl backdrop-blur ${
            state.toast.kind === "error"
              ? "border-rose-500/50 bg-rose-950/90 text-rose-100"
              : state.toast.kind === "success"
              ? "border-emerald-500/50 bg-emerald-950/90 text-emerald-100"
              : "border-zinc-700 bg-zinc-900/95 text-zinc-100"
          }`}
        >
          {state.toast.text}
        </div>
      )}
    </div>
  );
}
