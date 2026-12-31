# Resenha-okê Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build **Resenha-okê**, a native Windows desktop YouTube karaoke app (Tauri v2 Rust + React/TypeScript) with zero Python dependency, local 2-stem MDX-Net vocal removal, automatic synced lyrics cascade (LRCLIB → YouTube captions → local `whisper-cli.exe`), "Já é karaokê" shortcut, smart queue, local library cache, dual microphone modes (speaker vs Windows WASAPI notebook mic), NSIS `.exe` installer, and public GitHub repo + Releases workflow.

**Architecture:** A Tauri v2 desktop shell hosts a React + TypeScript + Vite + Tailwind UI talking via typed IPC commands and events to modular Rust services (`tools`, `youtube`, `lyrics`, `separation`, `library`, `audio`, `queue`). All external binaries (`yt-dlp.exe`, `ffmpeg.exe`, `whisper-cli.exe`) and AI models (`UVR-MDX-NET-Inst_HQ_3.onnx`, `ggml-base.bin`) are downloaded on first run into `%LOCALAPPDATA%\resenha-oke` so the NSIS `.exe` stays small (~20–30 MB) and requires zero manual setup on a simple Windows notebook.

**Tech Stack:** Rust (Tauri v2, `ort` v2 with `directml`, `rustfft`, `hound`, `cpal`, `reqwest`, `tokio`, `serde`, `zip`), React 19 + TypeScript + Vite + Tailwind CSS + Lucide Icons + Vitest, GitHub Actions (`windows-latest` NSIS bundle).

**Spec:** [2026-12-31-resenha-oke-design.md](../specs/2026-12-31-resenha-oke-design.md)

## Global Constraints

- Display name: **Resenha-okê**; technical slug / GitHub repo / `%LOCALAPPDATA%` folder: **`resenha-oke`** (ASCII, no accents).
- Target OS & hardware floor: Windows 10/11 x64 on a **simple laptop** (~8 GB RAM, modest CPU, integrated GPU or CPU-only); target first conversion time **~30 s to 1:30** per normal song, peak RAM < 1–2 GB.
- Zero recurring API cost; zero Python, CUDA, or manual CLI installation required on the target Windows notebook.
- Public GitHub repository `resenha-oke` containing all source, spec, plan, README, and `.github/workflows/release.yml` publishing the NSIS `.exe` installer to GitHub Releases.
- Local data root: `%LOCALAPPDATA%\resenha-oke` (`tools/`, `models/`, `library/`, `settings.json`).
- All user-facing UI strings in Brazilian Portuguese.

## Review Focus

