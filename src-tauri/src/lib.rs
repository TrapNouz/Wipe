mod system;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .expect("tauri.conf.json defines the main window");
            let backdrop = system::apply_backdrop(&window);
            app.manage(system::Backdrop(backdrop));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![system::system_info])
        .run(tauri::generate_context!())
        .expect("error while running Wipe");
}
