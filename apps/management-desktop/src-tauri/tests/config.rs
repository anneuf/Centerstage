//! Security baseline of the shell configuration (SECURITY.md), checked on the files:
//! tauri.conf.json, capabilities/, Cargo.toml, package.json, the invoke handler list.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use cs_desktop::COMMANDS;
use serde_json::Value;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn conf() -> Value {
    json(&crate_dir().join("tauri.conf.json"))
}

/// `allow-<command in kebab-case>`, as tauri-build generates it.
fn permission(cmd: &str) -> String {
    format!("allow-{}", cmd.replace('_', "-"))
}

/// A CSP object → directive → sources.
fn directives(csp: &Value) -> Vec<(String, Vec<String>)> {
    csp.as_object()
        .expect("CSP as an object")
        .iter()
        .map(|(k, v)| {
            let sources = v
                .as_str()
                .expect("directive string")
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            (k.clone(), sources)
        })
        .collect()
}

fn sources<'a>(d: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    d.iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_slice())
        .unwrap_or_else(|| panic!("CSP directive {name} missing"))
}

#[test]
fn global_tauri_is_off_and_only_the_main_window_is_configured() {
    let c = conf();
    assert_eq!(c["app"]["withGlobalTauri"], false);
    assert_eq!(c["identifier"], "de.centerstage.desktop");
    let windows = c["app"]["windows"].as_array().expect("windows");
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["label"], "main");
    assert_eq!(windows[0]["title"], "Centerstage");
    // Created in code with the navigation lock (lib.rs).
    assert_eq!(windows[0]["create"], false);
    assert!(windows[0].get("url").is_none(), "only the bundled UI");
    // The teleprompter window (M3.7c) is not in the config: `open_teleprompter_window` creates
    // it in code with the same hardening (lib.rs `hardened`).
    assert!(
        c.get("plugins")
            .is_none_or(|p| p.as_object().is_none_or(|o| o.is_empty()))
    );
}

#[test]
fn security_settings_are_strict() {
    let s = &conf()["app"]["security"];
    assert_eq!(s["freezePrototype"], true);
    assert_eq!(s["dangerousDisableAssetCspModification"], false);
    assert_eq!(s["assetProtocol"]["enable"], false);
    assert!(s.get("dangerousRemoteDomainIpcAccess").is_none());
    assert!(s.get("pattern").is_none(), "default brownfield pattern");
    assert_eq!(
        s["capabilities"],
        serde_json::json!(["main", "teleprompter"])
    );
}

#[test]
fn production_csp_allows_only_the_app_itself_and_its_ipc() {
    let d = directives(&conf()["app"]["security"]["csp"]);
    assert_eq!(sources(&d, "default-src"), ["'self'"]);
    assert_eq!(sources(&d, "script-src"), ["'self'"]);
    assert_eq!(sources(&d, "style-src"), ["'self'"]);
    // 'self': pdf.js data files (standard fonts, cMaps) fetched from the app (M3.5b).
    assert_eq!(
        sources(&d, "connect-src"),
        ["'self'", "ipc:", "http://ipc.localhost"]
    );
    // The pdf.js worker, served by the app itself (M3.5b).
    assert_eq!(sources(&d, "worker-src"), ["'self'"]);
    for none in ["object-src", "base-uri", "form-action", "frame-src"] {
        assert_eq!(sources(&d, none), ["'none'"], "{none}");
    }
    for (name, srcs) in &d {
        for src in srcs {
            assert!(
                !src.contains("unsafe") && src != "*" && src != "data:" && src != "blob:",
                "{name}: {src} is not allowed"
            );
            let remote = src.starts_with("http") || src.starts_with("ws");
            assert!(
                !remote || src == "http://ipc.localhost",
                "{name}: remote origin {src}"
            );
        }
    }
}

#[test]
fn dev_csp_adds_only_the_local_dev_server() {
    let c = conf();
    assert_eq!(c["build"]["devUrl"], "http://localhost:1420");
    let d = directives(&c["app"]["security"]["devCsp"]);
    assert_eq!(sources(&d, "default-src"), ["'self'"]);
    assert_eq!(
        sources(&d, "script-src"),
        ["'self'"],
        "no unsafe-eval even in dev"
    );
    assert_eq!(
        sources(&d, "connect-src"),
        [
            "'self'",
            "ipc:",
            "http://ipc.localhost",
            "ws://localhost:1420"
        ]
    );
    assert_eq!(sources(&d, "worker-src"), ["'self'"]);
    for (name, srcs) in &d {
        for src in srcs {
            assert_ne!(src, "'unsafe-eval'", "{name}");
            let remote = src.starts_with("http") || src.starts_with("ws");
            assert!(
                !remote || src == "http://ipc.localhost" || src == "ws://localhost:1420",
                "{name}: {src}"
            );
        }
    }
    // The Vite dev server listens on exactly that port.
    let vite = read(&crate_dir().join("../vite.config.ts"));
    assert!(vite.contains("port: 1420") && vite.contains("strictPort: true"));
}

