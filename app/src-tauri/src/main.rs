// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod dto;
mod platform;
mod settings;

use std::process::ExitCode;

use inkveil_core::branding;
use tauri::{Manager, RunEvent};

fn main() -> ExitCode {
    let app = tauri::Builder::default()
        // Native open/save dialogs, called only from Rust commands. The
        // webview is granted no dialog permissions of its own.
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::EditState::default())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::pick_file,
            commands::pick_save,
            commands::reveal_in_folder,
            commands::file_info,
            commands::veil_file,
            commands::generate_key_file,
            commands::key_info,
            commands::recipients_info,
            commands::save_recipients_file,
            commands::seal_file,
            commands::unseal_file,
            commands::view_file,
            commands::edit_start,
            commands::edit_status,
            commands::edit_finish,
            commands::edit_discard,
            commands::settings_get,
            commands::settings_set,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(err) => {
            eprintln!("{}: failed to start: {err}", branding::APP_NAME);
            return ExitCode::FAILURE;
        }
    };
    app.run(|handle, event| {
        // On quit, wipe any temporary copy still open for editing.
        if let RunEvent::Exit = event {
            let state = handle.state::<commands::EditState>();
            let active = state.0.lock().ok().and_then(|mut g| g.take());
            drop(active);
        }
    });
    ExitCode::SUCCESS
}
