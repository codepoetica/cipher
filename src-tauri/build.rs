fn main() {
    tauri_build::build();
    // nm-host is built separately via `cargo build -p nm-host`
    // The build script can be called from the CI or packaging step
}
