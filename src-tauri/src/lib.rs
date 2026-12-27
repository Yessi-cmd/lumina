mod asset_proxy;
mod clients;
mod commands;
mod config;
mod error;
mod logging;
mod services;
mod state;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::record_panics();

    tauri::Builder::default()
        .plugin(logging::plugin())
        .register_asynchronous_uri_scheme_protocol(asset_proxy::SCHEME, asset_proxy::handle)
        // The champ-select overlays live on hidden, so closing the main window alone
        // would leave the process running in the background.
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .setup(|app| {
            let version = env!("CARGO_PKG_VERSION");
            log::info!("Lumina {version} starting on {}", std::env::consts::OS);
            app.manage(state::AppState::new(app.handle().clone()));
            services::lcu_connection::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::lcu_snapshot,
            commands::relaunch_as_admin,
            commands::lookup_summoner,
            commands::summoner_by_puuid,
            commands::match_history,
            commands::game_data,
            commands::ongoing_roster,
            commands::player_profile,
            commands::roster_insights,
            commands::settings,
            commands::save_settings,
            commands::auto_accept_state,
            commands::cancel_auto_accept,
            commands::log_dir,
            commands::open_log_dir,
            commands::log_frontend,
            commands::game_detail,
            commands::champion_tier_list,
            commands::personal_recommendations,
            commands::champion_build,
            commands::apply_build,
            commands::champion_matchups,
            commands::game_builds,
            commands::draft_state,
            commands::ranked_champions,
            commands::career,
            commands::growth_report,
            commands::growth_changes,
            commands::growth_goal,
            commands::rank_history,
            commands::chat_status,
            commands::set_chat_availability,
            commands::set_chat_status_message,
            commands::champion_skins,
            commands::profile_background,
            commands::set_profile_background,
            commands::restart_client,
            commands::restart_game,
            commands::teammates,
            commands::tilt_state,
            commands::dismiss_tilt,
            commands::push_test,
            commands::check_update,
            commands::open_release,
            commands::install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
