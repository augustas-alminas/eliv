fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "check_update",
                "download_update",
                "apply_update",
                "get_ui_token",
            ]),
        ),
    )
    .expect("failed to run tauri-build");
}