/// Commands only the teleprompter window needs (M3.7c; the personal layer M3.9b): not granted
/// to the main window.
const TELEPROMPTER_ONLY: &[&str] = &[
    "teleprompter_apply",
    "teleprompter_snapshot",
    "teleprompter_asset_bytes",
    "teleprompter_check",
    "teleprompter_reload",
    "teleprompter_close",
    "teleprompter_fullscreen",
    "teleprompter_personal_layer",
];

/// What the teleprompter window may call: its own commands, opening a show (also from its
/// idle and recovery screens), its state, the band's show list and the personal layer of a
/// show opened as a member (M3.9b; opening "as" a member is the main window's).
const TELEPROMPTER_GRANTS: &[&str] = &[
    "show_list",
    "teleprompter_state",
    "teleprompter_open",
    "teleprompter_apply",
    "teleprompter_snapshot",
    "teleprompter_asset_bytes",
    "teleprompter_check",
    "teleprompter_reload",
    "teleprompter_close",
    "teleprompter_fullscreen",
    "teleprompter_personal_layer",
];

/// A capability file: its windows and its plain permission identifiers.
fn capability(name: &str) -> (Value, BTreeSet<String>) {
    let cap = json(
        &crate_dir()
            .join("capabilities")
            .join(format!("{name}.json")),
    );
    assert_eq!(cap["identifier"], name);
    assert_eq!(cap["local"], true);
    assert!(cap.get("webviews").is_none());
    assert!(cap.get("remote").is_none(), "no remote URLs");
    assert!(cap.get("platforms").is_none(), "same on every platform");
    let granted: BTreeSet<String> = cap["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("plain permission identifier").to_owned())
        .collect();
    assert!(
        granted.iter().all(|p| !p.contains(':')),
        "{name}: no core or plugin permission"
    );
    (cap, granted)
}

#[test]
fn each_window_has_its_own_capability_with_exactly_its_commands() {
    let dir = crate_dir().join("capabilities");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("capabilities dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(
        files,
        ["main.json", "teleprompter.json"],
        "no other capability files"
    );

    // Main window: every command except the ones only the teleprompter window needs.
    let (main, granted) = capability("main");
    assert_eq!(main["windows"], serde_json::json!(["main"]));
    let expected: BTreeSet<String> = COMMANDS
        .iter()
        .filter(|c| !TELEPROMPTER_ONLY.contains(c))
        .map(|c| permission(c))
        .collect();
    assert_eq!(granted, expected);

    // Teleprompter window: exactly its list (no editing, no import, no file dialogs, no
    // library asset bytes).
    let (tp, granted) = capability("teleprompter");
    assert_eq!(tp["windows"], serde_json::json!(["teleprompter"]));
    let expected: BTreeSet<String> = TELEPROMPTER_GRANTS.iter().map(|c| permission(c)).collect();
    assert_eq!(granted, expected);

    // Every command is granted somewhere; nothing is granted that is not a command.
    let mut all: BTreeSet<String> = capability("main").1;
    all.extend(capability("teleprompter").1);
    let commands: BTreeSet<String> = COMMANDS.iter().map(|c| permission(c)).collect();
    assert_eq!(all, commands);
}

#[test]
fn the_invoke_handler_registers_exactly_the_listed_commands() {
    let lib = read(&crate_dir().join("src/lib.rs"));
    let start = lib.find("generate_handler![").expect("handler") + "generate_handler![".len();
    let end = start + lib[start..].find(']').expect("end");
    let registered: BTreeSet<&str> = lib[start..end]
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_start_matches("commands::"))
        .collect();
    let listed: BTreeSet<&str> = COMMANDS.iter().copied().collect();
    assert_eq!(registered, listed);
    // Every command is a `#[tauri::command]` in commands.rs.
    let commands = read(&crate_dir().join("src/commands.rs"));
    for cmd in COMMANDS {
        assert!(
            commands.contains(&format!("#[tauri::command]\npub async fn {cmd}")),
            "{cmd} is not an async #[tauri::command] in commands.rs"
        );
    }
}

#[test]
fn every_window_gets_the_same_hardening() {
    let lib = read(&crate_dir().join("src/lib.rs"));
    // The main window (from the config) and the teleprompter window (M3.7c, in code) are both
    // built through `hardened` (navigation lock, no new windows, no downloads, script CSP).
    assert!(lib.contains("hardened(WebviewWindowBuilder::from_config("));
    assert!(lib.contains("hardened(WebviewWindowBuilder::new("));
    assert_eq!(
        lib.matches("WebviewWindowBuilder::").count(),
        2,
        "no other window is built"
    );
    let start = lib.find("pub fn hardened<").expect("hardened");
    let body = &lib[start..start + lib[start..].find("\n}\n").expect("end")];
    for hook in [
        ".on_navigation(|url| is_app_url(url, cfg!(dev)))",
        ".on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)",
        ".on_download(|_, _| false)",
        "add_script_csp(",
    ] {
        assert!(body.contains(hook), "{hook}");
    }
}

