mod autostart;
mod bw;
mod commands;
mod files_cmds;
mod library_cmds;
mod log;
mod uninstall_cmds;
mod vault_cmds;
mod win;
mod shortcut;
mod smoke;
#[cfg(all(test, windows))]
mod integration_tests;
mod tray;
mod windows;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use tauri::{Manager, WindowEvent};
use vitra_core::library::{load_library, Library};
use vitra_core::settings::{self, Settings};

/// Estado compartilhado do app.
pub struct AppState {
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    /// Erro ao registrar o atalho na inicialização (mostrado no painel).
    pub hotkey_error: Mutex<Option<String>>,
    /// Quando o pop-up foi escondido por perder o foco (evita reabrir no mesmo clique da bandeja).
    pub last_blur_hide: Mutex<Option<Instant>>,
    /// Quando o pop-up foi mostrado por último (para ignorar o piscar de foco do atalho).
    pub last_shown: Mutex<Option<Instant>>,
    pub library: Mutex<Library>,
    pub library_path: PathBuf,
    /// Apps do Menu Iniciar e da Store (preenchido em segundo plano).
    pub discovered: Mutex<Vec<win::Discovered>>,
    pub icon_dir: PathBuf,
    /// DLL do Everything (busca de arquivos); `None` se não veio no instalador.
    pub everything: Mutex<Option<win::everything::Everything>>,
    /// Cofre de senhas: sessão e contas só na memória.
    pub vault: Mutex<vault_cmds::VaultState>,
}

/// Modo `--cleanup` (como administrador): apaga os itens recebidos e sai.
pub fn cleanup_main(args: &[String]) -> i32 {
    if let Ok(dir) = std::env::var("LOCALAPPDATA") {
        log::init(PathBuf::from(dir).join("Vitra"));
    }
    match args {
        [payload, result] => win::uninstall::cleanup_main(payload, result),
        _ => 2,
    }
}

pub fn run() {
    tauri::Builder::default()
        // Precisa ser o primeiro plugin: uma segunda execução só mostra o pop-up.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_quick(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcut::handler)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            uninstall_cmds::uninstall_list,
            uninstall_cmds::uninstall_run,
            uninstall_cmds::uninstall_status,
            uninstall_cmds::uninstall_scan,
            uninstall_cmds::uninstall_delete,
            library_cmds::get_library,
            library_cmds::get_discovered,
            library_cmds::rediscover,
            library_cmds::library_apply,
            library_cmds::launch_item,
            library_cmds::reveal_item,
            library_cmds::get_icon,
            library_cmds::add_paths,
            library_cmds::add_site,
            library_cmds::open_url,
            library_cmds::run_system_command,
            files_cmds::search_files,
            files_cmds::everything_status,
            files_cmds::everything_start,
            files_cmds::everything_install,
            files_cmds::open_path,
            files_cmds::reveal_path,
            smoke::frontend_ready,
            log::frontend_log,
            vault_cmds::vault_status,
            vault_cmds::vault_login,
            vault_cmds::vault_login_apikey,
            vault_cmds::vault_unlock,
            vault_cmds::vault_lock,
            vault_cmds::vault_logout,
            vault_cmds::vault_sync,
            vault_cmds::vault_copy,
            vault_cmds::vault_open_site,
            vault_cmds::vault_install_cli,
            vault_cmds::vault_set_cli_path,
            commands::get_settings,
            commands::save_settings,
            commands::hide_quick,
            commands::open_panel,
            commands::get_hotkey_error,
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) if window.label() == windows::QUICK => {
                windows::hide_after_blur(window.app_handle());
            }
            WindowEvent::CloseRequested { api, .. } if window.label() == windows::PANEL => {
                // Fechar o painel só esconde; o app sai pelo menu da bandeja.
                api.prevent_close();
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(|app| {
            // %APPDATA%\Vitra e %LOCALAPPDATA%\Vitra (como no documento do projeto).
            let config_dir = app.path().config_dir()?.join("Vitra");
            let settings_path = config_dir.join("settings.json");
            let library_path = config_dir.join("library.json");
            let loaded = settings::load(&settings_path);

            app.manage(AppState {
                settings: Mutex::new(loaded.clone()),
                settings_path,
                hotkey_error: Mutex::new(None),
                last_blur_hide: Mutex::new(None),
                last_shown: Mutex::new(None),
                library: Mutex::new(load_library(&library_path)),
                library_path,
                discovered: Mutex::new(Vec::new()),
                icon_dir: app.path().local_data_dir()?.join("Vitra").join("icons"),
                everything: Mutex::new(
                    app.path()
                        .resource_dir()
                        .ok()
                        .and_then(|dir| win::everything::Everything::load(&dir.join("Everything64.dll"))),
                ),
                vault: Mutex::new(vault_cmds::VaultState::default()),
            });
            app.manage(uninstall_cmds::UninstallState::default());
            library_cmds::spawn_discovery(app.handle().clone());
            vault_cmds::spawn_auto_lock(app.handle().clone());

            let data_dir = app.path().local_data_dir()?.join("Vitra");
            bw::init(data_dir.clone());
            log::init(data_dir);
            log::info(format!(
                "Vitra {} iniciado (atalho {}, vidro {})",
                env!("CARGO_PKG_VERSION"),
                loaded.hotkey,
                loaded.glass
            ));
            if let Some(quick) = app.get_webview_window(windows::QUICK) {
                windows::apply_glass(&quick, &loaded.glass);
            }
            tray::create(app.handle())?;

            // Mantém o registro do Windows igual à preferência salva.
            autostart::sync(loaded.autostart);

            let registered = shortcut::register(app.handle(), &loaded.hotkey);
            smoke::note(if registered.is_ok() { "hotkey:ok" } else { "hotkey:erro" });
            if let Err(msg) = registered {
                *app.state::<AppState>().hotkey_error.lock().unwrap() = Some(msg);
                windows::open_panel(app.handle());
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Vitra");
}
