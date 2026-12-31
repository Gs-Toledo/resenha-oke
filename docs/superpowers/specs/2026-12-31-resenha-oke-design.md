# Design — Resenha-okê (App Desktop de Karaokê com YouTube para Windows)

**Nome de exibição:** Resenha-okê  
**Slug do repositório / pacote / pasta de dados:** `resenha-oke` (`%LOCALAPPDATA%\resenha-oke`)  
**Data:** 2026-12-31  
**Escopo / Porte:** Projeto completo (app desktop greenfield + empacotamento `.exe` + repositório público no GitHub com Releases)  
**Status:** Aprovado pelo usuário

---

## 1. Intenção e Porquê

O **Resenha-okê** é um aplicativo desktop simples e descomplicado para **uso próprio em casa**, rodando em um **notebook Windows simples conectado a uma caixinha de som**. A ideia é escolher qualquer música do YouTube (pesquisando no próprio app ou colando um link), apertar play e cantar — sem custos recorrentes de API/assinatura, sem precisar instalar Python nem configurar dependências técnicas no notebook de uso, e com todo o código e o instalador `.exe` salvos no GitHub para facilitar tanto instalar no outro notebook quanto continuar o desenvolvimento de qualquer PC.

---

## 2. Objetivos, Não-Objetivos e Anti-Objetivos

### Objetivos (decididos pelo usuário)
- **Entrada pelo YouTube:** pesquisar músicas do YouTube direto no app ou colar uma URL do YouTube.
- **Atalho "Já é karaokê":** ao selecionar uma música, poder marcar se o vídeo já é de karaokê para pular a conversão (sem remover voz nem buscar/gerar letra) e tocar o vídeo direto.
- **Conversão gratuita de músicas normais:** para clipes/músicas comuns do YouTube, remover a voz localmente (sem APIs pagas) em até **~1:30** em um notebook Windows simples, e obter a letra sincronizada automaticamente — buscando primeiro na internet e gerando por IA local caso não exista.
- **Fila de músicas:** montar e gerenciar uma fila de reprodução.
- **Dois modos de microfone:** suportar tanto **microfone na caixinha / sem microfone no PC** quanto **microfone ligado no notebook** (captura e mixagem com a música saindo para a caixinha).
- **Portabilidade e backup completo no GitHub:**
  - Repositório **público** no GitHub (`resenha-oke`) com todo o código-fonte, documentação (design + plano) e arquivos necessários para continuar o desenvolvimento fora deste PC.
  - Build Windows que gera um **instalador `.exe`** tanto localmente quanto automaticamente via **GitHub Actions na aba Releases**, para baixar e instalar direto no outro notebook Windows sem instalar Python.
- **Stack escolhida:** **Tauri v2 (Rust + React)**, 100% nativo sem Python.