#[test]
fn no_tauri_plugins_or_broad_features_are_dependencies() {
    // Manifest without comments.
    let cargo: String = read(&crate_dir().join("Cargo.toml"))
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!cargo.contains("tauri-plugin"), "no Tauri plugins");
    for feature in [
        "protocol-asset",
        "devtools",
        "dynamic-acl",
        "macos-private-api",
        "webview-data-url",
        "unstable",
    ] {
        assert!(!cargo.contains(&format!("\"{feature}\"")), "{feature}");
    }
    let pkg = json(&crate_dir().join("../package.json"));
    for section in ["dependencies", "devDependencies"] {
        if let Some(deps) = pkg[section].as_object() {
            for name in deps.keys() {
                assert!(!name.starts_with("@tauri-apps/plugin-"), "{name}");
            }
        }
    }
}

#[test]
fn debug_hooks_are_compiled_out_of_release_builds() {
    let lib = read(&crate_dir().join("src/lib.rs"));
    for name in [
        "DEBUG_DATA_DIR_ENV",
        "DEBUG_IMPORT_ENV",
        "DEBUG_PICK_FOLDER_ENV",
        "DEBUG_PICK_FILE_ENV",
        "DEBUG_SAVE_FILE_ENV",
        "DEBUG_FAKE_HOST_ENV",
    ] {
        let decl = format!("pub const {name}");
        let at = lib.find(&decl).unwrap_or_else(|| panic!("{name}"));
        let before = &lib[..at];
        let attr = before.rfind("#[cfg(debug_assertions)]").expect("cfg");
        assert!(
            !before[attr..].contains(';'),
            "{name} must directly follow #[cfg(debug_assertions)]"
        );
    }
    // Every use of the environment hooks sits behind the same cfg.
    assert_eq!(
        lib.matches("std::env::var_os(").count(),
        6,
        "only the six debug hooks read the environment"
    );
    for at in lib.match_indices("std::env::var_os(").map(|(i, _)| i) {
        let before = &lib[..at];
        let cfg = before.rfind("#[cfg(debug_assertions)]").expect("cfg");
        assert!(
            !before[cfg..].contains(
                "
}
"
            ),
            "every environment read sits in a #[cfg(debug_assertions)] item or block"
        );
    }
    // No other source file reads the environment (the folder dialog asks lib.rs).
    for file in [
        "src/commands.rs",
        "src/instance.rs",
        "src/main.rs",
        "src/sharing.rs",
        "src/browser.rs",
        "src/fake_host.rs",
    ] {
        let src = read(&crate_dir().join(file));
        assert!(
            !src.contains("std::env::var"),
            "{file} reads the environment"
        );
    }
    // The fake Git host (M4.5b) is compiled out of release builds.
    assert!(lib.contains("#[cfg(debug_assertions)]\npub mod fake_host;"));
    assert!(lib.contains("#[cfg(all(dev, not(debug_assertions)))]\ncompile_error!"));
}

#[test]
fn the_smoke_mode_is_reachable_from_the_command_line_only() {
    // M3.8a: `--smoke-test <dir>` is parsed once, in `run`, from the process arguments; no
    // command, capability or other source file knows about it, and it reads no environment.
    let lib = read(&crate_dir().join("src/lib.rs"));
    assert_eq!(lib.matches("std::env::args_os()").count(), 1);
    assert!(lib.contains("smoke::parse_args(std::env::args_os())"));
    let run = &lib[lib.find("pub fn run()").expect("run")..];
    assert!(run.contains("smoke::parse_args("));
    assert_eq!(lib.matches("smoke::parse_args(").count(), 1);
    let smoke = read(&crate_dir().join("src/smoke.rs"));
    assert!(
        !smoke.contains("std::env::var"),
        "smoke.rs reads the environment"
    );
    assert!(
        !smoke.contains("std::env::args"),
        "smoke.rs reads the arguments"
    );
    assert!(!smoke.contains("#[tauri::command]"));
    for file in ["src/commands.rs", "src/instance.rs", "src/main.rs"] {
        let src = read(&crate_dir().join(file));
        assert!(!src.contains("smoke"), "{file} knows the smoke mode");
        assert!(
            !src.contains("std::env::args"),
            "{file} reads the arguments"
        );
    }
    for name in ["main", "teleprompter"] {
        let (_, grants) = capability(name);
        assert!(grants.iter().all(|g| !g.contains("smoke")), "{name}");
    }
    assert!(!COMMANDS.iter().any(|c| c.contains("smoke")));
}

#[test]
fn only_the_browser_module_starts_processes() {
    // M4.5b: the system browser is the only program the app starts (sign-in, host pages);
    // `browser.rs` opens https URLs built in Rust, nothing else spawns a process.
    for entry in std::fs::read_dir(crate_dir().join("src")).expect("src") {
        let path = entry.expect("entry").path();
        let src = read(&path);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name == "browser.rs" {
            assert!(
                src.contains("checked(url)?"),
                "browser.rs checks the URL first"
            );
            continue;
        }
        assert!(!src.contains("process::Command"), "{name} starts a process");
    }
}