1. **Unusual YouTube URLs & noisy titles** (`/shorts/<id>`, `youtu.be/<id>?si=...`, `&list=...`, `&t=42s`, titles like `Artista - Música (Ao Vivo) [Clipe Oficial HD]`): must extract the exact 11-char video ID, strip noise before LRCLIB search, and never choke on playlist/tracking params. *(Pinned in Task 3)*
2. **Messy `.lrc` / `.vtt` lyrics & wrong-duration LRCLIB matches** (multi-timestamp lines `[00:12.34][01:05.00]Refrão`, YouTube VTT `<c>` tags and overlapping cue timings, empty lines, LRCLIB hits >5 s off track duration): must expand/sort timestamps, strip tags, reject >5 s mismatches, and degrade gracefully with empty lyrics. *(Pinned in Task 4 & Task 9)*
3. **MDX-Net STFT/iSTFT edge inputs & mid-job pause/cancel** (short audio < 1 chunk, non-hop-aligned lengths, silence, or cooperative pause/cancel mid-song; DirectML failure on older iGPUs): must output exact-length finite stereo PCM without NaN/clipping, honor pause/cancel between chunks, and fall back to CPU automatically. *(Pinned in Task 5)*
4. **Corrupted or partial local cache entries** (e.g., user deleted `vocals.wav` or `video.mp4` inside `library/<video_id>` while `index.json` still references the song): cache lookup must verify required files exist on disk and treat broken entries as cache misses instead of crashing playback. *(Pinned in Task 6)*
5. **Queue preemption & live-mic protection races** ("Tocar agora" while item #2 converts in background, removing an active job, or toggling `MicMode::Notebook` mid-conversion): scheduler must cancel/pause cleanly without orphaned temp files or deadlocks and resume when mic mode switches back to Speaker. *(Pinned in Task 8)*

---

## File Structure Map

```text
C:\Projects\resenha-oke\
├── .github/workflows/release.yml
├── README.md
├── package.json
├── vite.config.ts
├── vitest.config.ts
├── tsconfig.json
├── index.html
├── docs/superpowers/
│   ├── specs/2026-12-31-resenha-oke-design.md
│   └── plans/2026-12-31-resenha-oke-plan.md
├── src/
│   ├── main.tsx
│   ├── index.css
│   ├── App.tsx
│   ├── types.ts
│   ├── api.ts
│   ├── lib/lrc.ts
│   ├── lib/lrc.test.ts
│   ├── hooks/useKaraokeState.ts
│   └── components/
│       ├── SetupScreen.tsx
│       ├── SearchBar.tsx
│       ├── SearchResultsModal.tsx
│       ├── KaraokeStage.tsx
│       ├── Sidebar.tsx
│       └── SettingsModal.tsx
└── src-tauri/
    ├── Cargo.toml
    ├── build.rs
    ├── tauri.conf.json
    ├── capabilities/default.json
    ├── icons/
    └── src/
        ├── main.rs
        ├── lib.rs
        ├── models.rs
        ├── paths.rs
        ├── settings.rs
        ├── tools.rs
        ├── youtube.rs
        ├── lyrics.rs
        ├── separation.rs
        ├── library.rs
        ├── audio.rs
        ├── queue.rs
        └── commands.rs
```

---

### Task 1: Project Scaffolding, Git Init & Public GitHub Repo Backup

**Files:**
- Create: `package.json`, `vite.config.ts`, `vitest.config.ts`, `tsconfig.json`, `index.html`, `src/main.tsx`, `src/App.tsx`, `src/index.css`
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/icons/*`
- Create: `.gitignore`, `README.md`

**Interfaces:**
- Produces: Compiling Tauri v2 + React + Tailwind + Vitest workspace in `C:\Projects\resenha-oke`, `asset` protocol enabled for local `%LOCALAPPDATA%\resenha-oke\library` video playback, NSIS bundle configured (`productName: "Resenha-okê"`, `identifier: "com.resenhaoke.app"`), and live public GitHub remote `origin` (`resenha-oke`).

- [ ] **Step 1: Scaffold Vite + React + TypeScript + Tailwind + Vitest & Tauri v2 config**

Create `package.json` (`react`, `react-dom`, `lucide-react`, `@tauri-apps/api`, `vite`, `@vitejs/plugin-react`, `tailwindcss`, `@tailwindcss/vite`, `typescript`, `vitest`, `@tauri-apps/cli`), `src-tauri/Cargo.toml` (`tauri = "2"`, `tauri-plugin-dialog = "2"`, `serde`, `serde_json`, `tokio`, `reqwest`, `ort = { version = "2.0.0-rc.10", default-features = false, features = ["download-binaries", "copy-dylibs", "directml", "ndarray"] }` — verify exact latest 2.0 release on crates.io when adding — `ndarray`, `rustfft`, `hound`, `cpal`, `zip`, `regex`, `thiserror`, `uuid`, `chrono`, `dirs`, `tempfile` dev-dep), and `src-tauri/tauri.conf.json` (with `assetProtocol` enabled for `$APPLOCALDATA/resenha-oke/**` and NSIS target). Generate valid app icons (`.ico`, `.png`) via a quick Node/Canvas or PNG generator script so Tauri builds cleanly.

- [ ] **Step 2: Install frontend dependencies and verify both frontend & Rust compile**

Run: `npm install` then `npm run build` and `cargo check --manifest-path src-tauri/Cargo.toml`
Expected: Vite outputs `dist/` with exit 0; Cargo compiles `resenha-oke` with exit 0.

- [ ] **Step 3: Initialize Git repository, create public GitHub repo `resenha-oke`, and push initial commit**

Run:
```powershell
git init -b main
git add .
git commit -m "chore: scaffold Resenha-okê Tauri v2 + React workspace with design spec and plan"
gh repo create resenha-oke --public --source=. --remote=origin --push
```
Expected: Public GitHub repository `resenha-oke` created and `main` pushed (all docs and scaffolding safely backed up on GitHub).

---

### Task 2: Shared DTOs, Paths, Persistent Settings & Managed Tools Downloader

**Files:**
- Create: `src-tauri/src/models.rs`
- Create: `src-tauri/src/paths.rs`
- Create: `src-tauri/src/settings.rs`
- Create: `src-tauri/src/tools.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces:
  - `AppPaths::from_root(root: PathBuf) -> Self` and `AppPaths::default_windows() -> Result<Self, String>` (`root()`, `tools_dir()`, `models_dir()`, `library_dir()`, `settings_file()`, `yt_dlp_path()`, `ffmpeg_path()`, `whisper_cli_path()`, `mdx_model_path()`, `whisper_model_path()`, `ensure_dirs() -> Result<(), String>`)
  - `AppSettings` (`mic_mode: MicMode`, `mic_input_device: Option<String>`, `audio_output_device: Option<String>`, `mic_volume: f32`, `mic_reverb: bool`, `guide_vocal_default: f32`, `download_video_for_converted: bool`, `use_directml: bool`, `cookies_file: Option<String>`) with `load_settings(&AppPaths) -> AppSettings` and `save_settings(&AppPaths, &AppSettings) -> Result<(), String>`
  - `ToolId` enum (`YtDlp`, `Ffmpeg`, `MdxModel`, `WhisperCli`, `WhisperModel`), `ToolStatus` struct, `ToolProgressEvent` struct
  - `check_tools_status(paths: &AppPaths) -> Vec<ToolStatus>`
  - `karaoke_ready(statuses: &[ToolStatus]) -> bool` (true when `YtDlp` + `Ffmpeg` are installed)
  - `all_tools_ready(statuses: &[ToolStatus]) -> bool`
  - `install_missing_tools<F: Fn(ToolProgressEvent) + Send + Sync>(paths: &AppPaths, on_progress: F) -> Result<(), String>`
  - `update_yt_dlp<F: Fn(ToolProgressEvent) + Send + Sync>(paths: &AppPaths, on_progress: F) -> Result<(), String>`
  - Shared DTOs in `models.rs`: `SearchResult`, `SongMode` (`AlreadyKaraoke`, `Converted`), `LyricsLine`, `LyricsCandidate`, `LyricsSource` (`Lrclib`, `YouTubeCaptions`, `Whisper`, `None`), `SongMeta`, `QueueStatus`, `QueueItem`, `MicMode` (`Speaker`, `Notebook`), `AudioDeviceInfo`, `PlaybackSnapshot`.

- [ ] **Step 1: Write failing unit tests for paths, settings round-trip, and tool readiness logic**

In `src-tauri/src/settings.rs` (`#[cfg(test)]`) and `src-tauri/src/tools.rs` (`#[cfg(test)]`):
- `test_settings_default_and_roundtrip`: verify default `mic_mode == MicMode::Speaker`, `download_video_for_converted == true`, `use_directml == true`; save modified settings to `tempdir` via `AppPaths::from_root`, reload, assert equality.
- `test_settings_corrupt_json_falls_back_to_default`: write invalid JSON to `settings.json`, verify `load_settings` returns `AppSettings::default()` without panicking.
- `test_karaoke_ready_requires_only_yt_dlp_and_ffmpeg`: create dummy `yt-dlp.exe` and `ffmpeg.exe` in temp `tools_dir`, assert `karaoke_ready(&statuses) == true` and `all_tools_ready(&statuses) == false`.
- `test_extract_binary_from_zip_finds_nested_exe`: build an in-memory zip with `bin/ffmpeg.exe` and `whisper-cli.exe`, verify helper extracts target `.exe` into `tools_dir`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml settings:: tools::`
Expected: FAIL (modules not implemented).

- [ ] **Step 3: Implement `models.rs`, `paths.rs`, `settings.rs`, and `tools.rs`**

Use official Windows x64 direct download URLs in `tools.rs`:
- `yt-dlp.exe`: `https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe`
- `ffmpeg.exe`: `https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip` (extract `ffmpeg.exe`)
- `UVR-MDX-NET-Inst_HQ_3.onnx`: `https://huggingface.co/seanghay/uvr_models/resolve/main/UVR-MDX-NET-Inst_HQ_3.onnx`
- `whisper-cli.exe`: `https://github.com/ggml-org/whisper.cpp/releases/latest/download/whisper-bin-x64.zip` (extract `whisper-cli.exe` and any bundled `*.dll` beside it!)
- `ggml-base.bin`: `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin`
Download atomically via `.part` temp file + rename so partial downloads never masquerade as installed tools. Emit `ToolProgressEvent` with downloaded/total bytes.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml settings:: tools::`
Expected: PASS (all tests green).

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/
git commit -m "feat: add shared DTOs, app paths, settings persistence, and managed tools downloader"
git push
```

---

### Task 3: YouTube Search, URL Parsing, Karaoke Heuristic & Media Downloader (`youtube.rs`)

**Files:**
- Create: `src-tauri/src/youtube.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `AppPaths`, `SearchResult` from Task 2.
- Produces:
  - `extract_youtube_id(input: &str) -> Option<String>`
  - `is_likely_karaoke(title: &str) -> bool`
  - `clean_title_for_lyrics(title: &str) -> (Option<String>, String)` (optional artist, cleaned track title)
  - `classify_yt_dlp_error(stderr: &str) -> String` (friendly PT-BR errors for age restriction / bot check / unavailable video)
  - `search_or_resolve(paths: &AppPaths, query: &str, cookies: Option<&Path>) -> Result<Vec<SearchResult>, String>`
  - `download_karaoke_video(paths: &AppPaths, video_id: &str, out_dir: &Path, cookies: Option<&Path>) -> Result<PathBuf, String>` (produces `video.mp4` H.264/AAC ≤720p)
  - `download_normal_media(paths: &AppPaths, video_id: &str, out_dir: &Path, download_video: bool, cookies: Option<&Path>) -> Result<DownloadedMedia, String>` (`audio_wav: PathBuf` 44.1 kHz stereo WAV, `video_mp4: Option<PathBuf>`, `subtitles_vtt: Option<PathBuf>`)

- [ ] **Step 1: Write failing unit tests covering URL edge cases, title cleaning, karaoke heuristic, and error mapping (Review Focus #1)**

In `src-tauri/src/youtube.rs` (`#[cfg(test)]`):
- `test_extract_youtube_id_standard_short_shorts_and_playlist_params`:
  - `"https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDdQw4w9WgXcQ&t=42s"` -> `Some("dQw4w9WgXcQ")`
  - `"https://youtu.be/dQw4w9WgXcQ?si=abc123"` -> `Some("dQw4w9WgXcQ")`
  - `"https://www.youtube.com/shorts/dQw4w9WgXcQ?feature=share"` -> `Some("dQw4w9WgXcQ")`
  - `"Evidências Chitãozinho"` -> `None`
- `test_is_likely_karaoke`:
  - `"Evidências - Karaokê (Tom Original)"` -> `true`
  - `"Bohemian Rhapsody Karaoke Instrumental"` -> `true`
  - `"Evidências (Clipe Oficial)"` -> `false`
- `test_clean_title_for_lyrics_strips_noise_and_splits_artist`:
  - `"Chitãozinho & Xororó - Evidências (Ao Vivo) [Clipe Oficial HD]"` -> `(Some("Chitãozinho & Xororó"), "Evidências")`
  - `"Bohemian Rhapsody (Official Video Remastered 4K)"` -> `(None, "Bohemian Rhapsody")`
- `test_classify_yt_dlp_error_age_and_bot_checks`:
  - stderr with `"Sign in to confirm you’re not a bot"` -> message mentions `cookies.txt` nas Configurações
  - stderr with `"Sign in to confirm your age"` -> message mentions restrição de idade e `cookies.txt`

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml youtube::`
Expected: FAIL.

- [ ] **Step 3: Implement `youtube.rs`**

Run `yt-dlp.exe` with `CREATE_NO_WINDOW` (`0x08000000`) on Windows so no console flashes. For `search_or_resolve`: if `extract_youtube_id` returns `Some(id)`, pass `--no-playlist --dump-json https://www.youtube.com/watch?v=<id>`; otherwise pass `--flat-playlist --dump-json ytsearch10:<query>`. Parse each JSON line into `SearchResult` with `suggested_karaoke = is_likely_karaoke(&title)`. For `download_normal_media`, convert audio cleanly to 44100 Hz stereo 16-bit PCM WAV via `ffmpeg.exe` so Task 5 gets exact input format. Pass `--cookies <path>` whenever `cookies` is `Some` and exists.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml youtube::`
Expected: PASS.

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/src/youtube.rs src-tauri/src/lib.rs
git commit -m "feat: implement YouTube URL parsing, title cleanup, search, and yt-dlp download pipeline"
git push
```

---

### Task 4: Synced Lyrics Pipeline — LRCLIB, VTT/SRT Parser & Local Whisper (`lyrics.rs`)

**Files:**
- Create: `src-tauri/src/lyrics.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `AppPaths`, `LyricsLine`, `LyricsCandidate`, `LyricsSource` (Task 2); `clean_title_for_lyrics` (Task 3).
- Produces:
  - `parse_lrc(input: &str) -> Vec<LyricsLine>`
  - `serialize_lrc(lines: &[LyricsLine]) -> String`
  - `parse_vtt_or_srt(input: &str) -> Vec<LyricsLine>`
  - `select_best_lrclib_candidate(candidates: &[LyricsCandidate], target_duration_sec: Option<f64>) -> Option<usize>`
  - `fetch_lrclib_candidates(title: &str, channel: &str, duration_sec: Option<f64>) -> Result<Vec<LyricsCandidate>, String>`
  - `transcribe_vocals_with_whisper(paths: &AppPaths, vocals_wav: &Path, work_dir: &Path) -> Result<Vec<LyricsLine>, String>`
  - `resolve_lyrics_cascade(paths: &AppPaths, title: &str, channel: &str, duration_sec: Option<f64>, youtube_vtt: Option<&Path>, vocals_wav: &Path, work_dir: &Path) -> LyricsResolution` (`lines`, `source`, `candidates`)

- [ ] **Step 1: Write failing unit tests covering messy LRC, VTT tags, and duration matching (Review Focus #2)**

In `src-tauri/src/lyrics.rs` (`#[cfg(test)]`):
- `test_parse_lrc_multi_timestamp_sorts_chronologically`: `"[01:05.50][00:12.25]Refrão\n[00:30.00]Verso"` -> 3 sorted lines at `12.25`, `30.0`, `65.5`.
- `test_parse_vtt_strips_html_tags_and_deduplicates_consecutive`: parse YouTube auto-caption VTT with `<00:00:01.200><c>olá</c> mundo` and duplicate rolling lines -> clean plain text lines sorted by start time.
- `test_select_best_lrclib_candidate_rejects_over_5s_mismatch`: candidate A synced `duration = 240.0`, candidate B synced `duration = 195.0`, target `238.0` -> returns `Some(0)`; when all candidates are >5 s off -> returns `None`.
- `test_serialize_and_reparse_lrc_roundtrip`: verify timestamps & text round-trip within `0.02s`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml lyrics::`
Expected: FAIL.

- [ ] **Step 3: Implement `lyrics.rs`**

Send `User-Agent: Resenha-oke/0.1.0 (https://github.com/resenha-oke)` to `https://lrclib.net/api/search`. For `transcribe_vocals_with_whisper`: resample `vocals.wav` to 16 kHz mono WAV via `ffmpeg.exe`, invoke `whisper-cli.exe -m <ggml-base.bin> -f <16k.wav> -l auto -osrt -of <out_prefix>` with `CREATE_NO_WINDOW`, and parse the generated `.srt` with `parse_vtt_or_srt`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml lyrics::`
Expected: PASS.

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/src/lyrics.rs src-tauri/src/lib.rs
git commit -m "feat: implement synced lyrics cascade (LRCLIB, VTT/SRT parser, and local whisper-cli fallback)"
git push
```

---

### Task 5: Pure-Rust 2-Stem MDX-Net Vocal Separation (`separation.rs`)

**Files:**
- Create: `src-tauri/src/separation.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `AppPaths` (Task 2).
- Produces:
  - `MdxConfig` (`n_fft: usize = 6144`, `hop_length: usize = 1024`, `dim_f: usize = 3072`, `dim_t: usize = 256`, `compensate: f32 = 1.022`, `sample_rate: u32 = 44100`)
  - `SeparationControl` struct (atomic `cancel: Arc<AtomicBool>`, `pause: Arc<AtomicBool>`)
  - `SeparationError` enum (`Cancelled`, `ModelMissing`, `Failed(String)`)
  - `stft_chunk` / `istft_chunk` helpers (pure DSP, testable without model weights!)
  - `separate_vocals_with_engine<E: MdxChunkRunner>(input_wav: &Path, instrumental_out: &Path, vocals_out: &Path, cfg: &MdxConfig, control: &SeparationControl, on_progress: impl Fn(f32)) -> Result<(), SeparationError>`
  - `separate_vocals(paths: &AppPaths, input_wav: &Path, instrumental_out: &Path, vocals_out: &Path, use_directml: bool, control: &SeparationControl, on_progress: impl Fn(f32)) -> Result<bool, SeparationError>` (returns whether DirectML succeeded or fell back to CPU)

- [ ] **Step 1: Write failing unit tests for STFT/iSTFT reconstruction, edge lengths, and pause/cancel (Review Focus #3)**

In `src-tauri/src/separation.rs` (`#[cfg(test)]`):
- `test_stft_istft_identity_reconstructs_stereo_signal`: create a 1.5-second 44.1 kHz stereo sine wave (shorter than 1 full `dim_t=256` chunk, non-multiple of `hop_length=1024`), run through `separate_vocals_with_engine` with a mock identity `MdxChunkRunner` (`compensate = 1.0`), verify:
  - `instrumental.wav` matches input length exactly and RMS error < `1e-3`
  - `vocals.wav` has exact same sample length, all samples finite (zero NaN/inf), near silence (RMS < `1e-3`)
- `test_separation_handles_silence_without_nan`: all-zero stereo input -> all-zero finite outputs.
- `test_separation_honors_cancel_flag_between_chunks`: mock runner sets `control.cancel = true` on chunk 1 -> returns `Err(SeparationError::Cancelled)` and removes partial output files.
- `test_separation_honors_pause_and_resumes`: start with `pause = true`, unpause from another thread after 50 ms -> completes `Ok(())`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml separation::`
Expected: FAIL.

- [ ] **Step 3: Implement `separation.rs`**

Implement Hann-windowed STFT/iSTFT with `rustfft` (4 channels `[real_L, imag_L, real_R, imag_R]`, shape `[1, 4, 3072, 256]`, trim/pad Nyquist bin `3073 -> 3072 -> 3073`), chunk overlap-add with 50% overlap fade across `dim_t=256` chunks (`chunk_samples = (dim_t - 1) * hop_length`), scale predicted instrumental by `compensate`, clamp outputs to `[-1.0, 1.0]`, compute `vocals = input - instrumental`, and write stereo 16-bit 44.1 kHz WAV via `hound`. For real ONNX execution (`OrtMdxRunner`): try DirectML EP when `use_directml` is true; on any session-creation or first-inference error, log and seamlessly retry with CPU EP (`with_intra_threads` capped at `num_cpus - 1` so UI/audio stays responsive).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml separation::`
Expected: PASS.

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/src/separation.rs src-tauri/src/lib.rs
git commit -m "feat: implement pure-Rust MDX-Net 2-stem vocal separation with DirectML/CPU fallback"
git push
```

---

### Task 6: Persistent Local Library & Disk Cache (`library.rs`)

**Files:**
- Create: `src-tauri/src/library.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `AppPaths`, `SongMeta`, `SongMode`, `LyricsCandidate`, `LyricsSource` (Task 2).
- Produces:
  - `LibraryStore::load(paths: &AppPaths) -> Self`
  - `LibraryStore::list(&self) -> Vec<SongMeta>` (most recently played/added first)
  - `LibraryStore::get_valid_cache(&self, video_id: &str, mode: SongMode) -> Option<SongMeta>` (verifies required files exist on disk!)
  - `LibraryStore::upsert(&mut self, meta: SongMeta) -> Result<(), String>`
  - `LibraryStore::update_lyrics(&mut self, video_id: &str, lrc_text: &str, source: LyricsSource, offset_sec: f64) -> Result<SongMeta, String>`
  - `LibraryStore::delete_song(&mut self, video_id: &str) -> Result<(), String>`
  - `LibraryStore::clear_all(&mut self) -> Result<(), String>`
  - `LibraryStore::total_size_bytes(&self) -> u64`

- [ ] **Step 1: Write failing unit tests covering cache hit, missing-file recovery, lyrics update, and disk size (Review Focus #4)**

In `src-tauri/src/library.rs` (`#[cfg(test)]`):
- `test_upsert_and_reload_persists_song_meta`: upsert a `Converted` song with real dummy `instrumental.wav` and `vocals.wav`, reload `LibraryStore`, verify `get_valid_cache` returns `Some(meta)`.
- `test_missing_stem_file_invalidates_cache_hit`: delete `vocals.wav` from disk while `index.json` still lists the song -> `get_valid_cache(id, SongMode::Converted)` returns `None`.
- `test_karaoke_and_converted_modes_do_not_collide`: a song cached only as `AlreadyKaraoke` returns `None` for `get_valid_cache(id, SongMode::Converted)` and `Some` for `SongMode::AlreadyKaraoke`.
- `test_update_lyrics_persists_lrc_and_offset`: call `update_lyrics`, verify `lyrics.lrc` file content and `meta.lyrics_offset_sec` update.
- `test_delete_song_and_total_size`: verify byte count drops after `delete_song`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml library::`
Expected: FAIL.

- [ ] **Step 3: Implement `library.rs`**

Store per-song files under `paths.library_dir().join(format!("{}_{}", video_id, mode_suffix))` so a song can exist cleanly in either `AlreadyKaraoke` (`video.mp4`) or `Converted` (`instrumental.wav`, `vocals.wav`, optional `video.mp4`, `lyrics.lrc`) without colliding. Persist `index.json` atomically (`index.json.tmp` -> rename).

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml library::`
Expected: PASS.

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/src/library.rs src-tauri/src/lib.rs
git commit -m "feat: implement persistent local library cache with integrity validation"
git push
```

---

### Task 7: Dual-Stem Audio Engine & Windows WASAPI Microphone Mixer (`audio.rs`)

**Files:**
- Create: `src-tauri/src/audio.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `MicMode`, `AudioDeviceInfo`, `PlaybackSnapshot` (Task 2).
- Produces:
  - `mix_frame(inst_l: f32, inst_r: f32, voc_l: f32, voc_r: f32, mic_mono: f32, music_vol: f32, guide_vol: f32, mic_vol: f32, mic_muted: bool) -> (f32, f32)` (pure DSP helper with soft clipping)
  - `SimpleReverb` struct (`new(sample_rate: u32)`, `process(&mut self, sample: f32) -> f32`) — lightweight single-delay feedback comb (~90 ms, feedback 0.28, wet 0.22)
  - `list_audio_devices() -> (Vec<AudioDeviceInfo>, Vec<AudioDeviceInfo>)` (inputs, outputs via `cpal`)
  - `AudioEngine::new() -> Self`
  - `AudioEngine::load_stems(&self, instrumental: &Path, vocals: &Path) -> Result<f64, String>` (returns duration in sec)
  - `AudioEngine::play(&self)`, `pause(&self)`, `stop(&self)`, `seek(&self, sec: f64)`
  - `AudioEngine::set_volumes(&self, music: f32, guide_vocal: f32, mic: f32, mic_muted: bool, mic_reverb: bool)`
  - `AudioEngine::configure_mic(&self, mode: MicMode, input_device: Option<String>, output_device: Option<String>) -> Result<(), String>`
  - `AudioEngine::snapshot(&self) -> PlaybackSnapshot` (`is_playing`, `position_sec`, `duration_sec`, `finished`, `mic_active`)

- [ ] **Step 1: Write failing unit tests for dual-stem mixer math and reverb stability**

In `src-tauri/src/audio.rs` (`#[cfg(test)]`):
- `test_mix_frame_guide_vocal_zero_mutes_vocals`: `guide_vol = 0.0`, `voc = 0.8`, `inst = 0.5`, `music_vol = 1.0`, `mic_muted = true` -> output equals `(0.5, 0.5)`.
- `test_mix_frame_soft_clips_hot_sum`: summing `inst=0.9`, `voc=0.9`, `mic=0.9` stays strictly within `[-1.0, 1.0]` with no NaN.
- `test_simple_reverb_decays_without_exploding`: feed unit impulse followed by 44100 zeros -> peak stays bounded (`< 1.5`) and tail decays below `1e-2`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml audio::`
Expected: FAIL.

- [ ] **Step 3: Implement `audio.rs`**

Use `cpal` (WASAPI on Windows). Decode loaded 44.1 kHz stereo WAV stems into memory (`Arc<Vec<f32>>` — ~30 MB per 3-minute song, instantly seekable with zero disk I/O jitter). Output stream runs continuously when active, reading instrumental + vocals at shared atomic sample cursor + pulling live mono mic samples from a lock-free ring buffer (`std::sync::Mutex<VecDeque<f32>>` or `ringbuf` / fixed ring) when `MicMode::Notebook` is enabled, applying `SimpleReverb` when toggled on, and advancing the master playback clock. When `MicMode::Speaker` is active, drop the mic input stream completely so zero Windows mic indicator/capture runs.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml audio::`
Expected: PASS.

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/src/audio.rs src-tauri/src/lib.rs
git commit -m "feat: implement dual-stem Rust audio player and Windows WASAPI microphone mixer"
git push
```

---

### Task 8: Queue Scheduler, Background Pre-Conversion & Tauri IPC Wiring (`queue.rs`, `commands.rs`, `lib.rs`)

**Files:**
- Create: `src-tauri/src/queue.rs`
- Create: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `tools`, `youtube`, `lyrics`, `separation`, `library`, `audio`, `settings`, `paths`, `models` (Tasks 2–7).
- Produces:
  - `QueueManager` with deterministic scheduling logic testable via a mock `SongPreparer` trait:
    - `enqueue(&mut self, req: EnqueueRequest) -> QueueItem`
    - `play_now(&mut self, req: EnqueueRequest) -> QueueItem` (inserts at front, cancels lower-priority background job if needed)
    - `remove(&mut self, item_id: &str) -> bool`
    - `reorder(&mut self, from_idx: usize, to_idx: usize) -> bool`
    - `advance_next(&mut self) -> Option<QueueItem>`
    - `set_mic_active(&mut self, active: bool)` (pauses background pre-conversion of item index ≥ 1 while allowing an actively requested item 0 or cleanly pausing per spec; resumes when `active == false`)
  - Tauri commands exposed to React in `commands.rs`:
    - `get_bootstrap_state`, `install_tools`, `update_yt_dlp_cmd`
    - `search_youtube`, `enqueue_song`, `play_song_now`, `remove_queue_item`, `reorder_queue`, `skip_next`
    - `player_play`, `player_pause`, `player_seek`, `player_set_volumes`, `get_playback_snapshot`
    - `get_song_lyrics`, `set_lyrics_offset`, `apply_lrclib_candidate`, `regenerate_lyrics_whisper`
    - `list_library`, `delete_library_song`, `clear_library_cache`, `get_library_size`
    - `get_settings`, `save_settings_cmd`, `list_audio_devices_cmd`, `set_mic_mode_cmd`
  - Tauri events emitted to React: `tools-progress`, `queue-updated`, `playback-tick`.

- [ ] **Step 1: Write failing unit tests for queue ordering, preemption, and mic-active pause (Review Focus #5)**

In `src-tauri/src/queue.rs` (`#[cfg(test)]`):
- `test_enqueue_and_reorder_preserves_playing_head`: enqueue 3 items, reorder items 1 and 2, verify order.
- `test_play_now_preempts_background_job`: while item 2 is preparing in background, call `play_now` with a new item -> previous background job's cancel flag is set to `true` and new item becomes active head.
- `test_mic_active_pauses_background_preconversion_and_resumes`: enqueue item 0 (Ready) and item 1 (Preparing), call `set_mic_active(true)` -> item 1's pause flag becomes `true` and status reflects `PausedForMic`; call `set_mic_active(false)` -> pause flag resets to `false`.
- `test_remove_preparing_item_triggers_cancel`: removing an item whose status is `Converting` flips its cancel flag and removes it from the list.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml queue::`
Expected: FAIL.

- [ ] **Step 3: Implement `queue.rs`, `commands.rs`, and wire `lib.rs`**

Background Tokio worker watches queue state: prepares item 0 first (if not `Ready`), then automatically pre-converts item 1 in background (unless `mic_active == true`, in which case it pauses `SeparationControl`). When item 0 finishes preparing and is selected, emits `queue-updated`; a 50 ms ticker emits `playback-tick` when playing so React updates lyrics smoothly and corrects muted `<video>` drift when `> 80 ms`.

- [ ] **Step 4: Run all Rust tests and `cargo check`**

Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: PASS (all unit tests across `settings`, `tools`, `youtube`, `lyrics`, `separation`, `library`, `audio`, `queue`).

- [ ] **Step 5: Commit and push**

```powershell
git add src-tauri/
git commit -m "feat: implement queue scheduler with mic-safe pre-conversion and Tauri IPC commands"
git push
```

---

### Task 9: React Foundation, LRC Helper, First-Run Setup & YouTube Search UI

**Files:**
- Create: `src/types.ts`
- Create: `src/api.ts`
- Create: `src/lib/lrc.ts`
- Create: `src/lib/lrc.test.ts`
- Create: `src/hooks/useKaraokeState.ts`
- Create: `src/components/SetupScreen.tsx`
- Create: `src/components/SearchBar.tsx`
- Create: `src/components/SearchResultsModal.tsx`

**Interfaces:**
- Consumes: Tauri commands & events from Task 8 (`api.ts` wraps `invoke`, `listen`, and `convertFileSrc`).
- Produces:
  - `findActiveLyricIndex(lines: LyricsLine[], currentTimeSec: number, offsetSec: number): number`
  - `formatTime(sec: number): string`
  - `useKaraokeState()` hook providing reactive `bootstrap`, `queue`, `library`, `playback`, `settings`, `toast`, and typed action callbacks
  - `SetupScreen` showing per-tool download progress bars + **"Continuar no modo Já é karaokê"** button unlocked as soon as `yt-dlp` + `ffmpeg` finish
  - `SearchBar` + `SearchResultsModal` with auto-suggested **"Já é karaokê"** checkbox per result and **"Tocar agora"** / **"+ Fila"** buttons.

- [ ] **Step 1: Write failing Vitest tests for `src/lib/lrc.ts` (Review Focus #2 frontend side)**

In `src/lib/lrc.test.ts`:
- `finds active line index with positive and negative offset`: lines at `10s`, `20s`, `30s`; at `19.6s` with `offsetSec = +0.5` -> index `1`; with `offsetSec = -0.5` -> index `0`; before first line -> `-1`.
- `handles empty lyrics array safely`: returns `-1`.
- `formats negative, zero, and multi-minute durations`: `formatTime(0) === "00:00"`, `formatTime(84.9) === "01:24"`, `formatTime(-3) === "00:00"`.

- [ ] **Step 2: Run Vitest to verify it fails**

Run: `npx vitest run src/lib/lrc.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `types.ts`, `api.ts`, `lib/lrc.ts`, `hooks/useKaraokeState.ts`, `SetupScreen.tsx`, `SearchBar.tsx`, and `SearchResultsModal.tsx`**

Clean dark karaoke-stage aesthetic (high contrast, legible from across the room, zero clutter), PT-BR copy throughout.

- [ ] **Step 4: Run Vitest and TypeScript check**

Run: `npx vitest run` and `npx tsc --noEmit`
Expected: PASS (0 errors).

- [ ] **Step 5: Commit and push**

```powershell
git add src/
git commit -m "feat: add React IPC layer, LRC sync helper, setup screen, and YouTube search UI"
git push
```

---

### Task 10: Karaoke Stage Player, Queue/Library Sidebar & Settings Modal

**Files:**
- Create: `src/components/KaraokeStage.tsx`
- Create: `src/components/Sidebar.tsx`
- Create: `src/components/SettingsModal.tsx`
- Modify: `src/App.tsx`, `src/index.css`

**Interfaces:**
- Consumes: `useKaraokeState`, `findActiveLyricIndex`, `formatTime`, `api.ts` (Task 9).
- Produces: Complete end-to-end desktop application UI:
  - **`KaraokeStage`**:
    - Path A (`AlreadyKaraoke`): renders `<video>` directly via Tauri `convertFileSrc` with standard transport + volume + fullscreen.
    - Path B (`Converted`): renders synced lyrics (previous dimmed, current large highlighted, next dimmed) over either dimmed muted `<video>` (drifting > 80 ms corrected against Rust master clock) or clean blurred thumbnail backdrop (1-click toggle).
    - Quick controls: `[Vídeo / Fundo limpo]`, `[Letra -0.5s | +0.5s]`, `[Trocar letra / Gerar com IA]` popover (shows LRCLIB candidates + **"Gerar com IA local (Whisper)"** button), `[Tela cheia (F11)]`.
    - Bottom mixer bar: Play/Pause, Skip Next, seekable progress bar, sliders for **Música**, **Voz guia (0–100%)**, and **Mic** (shown/enabled when `MicMode::Notebook` is active, plus quick Mute).
  - **`Sidebar`**:
    - **Fila**: live stage badges (*Pronto*, *Baixando*, *Removendo voz XX%*, *Buscando letra*, *Pausado — mic ativo*, *Já é karaokê*), move up/down, cancel/remove.
    - **Biblioteca**: saved local songs, search filter, click to enqueue/play immediately, delete icon.
  - **`SettingsModal`**:
    - Mic mode toggle: **Microfone na caixinha / Sem mic** vs **Microfone no notebook** + Windows input/output device dropdowns + light Reverb toggle + prominent **Bluetooth latency warning banner**.
    - Conversion options: toggle **Usar aceleração DirectML (GPU integrada)**, toggle **Baixar vídeo para fundo em músicas convertidas**.
    - YouTube maintenance: **Importar `cookies.txt` (opcional)** file picker + 1-click **"Atualizar YouTube (`yt-dlp`)"** button.
    - Local storage: displays library disk usage in MB/GB + **"Limpar cache"** button.
  - **`App.tsx`**: wires top bar (`Resenha-okê`, `SearchBar`, quick Mic mode pill, Settings button), `KaraokeStage` + `Sidebar`, `SetupScreen` gate, `F11` fullscreen shortcut, and error toast notifications.

- [ ] **Step 1: Implement `KaraokeStage.tsx`, `Sidebar.tsx`, `SettingsModal.tsx`, and `App.tsx`**

Match the exact screen sketch and every interaction from Sections 5.4 and 5.5 of the spec.

- [ ] **Step 2: Verify TypeScript, Vitest, and Vite production build**

Run: `npx tsc --noEmit` then `npx vitest run` then `npm run build`
Expected: PASS with zero TypeScript, test, or bundle errors.

- [ ] **Step 3: Commit and push**

```powershell
git add src/
git commit -m "feat: implement karaoke stage player, queue/library sidebar, and dual-mic settings modal"
git push
```

---

### Task 11: GitHub Actions Windows Release Workflow, Local NSIS `.exe` Build & Verification

**Files:**
- Create: `.github/workflows/release.yml`
- Modify: `README.md`

**Interfaces:**
- Produces:
  - `.github/workflows/release.yml` running on `windows-latest` on `push: tags: ['v*']` and `workflow_dispatch`, installing Node + Rust, running `cargo test` & `npx vitest run`, running `tauri-apps/tauri-action` to build the NSIS `.exe` installer, and uploading `Resenha-oke_*_x64-setup.exe` to **GitHub Releases**.
  - Verified local NSIS `.exe` installer under `src-tauri/target/release/bundle/nsis/`.
  - Complete `README.md` explaining how to run locally, how to build `.exe`, how the first-run download works, and how to trigger a GitHub Release.

- [ ] **Step 1: Create `.github/workflows/release.yml` and finalize `README.md`**

Ensure workflow sets `permissions: contents: write`, runs tests before building, caches Cargo + npm, and attaches the NSIS `.exe` (and any required `onnxruntime.dll` / DirectML companion DLLs via `tauri.conf.json` resources if not statically linked) to the GitHub Release.

- [ ] **Step 2: Run full test suite and local Windows NSIS `.exe` build**

Run:
```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npx vitest run
npm run tauri build
```
Expected: All Rust & Vitest tests pass; NSIS `.exe` installer generated in `src-tauri/target/release/bundle/nsis/`.

- [ ] **Step 3: Commit, push `main`, and tag `v0.1.0` to trigger GitHub Release `.exe`**

```powershell
git add .github/workflows/release.yml README.md
git commit -m "ci: add Windows NSIS release workflow and complete documentation"
git push origin main
git tag v0.1.0
git push origin v0.1.0
```
Expected: `main` and `v0.1.0` pushed to public GitHub repo `resenha-oke`; GitHub Actions builds and publishes the `.exe` installer under Releases.
