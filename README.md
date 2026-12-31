# Resenha-okê 🎤

App desktop nativo para Windows (Tauri v2: Rust + React) que transforma qualquer música do YouTube em karaokê localmente e de graça — sem precisar instalar Python no notebook.

## Recursos

- **Busca no YouTube ou link direto** dentro do app (`yt-dlp`).
- **Atalho "Já é karaokê"** (com auto-sugestão pelo título): pula a conversão e toca o vídeo direto.
- **Remoção de voz local em Rust** via ONNX Runtime (`UVR-MDX-NET-Inst_HQ_3.onnx`, 2 faixas leve para notebooks simples, com DirectML opcional e fallback automático para CPU).
- **Letras sincronizadas automáticas:** busca no LRCLIB → legendas do YouTube → transcrição local via `whisper.cpp`, com ajuste rápido (`-0.5s` / `+0.5s`) e troca/regeneração no player.
- **Controle de voz guia (0%–100%)**, vídeo escurecido ou fundo limpo, modo tela cheia (`F11`), biblioteca local em cache e fila com pré-conversão automática.
- **Dois modos de microfone:** *Microfone na caixinha* (sem captura no PC) e *Microfone no notebook* (WASAPI nativo com volume, mudo, reverb leve e pausa automática da pré-conversão em segundo plano).

## Desenvolvimento local

Pré-requisitos: Node.js 20+, Rust (MSVC toolchain) e Visual Studio Build Tools.

```powershell
npm install
npm run tauri dev
```

### Testes

```powershell
npm test
cargo test --manifest-path src-tauri/Cargo.toml
```

### Gerar instalador Windows (`.exe`)

```powershell
npm run tauri build
```

O instalador NSIS é gerado em `src-tauri/target/release/bundle/nsis/`.

## Documentação

- [Documento de Design](docs/superpowers/specs/2026-12-31-resenha-oke-design.md)
- [Plano de Implementação](docs/superpowers/plans/2026-12-31-resenha-oke-plan.md)
