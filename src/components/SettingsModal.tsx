import { useEffect, useState } from "react";
import {
  AlertTriangle,
  FileKey2,
  HardDrive,
  Laptop,
  RefreshCw,
  Speaker,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../api";
import { formatBytes } from "../lib/lrc";
import type { AppSettings, AudioDevicesResponse } from "../types";

interface SettingsModalProps {
  settings: AppSettings;
  devices: AudioDevicesResponse;
  librarySizeBytes: number;
  onRefreshDevices: () => void;
  onSave: (next: AppSettings) => void;
  onUpdateYtDlp: () => void;
  onClearCache: () => void;
  onClose: () => void;
}

export function SettingsModal({
  settings,
  devices,
  librarySizeBytes,
  onRefreshDevices,
  onSave,
  onUpdateYtDlp,
  onClearCache,
  onClose,
}: SettingsModalProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    setDraft(settings);
    onRefreshDevices();
  }, [settings, onRefreshDevices]);

  const handlePickCookies = async () => {
    const file = await api.pickCookiesFile();
    if (file) {
      setDraft((d) => ({ ...d, cookiesFile: file }));
    }
  };

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
      <div className="flex max-h-[88vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-zinc-800 bg-zinc-900 shadow-2xl">
        <div className="flex items-center justify-between border-b border-zinc-800 px-5 py-4">
          <h2 className="text-lg font-bold">Configurações — Resenha-okê</h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="flex-1 space-y-6 overflow-y-auto p-5 text-sm">
          {/* Microphone Mode */}
          <section>
            <h3 className="text-xs font-bold uppercase tracking-wider text-zinc-400">
              Modo do Microfone
            </h3>
            <div className="mt-2.5 grid grid-cols-1 gap-3 sm:grid-cols-2">
              <button
                type="button"
                onClick={() => setDraft((d) => ({ ...d, micMode: "speaker" }))}
                className={`flex items-start gap-3 rounded-xl border p-3.5 text-left transition ${
                  draft.micMode === "speaker"
                    ? "border-fuchsia-500 bg-fuchsia-600/15"
                    : "border-zinc-800 bg-zinc-950/60 hover:border-zinc-700"
                }`}
              >
                <Speaker className="mt-0.5 h-5 w-5 shrink-0 text-fuchsia-400" />
                <div>
                  <div className="font-semibold text-zinc-100">
                    Microfone na caixinha / Sem mic
                  </div>
                  <p className="mt-0.5 text-xs text-zinc-400">
                    O app toca só a música na caixinha. Sem captura de microfone no PC.
                  </p>
                </div>
              </button>

              <button
                type="button"
                onClick={() => setDraft((d) => ({ ...d, micMode: "notebook" }))}
                className={`flex items-start gap-3 rounded-xl border p-3.5 text-left transition ${
                  draft.micMode === "notebook"
                    ? "border-emerald-500 bg-emerald-600/15"
                    : "border-zinc-800 bg-zinc-950/60 hover:border-zinc-700"
                }`}
              >
                <Laptop className="mt-0.5 h-5 w-5 shrink-0 text-emerald-400" />
                <div>
                  <div className="font-semibold text-zinc-100">
                    Microfone no notebook
                  </div>
                  <p className="mt-0.5 text-xs text-zinc-400">
                    Mistura sua voz (WASAPI) com a música e envia tudo para a saída.
                  </p>
                </div>
              </button>
            </div>

            {draft.micMode === "notebook" && (
              <div className="mt-3 space-y-3 rounded-xl border border-zinc-800 bg-zinc-950/60 p-4">
                <div className="flex items-start gap-2.5 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs text-amber-200">
                  <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
                  <p>
                    <strong>Dica sobre atraso (latência):</strong> caixas conectadas por{" "}
                    <strong>cabo P2 ou USB</strong> têm atraso mínimo. Caixas{" "}
                    <strong>Bluetooth</strong> adicionam atraso físico (~100–300 ms) fora do
                    controle do app quando o microfone passa pelo notebook. Além disso, a
                    pré-conversão da fila é pausada automaticamente enquanto este modo está ativo.
                  </p>
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="block text-xs">
                    <span className="text-zinc-400">Dispositivo de entrada (Microfone)</span>
                    <select
                      value={draft.micInputDevice ?? ""}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          micInputDevice: e.target.value || null,
                        }))
                      }
                      className="mt-1 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-xs text-zinc-100"
                    >
                      <option value="">Padrão do Windows</option>
                      {devices.inputs.map((dev) => (
                        <option key={dev.name} value={dev.name}>
                          {dev.name} {dev.isDefault ? "(Padrão)" : ""}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="block text-xs">
                    <span className="text-zinc-400">Dispositivo de saída (Caixinha)</span>
                    <select
                      value={draft.audioOutputDevice ?? ""}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          audioOutputDevice: e.target.value || null,
                        }))
                      }
                      className="mt-1 w-full rounded-lg border border-zinc-700 bg-zinc-900 px-2.5 py-2 text-xs text-zinc-100"
                    >
                      <option value="">Padrão do Windows</option>
                      {devices.outputs.map((dev) => (
                        <option key={dev.name} value={dev.name}>
                          {dev.name} {dev.isDefault ? "(Padrão)" : ""}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>

                <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
                  <input
                    type="checkbox"
                    checked={draft.micReverb}
                    onChange={(e) =>
                      setDraft((d) => ({ ...d, micReverb: e.target.checked }))
                    }
                    className="h-4 w-4 accent-emerald-500"
                  />
                  Ativar eco/reverb leve na voz por padrão
                </label>
              </div>
            )}
          </section>

          {/* Conversion & Performance */}
          <section className="space-y-3 border-t border-zinc-800 pt-4">
            <h3 className="text-xs font-bold uppercase tracking-wider text-zinc-400">
              Conversão & Desempenho
            </h3>

            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-zinc-800 bg-zinc-950/60 p-3">
              <div>
                <div className="font-medium text-zinc-100">
                  Usar aceleração DirectML (GPU integrada/dedicada)
                </div>
                <p className="text-xs text-zinc-400">
                  Acelera a remoção de voz quando compatível; cai para CPU automaticamente se falhar.
                </p>
              </div>
              <input
                type="checkbox"
                checked={draft.useDirectml}
                onChange={(e) =>
                  setDraft((d) => ({ ...d, useDirectml: e.target.checked }))
                }
                className="h-4 w-4 accent-fuchsia-500"
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-zinc-800 bg-zinc-950/60 p-3">
              <div>
                <div className="font-medium text-zinc-100">
                  Baixar vídeo para fundo em músicas convertidas
                </div>
                <p className="text-xs text-zinc-400">
                  Desmarque para economizar espaço e acelerar downloads (usa a capa borrada ao fundo).
                </p>
              </div>
              <input
                type="checkbox"
                checked={draft.downloadVideoForConverted}
                onChange={(e) =>
                  setDraft((d) => ({
                    ...d,
                    downloadVideoForConverted: e.target.checked,
                  }))
                }
                className="h-4 w-4 accent-fuchsia-500"
              />
            </label>
          </section>

          {/* YouTube maintenance */}
          <section className="space-y-3 border-t border-zinc-800 pt-4">
            <h3 className="text-xs font-bold uppercase tracking-wider text-zinc-400">
              YouTube & Manutenção
            </h3>

            <div className="rounded-xl border border-zinc-800 bg-zinc-950/60 p-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <div className="font-medium text-zinc-100">
                    Arquivo cookies.txt (opcional)
                  </div>
                  <p className="text-xs text-zinc-400">
                    Use apenas se algum vídeo pedir verificação anti-bot ou restrição de idade.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={handlePickCookies}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium hover:bg-zinc-700"
                  >
                    <FileKey2 className="h-3.5 w-3.5" />
                    Importar
                  </button>
                  {draft.cookiesFile && (
                    <button
                      type="button"
                      onClick={() => setDraft((d) => ({ ...d, cookiesFile: null }))}
                      className="rounded-lg px-2 py-1.5 text-xs text-rose-300 hover:bg-rose-500/15"
                    >
                      Remover
                    </button>
                  )}
                </div>
              </div>
              {draft.cookiesFile && (
                <p className="mt-2 truncate font-mono text-[11px] text-zinc-400">
                  {draft.cookiesFile}
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-950/60 p-3">
              <div>
                <div className="font-medium text-zinc-100">
                  Atualizar YouTube (yt-dlp)
                </div>
                <p className="text-xs text-zinc-400">
                  Baixa a versão mais nova do yt-dlp.exe caso o YouTube mude algo.
                </p>
              </div>
              <button
                type="button"
                onClick={onUpdateYtDlp}
                className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-800 px-3 py-1.5 text-xs font-medium hover:bg-zinc-700"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                Atualizar agora
              </button>
            </div>
          </section>

          {/* Local Storage */}
          <section className="border-t border-zinc-800 pt-4">
            <h3 className="text-xs font-bold uppercase tracking-wider text-zinc-400">
              Biblioteca Local (Cache)
            </h3>
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-950/60 p-3">
              <div className="flex items-center gap-2.5">
                <HardDrive className="h-5 w-5 text-zinc-400" />
                <div>
                  <div className="font-medium text-zinc-100">
                    Espaço usado: {formatBytes(librarySizeBytes)}
                  </div>
                  <p className="text-xs text-zinc-400">
                    Salvo em %LOCALAPPDATA%\resenha-oke\library
                  </p>
                </div>
              </div>
              {confirmClear ? (
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      onClearCache();
                      setConfirmClear(false);
                    }}
                    className="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-500"
                  >
                    Confirmar limpeza
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmClear(false)}
                    className="rounded-lg bg-zinc-800 px-2.5 py-1.5 text-xs text-zinc-300"
                  >
                    Cancelar
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => setConfirmClear(true)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  Limpar cache
                </button>
              )}
            </div>
          </section>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-zinc-800 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            className="rounded-xl border border-zinc-700 bg-zinc-800 px-4 py-2 text-xs font-medium text-zinc-200 hover:bg-zinc-700"
          >
            Cancelar
          </button>
          <button
            type="button"
            onClick={() => {
              onSave(draft);
              onClose();
            }}
            className="rounded-xl bg-fuchsia-600 px-5 py-2 text-xs font-semibold text-white hover:bg-fuchsia-500"
          >
            Salvar configurações
          </button>
        </div>
      </div>
    </div>
  );
}
