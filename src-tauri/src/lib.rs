pub mod audio;
pub mod library;
pub mod lyrics;
pub mod models;
pub mod paths;
pub mod separation;
pub mod settings;
pub mod tools;
pub mod youtube;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Resenha-okê");
}
