// Centerstage management desktop (M3.1). No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    cs_desktop::run();
}
