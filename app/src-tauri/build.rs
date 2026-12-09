// Declare the app's IPC commands so each must be granted in a capability
// (capabilities/default.json). Unlisted commands are refused.
const COMMANDS: &[&str] = &[
    "app_info",
    "pick_file",
    "pick_save",
    "reveal_in_folder",
    "file_info",
    "veil_file",
    "generate_key_file",
    "key_info",
    "recipients_info",
    "save_recipients_file",
    "seal_file",
    "unseal_file",
    "view_file",
    "edit_start",
    "edit_status",
    "edit_finish",
    "edit_discard",
    "settings_get",
    "settings_set",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(e) = tauri_build::try_build(attributes) {
        eprintln!("tauri build script failed: {e:#}");
        std::process::exit(1);
    }
}