### Decisões de escopo v1 assumidas por nós *(aprovadas pelo usuário)*
- **[Nossa decisão] Biblioteca / cache local persistente:** salvar músicas já convertidas (e vídeos de karaokê baixados) em `%LOCALAPPDATA%\resenha-oke\library\` para tocar instantaneamente nas próximas vezes sem esperar nova conversão, com tela simples para ver/limpar espaço ocupado.
- **[Nossa decisão] Controle gradual de voz guia (0%–100%):** manter tanto `instrumental` quanto `vocals` em cache e expor um slider de volume da voz original no player (0% para karaokê puro, ~15–25% como voz guia).
- **[Nossa decisão] Fundo alternável em músicas convertidas:** baixar também o vídeo (até 720p) para exibir bem escurecido atrás da letra sincronizada, com botão no player para alternar para fundo limpo com a capa borrada (e opção nas configurações para baixar só áudio se quiser economizar disco/tempo).
- **[Nossa decisão] Pré-conversão da próxima música na fila:** enquanto a música atual toca, a próxima música normal da fila já começa a converter em segundo plano — **porém pausada/reduzida automaticamente enquanto o modo "Microfone no notebook" estiver ativo**, garantindo zero engasgos de áudio no notebook simples.
- **[Nossa decisão] Recuperação de letra errada / fora de tempo:** controles rápidos no player para ajustar atraso/adiantamento (`-0.5s` / `+0.5s`) e um botão **"Trocar letra / Gerar com IA"** que permite escolher outro resultado retornado pelo LRCLIB ou forçar a transcrição local com `whisper-cli.exe` sobre o `vocals.wav` já salvo, substituindo o `lyrics.lrc` em cache.
- **[Nossa decisão] Auto-sugestão de "Já é karaokê":** pré-marcar a caixa automaticamente quando o título do vídeo contiver termos óbvios como `karaoke`, `karaokê` ou `instrumental` (sempre editável antes de confirmar).
- **[Nossa decisão] YouTube anônimo por padrão + escape opcional `cookies.txt`:** sem fluxo pesado de login do YouTube na v1; caso algum vídeo tenha restrição de idade ou bloqueio anti-bot do YouTube, o app mostra uma mensagem clara e oferece um campo opcional nas Configurações para importar um `cookies.txt`.
- **[Nossa decisão] Atualização de `yt-dlp` em 1 clique:** botão nas Configurações para baixar a versão mais recente do `yt-dlp.exe` quando o YouTube mudar sua API interna.
- **[Nossa decisão] Slug técnico sem acento:** nome de exibição **Resenha-okê**, slug técnico **`resenha-oke`** no GitHub, pacotes e diretórios Windows (evita bugs de encoding em caminhos de ferramentas CLI).

### Não-Objetivos (fora da v1)
- **Pontuação / análise de afinação (pitch scoring):** explicitamente opcional e fora da primeira versão.
- **Suporte a macOS ou Linux:** foco exclusivo em Windows 10/11 (x64).
- **Contas de usuário, nuvem para biblioteca ou controle remoto pelo celular.**
- **Transposição de tom (pitch shift) ou editor completo de timestamps linha a linha.**

### Anti-Objetivos (o que faria o app falhar mesmo funcionando tecnicamente)
- Exigir que o usuário instale Python, CUDA, FFmpeg ou execute comandos no terminal no outro notebook Windows.
- Consumir RAM excessiva (>2 GB) ou travar em um **notebook simples** (ex: 8 GB de RAM, CPU modesta e vídeo integrado sem GPU dedicada).
- Passar com frequência de ~1:30 por música normal em CPU de notebook por usar um modelo pesado demais.
- Depender de chaves de API pagas ou serviços com limite diário restritivo.
- Produzir engasgos no som ou atraso sem aviso no modo "microfone no notebook" (especialmente com caixas Bluetooth).

---

## 3. Restrições

- **Hardware de destino:** **notebook Windows simples** (10/11 x64, assumindo piso de ~8 GB RAM, CPU de notebook sem placa NVIDIA dedicada, possivelmente GPU integrada Intel/AMD).
- **Orçamento de tempo por música normal (1ª vez):** alvo de **~30 s a 1:30** por música típica (~3–4 min) na primeira conversão; instantâneo nas reproduções seguintes via cache local.
- **Custo operacional zero:** todas as buscas, downloads, separação de voz e transcrição de letras usam ferramentas locais gratuitas/open-source ou endpoints públicos sem chave paga.
- **Instalador leve + setup automático:** instalador NSIS `.exe` (~20–30 MB) sem embutir modelos gigantes; ferramentas auxiliares (`yt-dlp.exe`, `ffmpeg.exe`, `whisper-cli.exe`) e modelos de IA são baixados automaticamente pelo próprio app na primeira execução para `%LOCALAPPDATA%\resenha-oke`.
- **Ambiente de desenvolvimento atual:** Windows com Node.js v26, Rust 1.100, Cargo, Git e `gh` (GitHub CLI) instalados; sem Python nem CMake.

---

## 4. Abordagens Consideradas

### Opção 1 — Tauri v2 (Rust + React) 100% nativo, sem Python *(Escolhida)*
- **Resumo:** App desktop em Rust (Tauri v2) + React/TypeScript, gerando instalador NSIS `.exe` leve. Separação vocal 2-stem (voz + instrumental) em Rust via ONNX Runtime (`ort` com modelo leve MDX-Net ONNX), letras via LRCLIB + legendas YouTube + `whisper-cli.exe` (`whisper.cpp`), YouTube/mídia via `yt-dlp.exe` + `ffmpeg.exe`, microfone nativo via WASAPI (`cpal`).
- **Trade-offs:** Instalador pequeno, zero Python no notebook de destino, baixo consumo de RAM e baixa latência de áudio; exige cuidado na implementação do pipeline STFT/iSTFT + ONNX em Rust.

### Opção 2 — Tauri v2 (Rust + React) + Motor de IA em Python portátil
- **Resumo:** Mesmo shell Tauri + React, delegando separação e transcrição a `audio-separator` + `faster-whisper` em um runtime Python portátil empacotado.
- **Trade-offs:** Menos código de DSP em Rust e acesso direto ao ecossistema UVR, porém adiciona 600 MB–2 GB de dependências Python, início mais lento e empacotamento Windows mais frágil.

### Opção 3 — C# (.NET + WebView2) + React
- **Resumo:** Backend .NET com WebView2, `Microsoft.ML.OnnxRuntime.DirectML` e `NAudio` (WASAPI).
- **Trade-offs:** Ótima integração nativa Windows, mas exige montar empacotamento `.exe`, ponte IPC e janela manualmente (que o Tauri já entrega prontos) e gera executável base maior (~70–100 MB).

**Por que a Opção 1 foi escolhida:** Combina a preferência por React com o melhor resultado para distribuir um `.exe` leve em um notebook Windows simples sem Python, além de já termos Rust e Node instalados aqui e builds gratuitos no GitHub Actions em repositório público.

---

## 5. Fluxos Principais e Experiência do Usuário

### 5.1 Primeira Execução (Setup Automático)
Ao abrir o **Resenha-okê** pela primeira vez no outro notebook (ou se algum binário/modelo estiver ausente), o app exibe uma tela simples de **Preparação Inicial** com barra de progresso individual e verificação de integridade:
1. `yt-dlp.exe` (release oficial GitHub).
2. `ffmpeg.exe` (build essencial Windows x64).
3. Modelo ONNX leve 2-stem de separação vocal (`UVR-MDX-NET-Inst_HQ_3.onnx`, ~60 MB) salvo em `%LOCALAPPDATA%\resenha-oke\models\`.
4. `whisper-cli.exe` (`whisper-bin-x64.zip` do `ggml-org/whisper.cpp`) + modelo multilíngue quantizado leve (`ggml-base.bin` ou `ggml-small-q5_1.bin`, ~140–190 MB) — baixado no setup inicial ou sob demanda no primeiro fallback de letra.

Assim que `yt-dlp.exe` e `ffmpeg.exe` terminam, músicas marcadas como **"Já é karaokê"** já podem ser usadas imediatamente.

### 5.2 Buscar e Adicionar Músicas
- Barra única no topo aceita **termo de busca** (ex: `Evidências Chitãozinho`) OU **URL do YouTube** (`youtube.com/watch?v=...`, `youtu.be/...`).
- Busca via `yt-dlp --flat-playlist --dump-json "ytsearch10:<query>"` (sem necessidade de chave de API).
- Cada resultado exibe miniatura, título, canal, duração e controles diretos:
  - Toggle/checkbox **"Já é karaokê"** (auto-sugerido quando o título contém `karaoke`, `karaokê` ou `instrumental`).
  - Ações **"Tocar agora"** e **"+ Fila"**.

### 5.3 Pipeline de Preparação de Música
- **Caminho A — "Já é karaokê" marcado:**
  1. Se já estiver no cache local, abre na hora.
  2. Caso contrário, baixa o vídeo em MP4 compatível (H.264 + AAC, até 720p via `yt-dlp` + `ffmpeg`) para o cache local — evitando bloqueios de embed do YouTube (erro 150/153) e anúncios.
  3. Pula remoção de voz e letras; pronto em poucos segundos.

- **Caminho B — Música normal (conversão para karaokê):**
  1. **Cache hit?** Se esse `video_id` já foi convertido antes no modo normal, carrega direto da biblioteca local (instantâneo).
  2. **Download:** baixa o áudio (WAV/M4A) e o vídeo até 720p (para fundo escurecido opcional; pode ser desativado nas configurações para modo só-áudio) via `yt-dlp` + `ffmpeg`.
  3. **Separação vocal leve 2-stem (local, grátis):**
     - O motor principal usa **MDX-Net 2-stem ONNX via `ort` + `rustfft`** (STFT → inferência ONNX em chunks com overlap-add → iSTFT), produzindo `instrumental.wav` e `vocals.wav`.
     - Memória contida (<1 GB de pico), compatível com CPU de notebook simples dentro do alvo de **~30 s a 1:30** por música, com suporte opcional a DirectML (desativável nas configurações e com fallback automático para CPU caso o driver de vídeo integrado falhe).
  4. **Cascata de Letras Sincronizadas (local/grátis):**
     - **Tentativa 1 — LRCLIB (`https://lrclib.net/api/search`):** limpa ruídos comuns do título do YouTube (`(Official Video)`, `[HD]`, `Clipe Oficial`, etc.), busca candidatos e prioriza resultado com `syncedLyrics` cuja duração esteja próxima (`±5 s`). Salva também a lista resumida de candidatos nos metadados para permitir troca manual depois.
     - **Tentativa 2 — Legendas do YouTube (`yt-dlp --write-subs --write-auto-subs`):** prioriza legendas manuais no idioma da música e converte VTT/SRT para `.lrc`.
     - **Tentativa 3 — IA Local (`whisper-cli.exe`):** roda Whisper sobre `vocals.wav` (re-amostrado para WAV 16 kHz mono via `ffmpeg`), com detecção automática de idioma (`-l auto`), gerando `.lrc` sincronizado.
     - **Recuperação no player:** se a letra automática vier errada ou fora de tempo, o usuário pode ajustar `±0.5 s` ou clicar em **"Trocar letra / Gerar com IA"** (escolher outro candidato do LRCLIB ou forçar Whisper local sobre o `vocals.wav` em cache).
  5. **Persistência na Biblioteca Local:** salva `meta.json`, `instrumental.wav`, `vocals.wav`, `video.mp4` (se baixado) e `lyrics.lrc` em `%LOCALAPPDATA%\resenha-oke\library\<video_id>\`.

### 5.4 Tela Principal e Player (Esboço)

```text
+-----------------------------------------------------------------------+
| Resenha-okê | [ Pesquisar no YouTube ou colar link... ] [Buscar] [Mic]|
+---------------------------------------------------+-------------------+
|                                                   | FILA (3)          |
|         (Vídeo escurecido ou capa borrada)        | 1. Evidências ▶   |
|                                                   | 2. Tempo Perdido  |
|             linha anterior (suave)                |    [Convertendo   |
|       >>> LINHA ATUAL EM DESTAQUE <<<             |     64%...]       |
|              próxima linha (suave)                | 3. Anna Júlia     |
|                                                   |    [Já é karaokê] |
|  [Vídeo/Limpo] [Letra -0.5s|+0.5s] [Trocar letra] |                   |
|                                                   | BIBLIOTECA (12)   |
|  [▶/❚❚] [⏭]  01:24 ━━━━━━●────────── 04:12       | • Músicas salvas  |
|  Música: [━━━●]  Voz guia: [●───]  Mic: [━━●─]    |   (clique p/ fila)|
+---------------------------------------------------+-------------------+
```

### 5.5 Áudio e Dois Modos de Microfone
Seletor rápido na barra superior (e nas configurações) com 2 modos:
1. **Microfone na caixinha / Sem microfone no PC (padrão):** reproduz apenas a música, sem captura de microfone.
2. **Microfone no notebook:** escolhe entrada e saída Windows, captura via WASAPI em Rust (`cpal`) com baixa latência, mistura na saída com volume, mudo rápido e reverb leve opcional, pausa automaticamente a pré-conversão da fila em segundo plano e exibe aviso de latência para caixas Bluetooth.

---

## 6. Arquitetura Técnica, Repositório GitHub e Empacotamento

- **Repositório GitHub (Público):** `resenha-oke`
- **Build e Releases no GitHub (`.exe`):** `npm run tauri build` local + `.github/workflows/release.yml` em `windows-latest` publicando o instalador NSIS `.exe` na aba Releases.

---

## 7. O Que Fica a Cargo do Implementador (Builder)

- Biblioteca de estilização e ícones do React, paleta visual e animações de destaque da letra.
- Parâmetros STFT verificados do modelo MDX-Net ONNX e formato de arquivo em cache.
- Formato interno do índice da biblioteca local (JSON vs SQLite).
- Estratégia exata de sincronização entre relógio de áudio Rust e `<video>` mudo.
- Modelo Whisper quantizado padrão e parâmetros do reverb leve.
- Testes automatizados.
