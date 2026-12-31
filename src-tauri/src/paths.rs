use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_windows() -> Result<Self, String> {
        let base = dirs::data_local_dir()
            .ok_or_else(|| "Não foi possível localizar %LOCALAPPDATA%.".to_string())?;
        Ok(Self::from_root(base.join("resenha-oke")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn tools_dir(&self) -> PathBuf {
        self.root.join("tools")
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn library_dir(&self) -> PathBuf {
        self.root.join("library")
    }

    pub fn temp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn yt_dlp_path(&self) -> PathBuf {
        self.tools_dir().join("yt-dlp.exe")
    }

    pub fn ffmpeg_path(&self) -> PathBuf {
        self.tools_dir().join("ffmpeg.exe")
    }

    pub fn whisper_cli_path(&self) -> PathBuf {
        self.tools_dir().join("whisper-cli.exe")
    }

    pub fn onnxruntime_dll_path(&self) -> PathBuf {
        self.tools_dir().join("onnxruntime.dll")
    }

    pub fn mdx_model_path(&self) -> PathBuf {
        self.models_dir().join("UVR-MDX-NET-Inst_HQ_3.onnx")
    }

    pub fn whisper_model_path(&self) -> PathBuf {
        self.models_dir().join("ggml-base.bin")
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        for dir in [
            self.root.clone(),
            self.tools_dir(),
            self.models_dir(),
            self.library_dir(),
            self.temp_dir(),
        ] {
            fs::create_dir_all(&dir)
                .map_err(|e| format!("Falha ao criar pasta {:?}: {}", dir, e))?;
        }
        Ok(())
    }
}
