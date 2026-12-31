import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  Film,
  Image as ImageIcon,
  Loader2,
  Maximize2,
  Mic,
  MicOff,
  Minimize2,
  Music2,
  Pause,
  Play,
  SkipForward,
  Sparkles,
  Subtitles,
  Volume2,
  Wand2,
} from "lucide-react";
import { api, toAssetUrl } from "../api";
import {
  findActiveLyricIndex,
  formatTime,
  shouldAutoAdvanceTrack,
} from "../lib/lrc";
import type {
  AppSettings,
  LyricsLine,
  PlaybackSnapshot,
  QueueItem,
} from "../types";

interface KaraokeStageProps {
  currentItem: QueueItem | null;
  playback: PlaybackSnapshot;
  setPlayback: (snap: PlaybackSnapshot) => void;
  settings: AppSettings;
  fullscreen: boolean;
  onToggleFullscreen: () => void;
  onSkipNext: () => void;
  onNotify: (text: string, kind?: "error" | "info" | "success") => void;
}

export function KaraokeStage({
  currentItem,
  playback,
  setPlayback,
  settings,
  fullscreen,
  onToggleFullscreen,
  onSkipNext,
  onNotify,
}: KaraokeStageProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const loadedItemIdRef = useRef<string | null>(null);
  const advancedForIdRef = useRef<string | null>(null);

  const [lyrics, setLyrics] = useState<LyricsLine[]>([]);
  const [lyricsOffset, setLyricsOffset] = useState(0);
  const [showVideoBg, setShowVideoBg] = useState(true);
  const [lyricsMenuOpen, setLyricsMenuOpen] = useState(false);
  const [regeneratingLyrics, setRegeneratingLyrics] = useState(false);

  // Mixer state
  const [musicVol, setMusicVol] = useState(1.0);
  const [guideVol, setGuideVol] = useState(settings.guideVocalDefault);
  const [micVol, setMicVol] = useState(settings.micVolume);
  const [micMuted, setMicMuted] = useState(false);
  const [micReverb, setMicReverb] = useState(settings.micReverb);

  // Path A (direct karaoke video) local clock state
  const [karaokePlaying, setKaraokePlaying] = useState(false);
  const [karaokePos, setKaraokePos] = useState(0);
  const [karaokeDur, setKaraokeDur] = useState(0);

  useEffect(() => {
    setMicVol(settings.micVolume);
    setMicReverb(settings.micReverb);
  }, [settings.micVolume, settings.micReverb]);

  // Push live volume changes to Rust AudioEngine
  useEffect(() => {
    api
      .playerSetVolumes(musicVol, guideVol, micVol, micMuted, micReverb)
      .catch(() => {});
  }, [musicVol, guideVol, micVol, micMuted, micReverb]);

  // Also apply music volume to Path A direct <video>
  useEffect(() => {
    if (videoRef.current && currentItem?.mode === "already_karaoke") {
      videoRef.current.volume = Math.min(1, Math.max(0, musicVol));
    }
  }, [musicVol, currentItem?.mode]);

  // Load stems & lyrics whenever current ready item changes
  const readyMeta =
    currentItem && currentItem.status.stage === "ready"
      ? currentItem.songMeta
      : null;

  useEffect(() => {
    if (!currentItem || !readyMeta) {
      loadedItemIdRef.current = null;
      setLyrics([]);
      setLyricsOffset(0);
      return;
    }

    let cancelled = false;
    const sameTrack = loadedItemIdRef.current === currentItem.id;

    setLyricsOffset(readyMeta.lyricsOffsetSec ?? 0);

    if (currentItem.mode === "converted") {
      api
        .getSongLyrics(readyMeta.videoId, readyMeta.mode)
        .then((lines) => {
          if (!cancelled) setLyrics(lines);
        })
        .catch(() => {
          if (!cancelled) setLyrics([]);
        });

      if (!sameTrack) {
        loadedItemIdRef.current = null;
        advancedForIdRef.current = null;
        setGuideVol(settings.guideVocalDefault);
        api
          .loadCurrentAudio()
          .then(async () => {
            if (cancelled) return;
            loadedItemIdRef.current = currentItem.id;
            const snap = await api.playerPlay();
            if (cancelled) return;
            setPlayback(snap);
            if (videoRef.current) {
              videoRef.current.currentTime = 0;
              videoRef.current.play().catch(() => {});
            }
          })
          .catch((e) => {
            if (!cancelled) onNotify(String(e), "error");
          });
      }
    } else if (!sameTrack) {
      loadedItemIdRef.current = currentItem.id;
      advancedForIdRef.current = null;
      api.playerStop().catch(() => {});
      setLyrics([]);
      setKaraokePos(0);
      setKaraokeDur(readyMeta.durationSec ?? 0);
      setKaraokePlaying(true);
    }

    return () => {
      cancelled = true;
    };
  }, [currentItem, readyMeta, settings.guideVocalDefault, setPlayback, onNotify]);

  // Synchronize muted background <video> with Rust audio clock for Path B
  useEffect(() => {
    const vid = videoRef.current;
    if (!vid || !currentItem || currentItem.mode !== "converted" || !readyMeta?.videoPath) {
      return;
    }
    if (playback.isPlaying && vid.paused) {
      vid.play().catch(() => {});
    } else if (!playback.isPlaying && !vid.paused) {
      vid.pause();
    }
    if (vid.readyState >= 1 && !vid.seeking && Number.isFinite(vid.duration) && vid.duration > 0) {
      const targetTime = Math.min(playback.positionSec, vid.duration);
      const drift = Math.abs(vid.currentTime - targetTime);
      if (drift > 0.08) {
        vid.currentTime = targetTime;
      }
    }
  }, [playback.isPlaying, playback.positionSec, currentItem, readyMeta?.videoPath]);

  // Auto-advance queue when Path B track finishes (guarded against stale finished=true)
  useEffect(() => {
    if (
      shouldAutoAdvanceTrack({
        itemId: currentItem?.id ?? null,
        loadedItemId: loadedItemIdRef.current,
        alreadyAdvancedId: advancedForIdRef.current,
        finished: playback.finished,
        isConvertedReady:
          currentItem?.mode === "converted" && currentItem?.status.stage === "ready",
      })
    ) {
      advancedForIdRef.current = currentItem!.id;
      onSkipNext();
    }
  }, [playback.finished, currentItem, onSkipNext]);

  const activeLyricIdx = useMemo(
    () => findActiveLyricIndex(lyrics, playback.positionSec, lyricsOffset),
    [lyrics, playback.positionSec, lyricsOffset]
  );

  const isPathA = currentItem?.mode === "already_karaoke";
  const isPlaying = isPathA ? karaokePlaying : playback.isPlaying;
  const posSec = isPathA ? karaokePos : playback.positionSec;
  const durSec = isPathA
    ? karaokeDur || readyMeta?.durationSec || 0
    : playback.durationSec || readyMeta?.durationSec || 0;

  const videoSrc = useMemo(
    () => toAssetUrl(readyMeta?.videoPath),
    [readyMeta?.videoPath]
  );

  const handleTogglePlay = async () => {
    if (!currentItem || !readyMeta) return;
    if (isPathA) {
      const vid = videoRef.current;
      if (!vid) return;
      if (vid.paused) {
        await vid.play().catch(() => {});
        setKaraokePlaying(true);
      } else {
        vid.pause();
        setKaraokePlaying(false);
      }
      return;
    }
    if (playback.isPlaying) {
      setPlayback(await api.playerPause());
    } else {
      setPlayback(await api.playerPlay());
    }
  };

  const handleSeek = async (nextSec: number) => {
    if (isPathA) {
      if (videoRef.current) {
        videoRef.current.currentTime = nextSec;
      }
      setKaraokePos(nextSec);
      return;
    }
    setPlayback(await api.playerSeek(nextSec));
    if (videoRef.current) {
      videoRef.current.currentTime = nextSec;
    }
  };

  const handleNudgeOffset = async (delta: number) => {
    if (!readyMeta) return;
    const next = Math.round((lyricsOffset + delta) * 10) / 10;
    setLyricsOffset(next);
    try {
      await api.setLyricsOffset(readyMeta.videoId, readyMeta.mode, next);
    } catch (e) {
      onNotify(String(e), "error");
    }
  };

  const handlePickCandidate = async (candidateId: number) => {
    if (!readyMeta) return;
    try {
      await api.applyLrclibCandidate(readyMeta.videoId, readyMeta.mode, candidateId);
      const updatedLines = await api.getSongLyrics(readyMeta.videoId, readyMeta.mode);
      setLyrics(updatedLines);
      setLyricsOffset(0);
      setLyricsMenuOpen(false);
      onNotify("Letra atualizada!", "success");
    } catch (e) {
      onNotify(String(e), "error");
    }
  };

  const handleRegenerateWhisper = async () => {
    if (!readyMeta) return;
    setRegeneratingLyrics(true);
    try {
      await api.regenerateLyricsWhisper(readyMeta.videoId, readyMeta.mode);
      const updatedLines = await api.getSongLyrics(readyMeta.videoId, readyMeta.mode);
      setLyrics(updatedLines);
      setLyricsOffset(0);
      setLyricsMenuOpen(false);
      onNotify("Letra transcrita pela IA local (Whisper)!", "success");
    } catch (e) {
      onNotify(String(e), "error");
    } finally {
      setRegeneratingLyrics(false);
    }
  };

  // Empty stage state
  if (!currentItem) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-gradient-to-b from-zinc-900 to-zinc-950 p-8 text-center">
        <div className="flex h-20 w-20 items-center justify-center rounded-3xl bg-fuchsia-600/15 text-fuchsia-400">
          <Music2 className="h-10 w-10" />
        </div>
        <h2 className="mt-5 text-2xl font-bold tracking-tight text-zinc-100">
          O palco está pronto!
        </h2>
        <p className="mt-2 max-w-md text-sm text-zinc-400">
          Pesquise qualquer música do YouTube na barra acima, cole um link ou escolha uma
          faixa já salva na sua Biblioteca.
        </p>
      </div>
    );
  }

  // Preparing / error state for current head item
  if (currentItem.status.stage !== "ready" || !readyMeta) {
    const st = currentItem.status;
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-zinc-950 p-8 text-center">
        <img
          src={currentItem.thumbnailUrl}
          alt={currentItem.title}
          className="h-36 w-64 rounded-2xl object-cover opacity-80 shadow-xl"
        />
        <h2 className="mt-4 max-w-lg text-xl font-bold text-zinc-100">
          {currentItem.title}
        </h2>
        <p className="text-xs text-zinc-400">{currentItem.channel}</p>

        {st.stage === "error" ? (
          <div className="mt-5 max-w-md rounded-xl border border-rose-500/40 bg-rose-500/10 p-4 text-sm text-rose-200">
            <div className="flex items-center justify-center gap-2 font-semibold text-rose-300">
              <AlertCircle className="h-4 w-4" />
              Não foi possível preparar esta música
            </div>
            <p className="mt-1.5 text-xs">{st.message}</p>
            <button
              type="button"
              onClick={onSkipNext}
              className="mt-3 rounded-lg bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
            >
              Pular para a próxima
            </button>
          </div>
        ) : (
          <div className="mt-5 w-full max-w-md">
            <div className="flex items-center justify-center gap-2 text-sm font-medium text-fuchsia-300">
              <Loader2 className="h-4 w-4 animate-spin" />
              {st.stage === "downloading" && "Baixando música do YouTube..."}
              {st.stage === "separating" &&
                `Removendo voz localmente (${Math.round(st.progress * 100)}%)...`}
              {st.stage === "fetching_lyrics" &&
                "Buscando / sincronizando letra..."}
              {st.stage === "paused_for_mic" &&
                "Conversão pausada (microfone no notebook ativo)..."}
              {st.stage === "pending" && "Iniciando preparação..."}
            </div>
            {st.stage === "separating" && (
              <div className="mt-3 h-2 w-full overflow-hidden rounded-full bg-zinc-800">
                <div
                  className="h-full bg-fuchsia-500 transition-all duration-200"
                  style={{ width: `${Math.round(st.progress * 100)}%` }}
                />
              </div>
            )}
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="relative flex flex-1 flex-col overflow-hidden bg-zinc-950">
      {/* Main visual stage */}
      <div className="relative flex flex-1 items-center justify-center overflow-hidden">
        {isPathA && videoSrc ? (
          <video
            key={videoSrc}
            ref={videoRef}
            src={videoSrc}
            autoPlay
            playsInline
            onLoadedMetadata={(e) => {
              const v = e.currentTarget;
              setKaraokeDur(v.duration || 0);
              v.volume = Math.min(1, Math.max(0, musicVol));
            }}
            onTimeUpdate={(e) => setKaraokePos(e.currentTarget.currentTime)}
            onPlay={() => setKaraokePlaying(true)}
            onPause={() => setKaraokePlaying(false)}
            onEnded={onSkipNext}
            className="h-full w-full bg-black object-contain"
          />
        ) : (
          <>
            {/* Background layer: dimmed muted video OR blurred cover art */}
            {showVideoBg && videoSrc ? (
              <video
                key={videoSrc}
                ref={videoRef}
                src={videoSrc}
                muted
                playsInline
                className="absolute inset-0 h-full w-full object-cover opacity-30 blur-[1px]"
              />
            ) : (
              <img
                src={readyMeta.thumbnailUrl}
                alt=""
                className="absolute inset-0 h-full w-full scale-110 object-cover opacity-20 blur-2xl"
              />
            )}
            <div className="absolute inset-0 bg-gradient-to-b from-zinc-950/70 via-zinc-950/55 to-zinc-950/90" />

            {/* Song title header overlay */}
            <div className="absolute left-5 top-4 right-16 z-10">
              <div className="flex items-center gap-2">
                <span className="rounded-full bg-fuchsia-600/25 px-2.5 py-0.5 text-[11px] font-semibold text-fuchsia-300">
                  Convertida
                </span>
                <h2 className="truncate text-base font-bold text-white drop-shadow">
                  {readyMeta.title}
                </h2>
              </div>
              <p className="text-xs text-zinc-300/80">{readyMeta.channel}</p>
            </div>

            {/* Huge sofa-readable synced lyrics */}
            <div className="relative z-10 flex w-full max-w-4xl flex-col items-center justify-center px-8 text-center">
              {lyrics.length > 0 ? (
                <div className="space-y-4">
                  <p className="min-h-[1.75rem] text-lg font-medium text-zinc-400/75 transition-all md:text-2xl">
                    {activeLyricIdx > 0 ? lyrics[activeLyricIdx - 1].text : ""}
                  </p>
                  <p className="min-h-[3.5rem] text-3xl font-extrabold leading-tight tracking-tight text-white drop-shadow-[0_0_24px_rgba(217,70,239,0.55)] transition-all md:text-5xl">
                    {activeLyricIdx >= 0
                      ? lyrics[activeLyricIdx].text
                      : "🎵 Prepare-se para cantar..."}
                  </p>
                  <p className="min-h-[1.75rem] text-lg font-medium text-zinc-300/85 transition-all md:text-2xl">
                    {activeLyricIdx + 1 < lyrics.length
                      ? lyrics[activeLyricIdx + 1].text
                      : ""}
                  </p>
                  <p className="min-h-[1.5rem] text-base text-zinc-500 transition-all md:text-lg">
                    {activeLyricIdx + 2 < lyrics.length
                      ? lyrics[activeLyricIdx + 2].text
                      : ""}
                  </p>
                </div>
              ) : (
                <div className="rounded-2xl border border-zinc-800/80 bg-zinc-900/75 px-6 py-5 backdrop-blur">
                  <p className="text-base font-semibold text-zinc-200">
                    Nenhuma letra sincronizada encontrada automaticamente.
                  </p>
                  <p className="mt-1 text-xs text-zinc-400">
                    Você pode cantar acompanhando a música ou gerar a letra localmente usando o Whisper.
                  </p>
                  <button
                    type="button"
                    disabled={regeneratingLyrics}
                    onClick={handleRegenerateWhisper}
                    className="mt-3 inline-flex items-center gap-2 rounded-xl bg-fuchsia-600 px-4 py-2 text-xs font-semibold text-white hover:bg-fuchsia-500 disabled:opacity-50"
                  >
                    {regeneratingLyrics ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Wand2 className="h-3.5 w-3.5" />
                    )}
                    Gerar letra com IA local (Whisper)
                  </button>
                </div>
              )}
            </div>
          </>
        )}

        {/* Fullscreen toggle button floating top-right */}
        <button
          type="button"
          onClick={onToggleFullscreen}
          title={fullscreen ? "Sair da tela cheia (F11)" : "Tela cheia (F11)"}
          className="absolute right-4 top-4 z-20 rounded-xl border border-zinc-700/70 bg-zinc-900/80 p-2 text-zinc-200 backdrop-blur hover:bg-zinc-800"
        >
          {fullscreen ? (
            <Minimize2 className="h-4 w-4" />
          ) : (
            <Maximize2 className="h-4 w-4" />
          )}
        </button>

        {/* Lyrics source / override popover */}
        {lyricsMenuOpen && !isPathA && (
          <div className="absolute bottom-4 right-4 z-30 w-80 rounded-2xl border border-zinc-700 bg-zinc-900/95 p-4 shadow-2xl backdrop-blur">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-zinc-100">
                Trocar letra / IA local
              </h3>
              <button
                type="button"
                onClick={() => setLyricsMenuOpen(false)}
                className="text-xs text-zinc-400 hover:text-zinc-200"
              >
                Fechar
              </button>
            </div>

            <button
              type="button"
              disabled={regeneratingLyrics}
              onClick={handleRegenerateWhisper}
              className="mt-3 flex w-full items-center justify-center gap-2 rounded-xl bg-fuchsia-600 px-3 py-2 text-xs font-semibold text-white hover:bg-fuchsia-500 disabled:opacity-60"
            >
              {regeneratingLyrics ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Sparkles className="h-3.5 w-3.5" />
              )}
              Gerar pela voz isolada (Whisper local)
            </button>

            <div className="mt-3 border-t border-zinc-800 pt-2.5">
              <p className="text-[11px] font-semibold uppercase tracking-wide text-zinc-400">
                Outros resultados LRCLIB ({readyMeta.lyricsCandidates.length})
              </p>
              <div className="mt-2 max-h-44 space-y-1.5 overflow-y-auto">
                {readyMeta.lyricsCandidates.length === 0 ? (
                  <p className="text-xs text-zinc-500">
                    Nenhum candidato salvo do LRCLIB para esta música.
                  </p>
                ) : (
                  readyMeta.lyricsCandidates.map((c) => (
                    <button
                      key={c.id}
                      type="button"
                      onClick={() => handlePickCandidate(c.id)}
                      className="w-full rounded-lg border border-zinc-800 bg-zinc-950/70 px-2.5 py-2 text-left text-xs hover:border-fuchsia-500/60 hover:bg-zinc-800"
                    >
                      <div className="truncate font-semibold text-zinc-100">
                        {c.trackName}
                      </div>
                      <div className="truncate text-[11px] text-zinc-400">
                        {c.artistName} • {formatTime(c.durationSec)}
                      </div>
                    </button>
                  ))
                )}
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Quick stage options strip (for converted songs) */}
      {!isPathA && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800/80 bg-zinc-900/75 px-4 py-2 text-xs">
          <div className="flex items-center gap-2">
            {videoSrc && (
              <button
                type="button"
                onClick={() => setShowVideoBg((v) => !v)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800/80 px-2.5 py-1 text-zinc-200 hover:bg-zinc-700"
              >
                {showVideoBg ? (
                  <>
                    <ImageIcon className="h-3.5 w-3.5" />
                    Fundo limpo
                  </>
                ) : (
                  <>
                    <Film className="h-3.5 w-3.5" />
                    Vídeo ao fundo
                  </>
                )}
              </button>
            )}
          </div>

          <div className="flex items-center gap-2">
            <span className="text-zinc-400">
              Sincronia: {lyricsOffset >= 0 ? `+${lyricsOffset.toFixed(1)}s` : `${lyricsOffset.toFixed(1)}s`}
            </span>
            <button
              type="button"
              onClick={() => handleNudgeOffset(-0.5)}
              className="rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 font-medium hover:bg-zinc-700"
            >
              -0.5s
            </button>
            <button
              type="button"
              onClick={() => handleNudgeOffset(0.5)}
              className="rounded-lg border border-zinc-700 bg-zinc-800 px-2 py-1 font-medium hover:bg-zinc-700"
            >
              +0.5s
            </button>
            <button
              type="button"
              onClick={() => setLyricsMenuOpen((v) => !v)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-fuchsia-500/40 bg-fuchsia-600/15 px-2.5 py-1 font-medium text-fuchsia-200 hover:bg-fuchsia-600/25"
            >
              <Subtitles className="h-3.5 w-3.5" />
              Trocar letra / IA
            </button>
          </div>
        </div>
      )}

      {/* Bottom transport + mixer bar */}
      <div className="border-t border-zinc-800 bg-zinc-900 px-4 py-3">
        {/* Progress bar */}
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={handleTogglePlay}
            className="flex h-10 w-10 items-center justify-center rounded-full bg-fuchsia-600 text-white hover:bg-fuchsia-500"
          >
            {isPlaying ? (
              <Pause className="h-5 w-5" />
            ) : (
              <Play className="h-5 w-5 translate-x-0.5" />
            )}
          </button>
          <button
            type="button"
            onClick={onSkipNext}
            title="Próxima música"
            className="flex h-9 w-9 items-center justify-center rounded-full border border-zinc-700 bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
          >
            <SkipForward className="h-4 w-4" />
          </button>

          <span className="w-11 text-right font-mono text-xs text-zinc-400">
            {formatTime(posSec)}
          </span>
          <input
            type="range"
            min={0}
            max={Math.max(1, durSec)}
            step={0.2}
            value={Math.min(posSec, durSec || 1)}
            onChange={(e) => handleSeek(Number(e.target.value))}
            className="h-1.5 flex-1 cursor-pointer accent-fuchsia-500"
          />
          <span className="w-11 font-mono text-xs text-zinc-400">
            {formatTime(durSec)}
          </span>
        </div>

        {/* Sliders row */}
        <div className="mt-3 flex flex-wrap items-center gap-5 text-xs text-zinc-300">
          <label className="flex items-center gap-2">
            <Volume2 className="h-4 w-4 text-zinc-400" />
            <span className="w-12">Música</span>
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={musicVol}
              onChange={(e) => setMusicVol(Number(e.target.value))}
              className="w-24 accent-fuchsia-500"
            />
            <span className="w-8 text-right text-zinc-400">
              {Math.round(musicVol * 100)}%
            </span>
          </label>

          {!isPathA && (
            <label className="flex items-center gap-2">
              <Sparkles className="h-4 w-4 text-fuchsia-400" />
              <span className="w-16">Voz guia</span>
              <input
                type="range"
                min={0}
                max={1}
                step={0.05}
                value={guideVol}
                onChange={(e) => setGuideVol(Number(e.target.value))}
                className="w-24 accent-fuchsia-500"
              />
              <span className="w-8 text-right text-zinc-400">
                {Math.round(guideVol * 100)}%
              </span>
            </label>
          )}

          {settings.micMode === "notebook" && (
            <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-1">
              <button
                type="button"
                onClick={() => setMicMuted((m) => !m)}
                title={micMuted ? "Ativar microfone" : "Mutar microfone"}
                className="text-emerald-300 hover:text-white"
              >
                {micMuted ? (
                  <MicOff className="h-4 w-4 text-rose-400" />
                ) : (
                  <Mic className="h-4 w-4" />
                )}
              </button>
              <span className="text-emerald-200">Mic</span>
              <input
                type="range"
                min={0}
                max={1.5}
                step={0.05}
                value={micVol}
                onChange={(e) => setMicVol(Number(e.target.value))}
                className="w-20 accent-emerald-400"
              />
              <button
                type="button"
                onClick={() => setMicReverb((r) => !r)}
                className={`rounded-md px-2 py-0.5 text-[11px] font-medium ${
                  micReverb
                    ? "bg-emerald-500 text-zinc-950"
                    : "bg-zinc-800 text-zinc-300"
                }`}
              >
                Eco
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
