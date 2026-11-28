//! Comandos da aba Desinstalar. O frontend só manda ids: o programa vem da
//! última lista e as sobras da última varredura.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use vitra_core::leftovers::{format_size, select_leftovers, Leftover};
use vitra_core::uninstall::InstalledApp;

use crate::win::uninstall as w;

#[derive(Default)]
pub struct UninstallState {
    apps: Mutex<Vec<InstalledApp>>,
    /// (id do programa, sobras encontradas)
    scan: Mutex<Option<(String, Vec<Leftover>)>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    leftovers: Vec<Leftover>,
    /// O programa ainda aparece como instalado (desinstalador cancelado?).
    still_installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failed {
    path: String,
    reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSummary {
    freed_bytes: u64,
    freed_text: String,
    deleted: usize,
    failed: Vec<Failed>,
    backup_dir: Option<String>,
}

fn backup_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .local_data_dir()
        .map(|d| d.join("Vitra").join("backups"))
        .unwrap_or_else(|_| std::env::temp_dir().join("Vitra-backups"))
}

fn find_app(app: &AppHandle, id: &str) -> Result<InstalledApp, String> {
    let state = app.state::<UninstallState>();
    let apps = state.apps.lock().unwrap();
    apps.iter()
        .find(|a| a.id == id)
        .cloned()
        .ok_or_else(|| "Programa desconhecido. Atualize a lista.".into())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "Algo deu errado. Tente de novo.".to_string())
}

#[tauri::command]
pub async fn uninstall_list(app: AppHandle) -> Result<Vec<InstalledApp>, String> {
    let list = blocking(w::list_installed).await?;
    *app.state::<UninstallState>().apps.lock().unwrap() = list.clone();
    Ok(list)
}

#[tauri::command]
pub async fn uninstall_run(app: AppHandle, id: String) -> Result<(), String> {
    let target = find_app(&app, &id)?;
    blocking(move || w::run_uninstaller(&target)).await?
}

/// `true` enquanto o programa ainda aparece como instalado.
#[tauri::command]
pub async fn uninstall_status(app: AppHandle, id: String) -> Result<bool, String> {
    let target = find_app(&app, &id)?;
    blocking(move || w::still_installed(&target)).await
}

#[tauri::command]
pub async fn uninstall_scan(app: AppHandle, id: String) -> Result<ScanResult, String> {
    let target = find_app(&app, &id)?;
    let others = app.state::<UninstallState>().apps.lock().unwrap().clone();
    let (still, leftovers) = blocking(move || {
        let still = w::still_installed(&target);
        // Os outros programas: a lista que o dono viu, mais o que está instalado agora.
        let mut all = others;
        all.extend(w::list_installed());
        let (_, found) = w::scan(&target, &all, still);
        (still, found)
    })
    .await?;
    *app.state::<UninstallState>().scan.lock().unwrap() = Some((id, leftovers.clone()));
    Ok(ScanResult { leftovers, still_installed: still })
}

#[tauri::command]
pub async fn uninstall_delete(app: AppHandle, id: String, leftover_ids: Vec<String>) -> Result<DeleteSummary, String> {
    let target = find_app(&app, &id)?;
    let chosen = {
        let state = app.state::<UninstallState>();
        // A varredura é usada uma vez só: um segundo clique não apaga de novo.
        let mut scan = state.scan.lock().unwrap();
        match scan.take() {
            Some((scan_id, items)) if scan_id == id => select_leftovers(&items, &leftover_ids)?,
            other => {
                *scan = other;
                return Err("Item desconhecido. Faça a varredura de novo.".into());
            }
        }
    };
    let backups = backup_dir(&app);
    let summary = blocking(move || {
        let env = w::scan_env();
        let (admin, here): (Vec<Leftover>, Vec<Leftover>) = chosen.iter().cloned().partition(|l| l.needs_admin);
        let mut results = w::delete_here(&here, &env, &backups, &target.name);
        results.extend(w::delete_elevated(&admin, &target.name));
        let mut freed = 0;
        let mut deleted = 0;
        let mut failed = Vec::new();
        let mut any_key = false;
        for (lid, r) in results {
            let Some(item) = chosen.iter().find(|l| l.id == lid) else { continue };
            match r {
                Ok(()) => {
                    freed += item.size_bytes;
                    deleted += 1;
                    any_key |= item.kind == vitra_core::leftovers::LeftoverKind::Registry;
                }
                Err(reason) => failed.push(Failed { path: item.path.clone(), reason }),
            }
        }
        DeleteSummary {
            freed_bytes: freed,
            freed_text: format_size(freed),
            deleted,
            failed,
            backup_dir: any_key.then(|| backups.display().to_string()),
        }
    })
    .await?;
    Ok(summary)
}
