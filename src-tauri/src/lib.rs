mod appdata;
mod apps;
mod clean;
mod commands;
mod paths;
mod scan;
mod settings;
mod system;
mod time;
mod uninstall;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        // Updates are installed only when their signature matches the public key in
        // tauri.conf.json; the plugin refuses anything unsigned or signed by another key.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(apps::state::AppsState::default())
        .manage(settings::SettingsState::load())
        .manage(uninstall::UninstallControl::default())
        .manage(scan::ScanState::default())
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
            commands::uninstall::uninstall_app,
            commands::uninstall::uninstall_stop_waiting,
            commands::uninstall::app_running,
            commands::uninstall::close_app,
            commands::uninstall::uninstall_recheck,
            commands::uninstall::remove_leftover_entry,
            commands::scan::scan_leftovers,
            commands::scan::scan_by_name,
            commands::scan::clean_leftovers,
            commands::scan::reveal_leftover,
            commands::history::history_list,
            commands::history::history_undo,
            commands::history::history_reveal,
            commands::history::history_size,
            commands::history::history_delete,
            commands::history::history_discard_backup,
            commands::history::history_clear,
            commands::settings::get_settings,
            commands::settings::set_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Wipe");
}
