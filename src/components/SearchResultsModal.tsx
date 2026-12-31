import { useEffect, useState } from "react";
import { ListPlus, Play, Sparkles, X } from "lucide-react";
import { formatTime } from "../lib/lrc";
import type { EnqueueRequest, SearchResult } from "../types";

interface SearchResultsModalProps {
  results: SearchResult[];
  aiToolsReady: boolean;
  onClose: () => void;
  onPlayNow: (req: EnqueueRequest) => void;
  onEnqueue: (req: EnqueueRequest) => void;
}

export function SearchResultsModal({
  results,
  aiToolsReady,
  onClose,
  onPlayNow,
  onEnqueue,
}: SearchResultsModalProps) {
  const [karaokeFlags, setKaraokeFlags] = useState<Record<string, boolean>>({});

  useEffect(() => {
    const initial: Record<string, boolean> = {};
    for (const r of results) {
      initial[r.videoId] = aiToolsReady ? r.suggestedKaraoke : true;
    }
    setKaraokeFlags(initial);
  }, [results, aiToolsReady]);

  const buildReq = (r: SearchResult): EnqueueRequest => ({
    videoId: r.videoId,
    title: r.title,
    channel: r.channel,
    durationSec: r.durationSec,
    thumbnailUrl: r.thumbnailUrl,
    mode: karaokeFlags[r.videoId] ? "already_karaoke" : "converted",
  });

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
      <div className="flex max-h-[85vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-zinc-800 bg-zinc-900 shadow-2xl">
        <div className="flex items-center justify-between border-b border-zinc-800 px-5 py-4">
          <div>
            <h2 className="text-lg font-bold">Resultados do YouTube</h2>
            <p className="text-xs text-zinc-400">
              Marque &ldquo;Já é karaokê&rdquo; se o vídeo já tiver instrumental e letra na tela para tocar sem conversão.
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="flex-1 space-y-2.5 overflow-y-auto p-4">
          {results.map((r) => {
            const isKaraoke = Boolean(karaokeFlags[r.videoId]);
            return (
              <div
                key={r.videoId}
                className="flex flex-col gap-3 rounded-xl border border-zinc-800 bg-zinc-950/70 p-3 sm:flex-row sm:items-center"
              >
                <img
                  src={r.thumbnailUrl}
                  alt={r.title}
                  className="h-20 w-36 shrink-0 rounded-lg object-cover bg-zinc-800"
                />

                <div className="min-w-0 flex-1">
                  <h3 className="line-clamp-2 text-sm font-semibold text-zinc-100">
                    {r.title}
                  </h3>
                  <p className="mt-0.5 text-xs text-zinc-400">
                    {r.channel} • {formatTime(r.durationSec)}
                  </p>

                  <label className="mt-2 inline-flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
                    <input
                      type="checkbox"
                      checked={isKaraoke}
                      disabled={!aiToolsReady}
                      onChange={(e) =>
                        setKaraokeFlags((prev) => ({
                          ...prev,
                          [r.videoId]: e.target.checked,
                        }))
                      }
                      className="h-4 w-4 rounded border-zinc-700 accent-fuchsia-500"
                    />
                    <span className="font-medium">Já é karaokê</span>
                    {r.suggestedKaraoke && (
                      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] text-emerald-300">
                        <Sparkles className="h-3 w-3" />
                        Detectado no título
                      </span>
                    )}
                    {!aiToolsReady && (
                      <span className="text-[11px] text-amber-400">
                        (modelos de conversão ainda não baixados)
                      </span>
                    )}
                  </label>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      onPlayNow(buildReq(r));
                      onClose();
                    }}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-fuchsia-600 px-3 py-2 text-xs font-semibold text-white hover:bg-fuchsia-500"
                  >
                    <Play className="h-3.5 w-3.5" />
                    Tocar agora
                  </button>
                  <button
                    type="button"
                    onClick={() => onEnqueue(buildReq(r))}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-2 text-xs font-medium text-zinc-100 hover:bg-zinc-700"
                  >
                    <ListPlus className="h-3.5 w-3.5" />
                    + Fila
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
