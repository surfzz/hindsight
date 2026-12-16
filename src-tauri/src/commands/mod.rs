mod editor;
mod library;
mod looks;
mod recording;
mod system;

use tauri::ipc::Invoke;
use tauri::Wry;

pub type CommandResult<T> = Result<T, String>;

pub fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(text)?
        .map_err(|e| format!("{e:#}"))
}

pub fn handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        recording::get_status,
        recording::get_live,
        recording::save_replay,
        recording::start_recording,
        recording::stop_recording,
        recording::toggle_pause,
        recording::set_mic_muted,
        recording::set_background_capture,
        recording::retry_capture,
        recording::list_sources,
        recording::list_devices,
        recording::list_encoders,
        recording::picture_preview,
        recording::suspend_hotkeys,
        recording::listen_for_hotkey,
        recording::hotkey_problems,
        recording::skipped_hotkey,
        library::list_clips,
        library::get_clip,
        library::rename_clip,
        library::set_clip_game,
        library::set_favorite,
        library::set_trim,
        library::delete_clips,
        library::undo_delete,
        library::import_files,
        library::trim_clip,
        library::replace_plan,
        library::replace_clip,
        library::reveal_clip,
        library::drag_clips,
        library::read_text,
        library::shrink_clips,
        library::shrink_info,
        library::list_collections,
        library::create_collection,
        library::rename_collection,
        library::delete_collection,
        library::set_in_collection,
        library::library_stats,
        library::storage_info,
        library::run_cleanup,
        library::rescan_library,
        library::clear_cache,
        editor::list_projects,
        editor::get_project,
        editor::create_project,
        editor::save_project,
        editor::rename_project,
        editor::delete_project,
        editor::prepare_media,
        editor::register_picture,
        editor::estimate_export,
        editor::start_export,
        looks::lut_list,
        looks::lut_import,
        looks::lut_rename,
        looks::lut_remove,
        looks::lut_table,
        editor::list_exports,
        editor::cancel_export,
        editor::dismiss_export,
        system::get_settings,
        system::update_settings,
        system::app_info,
        system::startup_state,
        system::now_playing_preview,
        system::input_overlay_watch,
        system::input_overlay_theme,
        system::play_clip_sound,
        system::simulate_capture_fault,
        system::list_audio_apps,
        system::perf_sample,
        system::perf_stop,
        system::open_path,
        system::reveal_path,
        system::ui_ready,
        system::quit_app,
    ]
}
