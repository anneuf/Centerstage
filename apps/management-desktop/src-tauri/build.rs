// Tauri build script (M3.1). Generates the ACL manifest for the app's own commands: every
// command gets an `allow-<command>` permission that must be granted explicitly in
// `capabilities/main.json`; a command not listed here cannot be granted at all.
include!("src/command_names.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/command_names.rs");
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(e) = tauri_build::try_build(attributes) {
        // A build script reports failures by panicking (cargo prints the message).
        panic!("tauri build script failed: {e:#}");
    }
}
