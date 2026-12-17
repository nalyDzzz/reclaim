mod cleaner;
mod crash_log;
mod debloat;
mod dism;
mod error;
mod launch;
mod paths;
mod pool;
mod programs;
mod remembered;
mod startup;
mod storage;
mod system;

use tauri::Manager;
use tauri::window::{Effect, EffectsBuilder};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    // Where Tauri keeps the app's local data. Set up first, so it also
    // covers the elevated helper.
    crash_log::install(paths::known().local_app_data.join(&context.config().identifier));
    if launch::run_leftover_helper() {
        return;
    }
    launch::wait_for_replaced_instance();
    tauri::Builder::default()
        // First, so a second copy hands off before the others start up.
        .plugin(tauri_plugin_single_instance::init(launch::on_second_instance))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(storage::ScanState::default())
        .manage(programs::icon::IconCache::default())
        .manage(launch::PendingScan::from_command_line())
        .setup(|app| {
            if let Ok(dir) = app.path().app_local_data_dir() {
                remembered::init(&dir);
            }
            if system::is_elevated() {
                launch::admit_unelevated_launches(app.handle());
            }
            if let Some(window) = app.get_webview_window("main")
                && system::supports_mica()
            {
                let _ = window.set_effects(EffectsBuilder::new().effect(Effect::MicaDark).build());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system::system_info,
            system::list_drives,
            system::relaunch_as_admin,
            system::reveal_path,
            system::open_path,
            launch::take_pending_scan,
            programs::list_programs,
            programs::program_exists,
            programs::measure_programs,
            programs::icon::program_icon,
            programs::uninstall::run_uninstaller,
            programs::uninstall::can_uninstall_silently,
            programs::leftovers::scan_leftovers,
            programs::leftovers::remove_leftovers,
            programs::leftovers::release_from_shell,
            programs::leftovers::registry_backup_dir,
            storage::start_scan,
            storage::cancel_scan,
            storage::scan_node,
            storage::scan_treemap,
            storage::scan_largest_files,
            storage::scan_file_types,
            storage::delete_scan_item,
            cleaner::cleanup_targets,
            cleaner::analyze_cleanup,
            cleaner::run_cleanup,
            cleaner::undo_cleanup,
            debloat::apps::list_appx,
            debloat::apps::remove_appx,
            debloat::apps::appx_logo,
            debloat::tweaks::list_tweaks,
            debloat::tweaks::set_tweak,
            debloat::tweaks::restart_explorer,
            debloat::features::list_features,
            debloat::features::set_feature,
            debloat::onedrive::onedrive_status,
            debloat::new_accounts::new_account_tweaks,
            debloat::new_accounts::set_new_account_tweaks,
            debloat::drift::check_drift,
            debloat::drift::forget_drift,
            debloat::presets::list_presets,
            debloat::setup::export_setup,
            debloat::setup::read_setup,
            system::create_restore_point,
            startup::list_startup,
            startup::set_startup_item,
            startup::file_icon,
        ])
        .run(context)
        .expect("error while running Reclaim");
}
