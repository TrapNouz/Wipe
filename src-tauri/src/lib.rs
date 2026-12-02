mod apps;
mod commands;
mod paths;
mod system;
mod time;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .manage(apps::state::AppsState::default())
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .expect("tauri.conf.json defines the main window");
            let backdrop = system::apply_backdrop(&window);
            app.manage(system::Backdrop(backdrop));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system::system_info,
            commands::apps::list_apps,
            commands::apps::app_icon,
            commands::apps::measure_sizes,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Wipe");
}
