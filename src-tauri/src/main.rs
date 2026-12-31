// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod cli;
mod commands;
mod pty;
mod review;

use review::{parse_and_sanitize_link, Gate, Outcome};
use tauri::{AppHandle, Emitter, Listener, Manager};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// Brings the main client window to the foreground.
fn focus_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn review_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("MATRIX_INSTALL_REVIEW_DIR").map(Into::into)
}

fn handle_link_request(app: &AppHandle, link: &str) {
    match parse_and_sanitize_link(link) {
        Ok(req) => {
            focus_main(app);
            let Some(dir) = review_dir() else {
                // Preserve the earlier in-app manual approval path outside the pilot.
                let _ = app.emit("install-request", req);
                return;
            };
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let result = app.state::<Gate>().run(
                    req,
                    &dir,
                    cli::venv_matrix,
                    |text| {
                        app.dialog()
                            .message(text)
                            .title("Review disposable install")
                            .buttons(MessageDialogButtons::OkCancel)
                            .blocking_show()
                    },
                    |path| cli::command(path),
                );
                let text = match result {
                    Ok(Outcome::Busy | Outcome::Cancelled) => return,
                    Ok(Outcome::Installed) => "Installed and removed the reviewed hello fixture.",
                    Err(message) => message,
                };
                app.dialog()
                    .message(text)
                    .title("MatrixHub Client")
                    .show(|_| {});
            });
        }
        Err(msg) => {
            app.dialog()
                .message(msg)
                .title("Invalid Link")
                .kind(MessageDialogKind::Error)
                .show(|_| {});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes() {
        assert_eq!(cli::split_args("matrix search github"), vec!["matrix", "search", "github"]);
        assert_eq!(
            cli::split_args("search \"voice agent\" --json"),
            vec!["search", "voice agent", "--json"]
        );
    }
}

fn main() {
    tauri::Builder::default()
        .manage(Gate::default())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::cli_status,
            commands::test_hub,
            commands::log_frontend,
            commands::runtime_diagnostics,
            commands::generate_diagnosis,
            commands::install_cli,
            commands::install_component,
            commands::run_command,
            commands::check_update,
            commands::install_update,
            commands::app_info,
            commands::reset_cli,
            commands::open_data_dir,
            commands::export_logs,
            commands::install_python,
            commands::open_url,
            commands::relaunch,
            pty::pty_open,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_close,
        ])
        .setup(|app| {
            // Persistent diagnostics log: <app_log_dir>/client.log
            if let Ok(dir) = app.path().app_log_dir() {
                let _ = std::fs::create_dir_all(&dir);
                cli::set_log_path(dir.join("client.log"));
                cli::log_event("=== MatrixHub Client started ===");
            }
            // App-managed Python runtime: <app_data_dir>/runtime/.venv
            if let Ok(dir) = app.path().app_data_dir() {
                cli::set_runtime_dir(dir.join("runtime"));
            }

            // Log build/platform info and a full runtime snapshot at startup so
            // every session's log begins with the state needed to debug it.
            cli::log_event(&format!(
                "build v{} on {} {}",
                app.package_info().version,
                std::env::consts::OS,
                std::env::consts::ARCH,
            ));
            let _ = cli::runtime_diagnostics();

            let handle = app.handle().clone();

            // Tauri 2 delivers cold starts and subsequent activations separately.
            if review_dir().is_some() {
                let active = handle.clone();
                app.deep_link().on_open_url(move |event| {
                    for url in event.urls() {
                        handle_link_request(&active, url.as_str());
                    }
                });
                if let Ok(Some(urls)) = app.deep_link().get_current() {
                    for url in urls {
                        handle_link_request(&handle, url.as_str());
                    }
                }
            }

            // Keep the older serialized new-instance event working.
            app.listen("deep-link://new-instance", move |event| {
                let link_str = event.payload();
                if let Ok(link) = serde_json::from_str::<String>(link_str) {
                    handle_link_request(&handle, &link);
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
