# Resenha-okê 🎤

App desktop nativo para Windows (**Tauri v2: Rust + React**) que transforma qualquer música do YouTube em karaokê localmente e de graça — pensado para rodar em um notebook Windows simples ligado a uma caixinha de som, **sem precisar instalar Python**.

## Instalar no outro notebook Windows

1. Abra a aba **Releases** deste repositório no GitHub.
2. Baixe e execute o instalador **`Resenha-okê_*_x64-setup.exe`**.
3. Na primeira abertura, clique em **Baixar tudo automaticamente** — o app baixa `yt-dlp.exe`, `ffmpeg.exe`, ONNX Runtime (DirectML/CPU), o modelo de remoção de voz (`UVR-MDX-NET-Inst_HQ_3.onnx`) e o `whisper.cpp` para `%LOCALAPPDATA%\resenha-oke`.
   - Assim que `yt-dlp` e `FFmpeg` terminam, você já pode usar o modo **"Já é karaokê"** imediatamente.

## Recursos

- **Busca no YouTube ou link direto** dentro do app (`yt-dlp`, sem chave de API).
- **Atalho "Já é karaokê"** (com detecção automática pelo título): pula a conversão e toca o vídeo direto.
- **Remoção de voz local em Rust (2 faixas leve):** ONNX Runtime (`ort`) + STFT/iSTFT MDX-Net (`UVR-MDX-NET-Inst_HQ_3.onnx`), com aceleração DirectML opcional e fallback automático para CPU.
- **Letras sincronizadas em cascata:** LRCLIB → legendas do YouTube → transcrição local via `whisper.cpp`, com ajuste de sincronia (`-0.5s` / `+0.5s`) e botão **Trocar letra / IA** no player.
- **Controle de voz guia (0%–100%)**, vídeo escurecido ou fundo limpo, modo tela cheia (`F11`), biblioteca local em cache e fila com pré-conversão da próxima faixa em segundo plano.
- **Dois modos de microfone:**
  - *Microfone na caixinha / Sem mic*: reproduz apenas a música, sem captura de microfone no PC.
  - *Microfone no notebook*: captura WASAPI em Rust (`cpal`) com volume, mudo, reverb leve, pausa automática da pré-conversão da fila e aviso de latência para caixas Bluetooth.
- **Manutenção:** botão 1-clique para atualizar `yt-dlp.exe` e suporte opcional a `cookies.txt` nas Configurações.

## Continuar o desenvolvimento em outro PC

Pré-requisitos: **Node.js 20+**, **Rust (MSVC toolchain)** e **Visual Studio Build Tools (C++)**.

```powershell
git clone https://github.com/Gs-Toledo/resenha-oke.git
cd resenha-oke
npm install
npm run tauri dev
```

### Rodar todos os testes

```powershell
npm test
cargo test --lib --manifest-path src-tauri/Cargo.toml
```

### Gerar o instalador Windows (`.exe`) localmente

```powershell
npm run tauri build
```

O instalador `.exe` é salvo em `src-tauri/target/release/bundle/nsis/`.

### Publicar nova versão no GitHub Releases

```powershell
git tag v0.1.0
git push origin v0.1.0
```

O workflow `.github/workflows/release.yml` compila em `windows-latest`, executa todos os testes e anexa o instalador `.exe` automaticamente na aba **Releases**.

## Documentação de Engenharia

- [Documento de Design](docs/superpowers/specs/2026-12-31-resenha-oke-design.md)
- [Plano de Implementação](docs/superpowers/plans/2026-12-31-resenha-oke-plan.md)
