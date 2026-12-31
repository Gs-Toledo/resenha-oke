import { CheckCircle2, Download, Loader2, Mic2, Play } from "lucide-react";
import { formatBytes } from "../lib/lrc";
import type { BootstrapState, ToolId, ToolProgressEvent } from "../types";

interface SetupScreenProps {
  bootstrap: BootstrapState;
  progressMap: Partial<Record<ToolId, ToolProgressEvent>>;
  installing: boolean;
  onStartInstall: () => void;
  onContinueKaraokeOnly: () => void;
}

export function SetupScreen({
  bootstrap,
  progressMap,
  installing,
  onStartInstall,
  onContinueKaraokeOnly,
}: SetupScreenProps) {
  return (
    <div className="flex h-screen flex-col items-center justify-center bg-zinc-950 p-6 text-zinc-100">
      <div className="w-full max-w-xl rounded-2xl border border-zinc-800 bg-zinc-900/90 p-7 shadow-2xl">
        <div className="flex items-center gap-3">
          <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-fuchsia-600/20 text-fuchsia-400">
            <Mic2 className="h-6 w-6" />
          </div>
          <div>
            <h1 className="text-2xl font-bold tracking-tight">Resenha-okê</h1>
            <p className="text-sm text-zinc-400">
              Preparação inicial gratuita (sem Python, tudo salvo localmente)
            </p>
          </div>
        </div>

        <p className="mt-4 text-sm text-zinc-300">
          Na primeira abertura, baixamos as ferramentas gratuitas do YouTube, remoção
          de voz (MDX-Net) e transcrição de letras (Whisper) direto para o seu notebook.
        </p>

        <div className="mt-5 space-y-3">
          {bootstrap.tools.map((tool) => {
            const ev = progressMap[tool.id];
            const pct =
              tool.installed || ev?.done
                ? 100
                : ev?.totalBytes
                ? Math.min(99, Math.round((ev.downloadedBytes / ev.totalBytes) * 100))
                : 0;

            return (
              <div
                key={tool.id}
                className="rounded-xl border border-zinc-800 bg-zinc-950/70 p-3"
              >
                <div className="flex items-center justify-between text-sm">
                  <div className="flex items-center gap-2 font-medium">
                    {tool.installed || ev?.done ? (
                      <CheckCircle2 className="h-4 w-4 text-emerald-400" />
                    ) : installing && ev && !ev.error ? (
                      <Loader2 className="h-4 w-4 animate-spin text-fuchsia-400" />
                    ) : (
                      <Download className="h-4 w-4 text-zinc-500" />
                    )}
                    <span>{tool.label}</span>
                  </div>
                  <span className="text-xs text-zinc-400">
                    {tool.installed || ev?.done
                      ? "Pronto"
                      : ev?.error
                      ? "Erro"
                      : ev?.stage === "extracting"
                      ? "Extraindo..."
                      : ev?.downloadedBytes
                      ? `${formatBytes(ev.downloadedBytes)}${
                          ev.totalBytes ? ` / ${formatBytes(ev.totalBytes)}` : ""
                        }`
                      : "Pendente"}
                  </span>
                </div>

                <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
                  <div
                    className={`h-full transition-all duration-200 ${
                      ev?.error
                        ? "bg-rose-500"
                        : tool.installed || ev?.done
                        ? "bg-emerald-500"
                        : "bg-fuchsia-500"
                    }`}
                    style={{ width: `${pct}%` }}
                  />
                </div>
                {ev?.error && (
                  <p className="mt-1.5 text-xs text-rose-400">{ev.error}</p>
                )}
              </div>
            );
          })}
        </div>

        <div className="mt-6 flex flex-wrap items-center justify-end gap-3">
          {bootstrap.karaokeReady && !bootstrap.allReady && (
            <button
              type="button"
              onClick={onContinueKaraokeOnly}
              className="inline-flex items-center gap-2 rounded-xl border border-zinc-700 bg-zinc-800 px-4 py-2.5 text-sm font-medium text-zinc-100 hover:bg-zinc-700"
            >
              <Play className="h-4 w-4" />
              Usar modo &ldquo;Já é karaokê&rdquo; agora
            </button>
          )}
          <button
            type="button"
            disabled={installing}
            onClick={onStartInstall}
            className="inline-flex items-center gap-2 rounded-xl bg-fuchsia-600 px-5 py-2.5 text-sm font-semibold text-white hover:bg-fuchsia-500 disabled:opacity-60"
          >
            {installing ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" />
                Baixando...
              </>
            ) : (
              <>
                <Download className="h-4 w-4" />
                Baixar tudo automaticamente
              </>
            )}
          </button>
        </div>
      </div>
    </div>
  );
}
