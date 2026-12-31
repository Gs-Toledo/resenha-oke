use std::fs;

use crate::models::AppSettings;
use crate::paths::AppPaths;

pub fn load_settings(paths: &AppPaths) -> AppSettings {
    let file = paths.settings_file();
    let Ok(raw) = fs::read_to_string(&file) else {
        return AppSettings::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_settings(paths: &AppPaths, settings: &AppSettings) -> Result<(), String> {
    paths.ensure_dirs()?;
    let target = paths.settings_file();
    let tmp = target.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Falha ao serializar configurações: {}", e))?;
    fs::write(&tmp, serialized)
        .map_err(|e| format!("Falha ao gravar arquivo temporário de configurações: {}", e))?;
    fs::rename(&tmp, &target)
        .map_err(|e| format!("Falha ao salvar configurações em {:?}: {}", target, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MicMode;
    use tempfile::tempdir;

    #[test]
    fn test_settings_default_and_roundtrip() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let initial = load_settings(&paths);
        assert_eq!(initial.mic_mode, MicMode::Speaker);
        assert!(initial.download_video_for_converted);
        assert!(initial.use_directml);

        let mut updated = initial;
        updated.mic_mode = MicMode::Notebook;
        updated.mic_volume = 0.65;
        updated.mic_reverb = true;
        updated.cookies_file = Some("C:\\temp\\cookies.txt".into());

        save_settings(&paths, &updated).unwrap();
        let reloaded = load_settings(&paths);
        assert_eq!(reloaded, updated);
    }

    #[test]
    fn test_settings_corrupt_json_falls_back_to_default() {
        let dir = tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        fs::write(paths.settings_file(), "{ broken json").unwrap();

        let loaded = load_settings(&paths);
        assert_eq!(loaded, AppSettings::default());
    }
}
