import { useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Disc3,
  ListMusic,
  ListPlus,
  Play,
  Trash2,
  X,
} from "lucide-react";
import { formatTime } from "../lib/lrc";
import type { EnqueueRequest, QueueItem, QueueStatus, SongMeta } from "../types";

interface SidebarProps {
  queue: QueueItem[];
  library: SongMeta[];
  onRemoveQueue: (itemId: string) => void;
  onReorderQueue: (fromIdx: number, toIdx: number) => void;
  onPlayLibrarySong: (req: EnqueueRequest) => void;
  onEnqueueLibrarySong: (req: EnqueueRequest) => void;
  onDeleteLibrarySong: (videoId: string, mode: SongMeta["mode"]) => void;
}

function renderStatusBadge(status: QueueStatus, isKaraoke: boolean) {
  switch (status.stage) {
    case "ready":
      return (
        <span className="rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
          {isKaraoke ? "Já é karaokê" : "Pronto"}
        </span>
      );
    case "downloading":
      return (
        <span className="rounded-full bg-sky-500/15 px-2 py-0.5 text-[10px] font-medium text-sky-300">
          Baixando...
        </span>
      );
    case "separating":
      return (
        <span className="rounded-full bg-fuchsia-500/20 px-2 py-0.5 text-[10px] font-medium text-fuchsia-300">
          Removendo voz {Math.round(status.progress * 100)}%
        </span>
      );
    case "fetching_lyrics":
      return (
        <span className="rounded-full bg-violet-500/20 px-2 py-0.5 text-[10px] font-medium text-violet-300">
          Buscando letra...
        </span>
      );
    case "paused_for_mic":
      return (
        <span className="rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-medium text-amber-300">
          Pausado (mic ativo)
        </span>
      );
    case "error":
      return (
        <span
          title={status.message}
          className="rounded-full bg-rose-500/20 px-2 py-0.5 text-[10px] font-medium text-rose-300"
        >
          Erro
        </span>
      );
    default:
      return (
        <span className="rounded-full bg-zinc-800 px-2 py-0.5 text-[10px] text-zinc-400">
          Na fila
        </span>
      );
  }
}

export function Sidebar({
  queue,
  library,
  onRemoveQueue,
  onReorderQueue,
  onPlayLibrarySong,
  onEnqueueLibrarySong,
  onDeleteLibrarySong,
}: SidebarProps) {
  const [filter, setFilter] = useState("");

  const filteredLibrary = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return library;
    return library.filter(
      (s) =>
        s.title.toLowerCase().includes(q) ||
        s.channel.toLowerCase().includes(q)
    );
  }, [library, filter]);

  const toReq = (s: SongMeta): EnqueueRequest => ({
    videoId: s.videoId,
    title: s.title,
    channel: s.channel,
    durationSec: s.durationSec,
    thumbnailUrl: s.thumbnailUrl,
    mode: s.mode,
  });

  return (
    <aside className="flex w-80 shrink-0 flex-col border-l border-zinc-800 bg-zinc-900/60">
      {/* Queue section */}
      <div className="flex flex-1 flex-col overflow-hidden border-b border-zinc-800">
        <div className="flex items-center justify-between px-4 py-3">
          <div className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-zinc-300">
            <ListMusic className="h-4 w-4 text-fuchsia-400" />
            Fila ({queue.length})
          </div>
        </div>

        <div className="flex-1 space-y-1.5 overflow-y-auto px-3 pb-3">
          {queue.length === 0 ? (
            <p className="px-2 py-4 text-center text-xs text-zinc-500">
              Nenhuma música na fila ainda.
            </p>
          ) : (
            queue.map((item, idx) => (
              <div
                key={item.id}
                className={`rounded-xl border p-2.5 transition ${
                  idx === 0
                    ? "border-fuchsia-500/50 bg-fuchsia-600/10"
                    : "border-zinc-800 bg-zinc-950/60"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      <span className="text-[11px] font-bold text-zinc-500">
                        {idx === 0 ? "▶" : `${idx + 1}.`}
                      </span>
                      <p className="truncate text-xs font-semibold text-zinc-100">
                        {item.title}
                      </p>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      {renderStatusBadge(
                        item.status,
                        item.mode === "already_karaoke"
                      )}
                      <span className="text-[10px] text-zinc-500">
                        {formatTime(item.durationSec)}
                      </span>
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-0.5">
                    {idx > 1 && (
                      <button
                        type="button"
                        onClick={() => onReorderQueue(idx, idx - 1)}
                        title="Subir na fila"
                        className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </button>
                    )}
                    {idx > 0 && idx < queue.length - 1 && (
                      <button
                        type="button"
                        onClick={() => onReorderQueue(idx, idx + 1)}
                        title="Descer na fila"
                        className="rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => onRemoveQueue(item.id)}
                      title="Remover / cancelar"
                      className="rounded p-1 text-zinc-400 hover:bg-rose-500/20 hover:text-rose-300"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            ))
          )}
        </div>
      </div>

      {/* Local Library cache section */}
      <div className="flex flex-1 flex-col overflow-hidden">
        <div className="px-4 pt-3 pb-2">
          <div className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-zinc-300">
            <Disc3 className="h-4 w-4 text-emerald-400" />
            Biblioteca local ({library.length})
          </div>
          {library.length > 0 && (
            <input
              type="text"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Filtrar músicas salvas..."
              className="mt-2 w-full rounded-lg border border-zinc-800 bg-zinc-950 px-2.5 py-1.5 text-xs text-zinc-200 placeholder:text-zinc-500 focus:border-fuchsia-500 focus:outline-none"
            />
          )}
        </div>

        <div className="flex-1 space-y-1.5 overflow-y-auto px-3 pb-3">
          {filteredLibrary.length === 0 ? (
            <p className="px-2 py-4 text-center text-xs text-zinc-500">
              {library.length === 0
                ? "Músicas convertidas ficam salvas aqui para tocar na hora."
                : "Nenhuma música salva corresponde ao filtro."}
            </p>
          ) : (
            filteredLibrary.map((song) => (
              <div
                key={`${song.videoId}_${song.mode}`}
                className="group flex items-center justify-between gap-2 rounded-xl border border-zinc-800/80 bg-zinc-950/60 p-2 hover:border-zinc-700"
              >
                <div className="min-w-0 flex-1">
                  <p className="truncate text-xs font-medium text-zinc-100">
                    {song.title}
                  </p>
                  <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-zinc-400">
                    <span
                      className={
                        song.mode === "already_karaoke"
                          ? "text-emerald-400"
                          : "text-fuchsia-300"
                      }
                    >
                      {song.mode === "already_karaoke"
                        ? "Karaokê"
                        : "Convertida"}
                    </span>
                    <span>•</span>
                    <span>{formatTime(song.durationSec)}</span>
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    onClick={() => onPlayLibrarySong(toReq(song))}
                    title="Tocar agora"
                    className="rounded-lg bg-fuchsia-600/20 p-1.5 text-fuchsia-300 hover:bg-fuchsia-600 hover:text-white"
                  >
                    <Play className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => onEnqueueLibrarySong(toReq(song))}
                    title="Adicionar à fila"
                    className="rounded-lg bg-zinc-800 p-1.5 text-zinc-300 hover:bg-zinc-700"
                  >
                    <ListPlus className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => onDeleteLibrarySong(song.videoId, song.mode)}
                    title="Excluir do cache"
                    className="rounded-lg p-1.5 text-zinc-500 hover:bg-rose-500/20 hover:text-rose-300"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </aside>
  );
}
