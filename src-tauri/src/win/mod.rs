//! Partes que só existem no Windows: descobrir apps, extrair ícones e abrir itens.
//! Em outros sistemas, versões vazias deixam o resto do app compilar.

use serde::Serialize;

/// Um app do Menu Iniciar ou da Store.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    pub id: String,
    pub name: String,
    /// `shell:AppsFolder\<nome de análise>`
    pub target: String,
}

#[cfg(windows)]
mod apps;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
pub mod everything;
#[cfg(windows)]
mod system;
#[cfg(windows)]
pub mod uninstall;

#[cfg(windows)]
pub use apps::discover;
#[cfg(windows)]
pub use icons::icon_png;
#[cfg(windows)]
pub use launch::{open, reveal};
#[cfg(windows)]
pub use system::run_system;

#[cfg(not(windows))]
mod fallback {
    use super::Discovered;
    const ONLY_WINDOWS: &str = "Disponível só no Windows.";

    pub fn discover() -> Vec<Discovered> {
        Vec::new()
    }
    pub fn icon_png(_target: &str, _size: i32) -> Option<Vec<u8>> {
        None
    }
    pub fn open(_target: &str, _args: &str, _admin: bool) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn reveal(_path: &str) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn run_system(_cmd: vitra_core::system::SystemCommand) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
}

#[cfg(not(windows))]
pub use fallback::{discover, icon_png, open, reveal, run_system};

/// Fora do Windows não existe Everything: tudo responde "não disponível".
#[cfg(not(windows))]
pub mod everything {
    use std::path::Path;
    use vitra_core::files::FileHit;

    pub struct Everything;

    impl Everything {
        pub fn load(_dll_path: &Path) -> Option<Everything> {
            None
        }
        pub fn probe(&self) -> Option<u32> {
            None
        }
        pub fn search(&self, _text: &str, _max: u32) -> Result<Vec<FileHit>, u32> {
            Ok(Vec::new())
        }
    }

    pub fn installed() -> bool {
        false
    }
    pub fn start() -> Result<(), String> {
        Err("Disponível só no Windows.".into())
    }
    pub fn install() -> Result<(), String> {
        Err("Disponível só no Windows.".into())
    }
}

/// Fora do Windows não há o que desinstalar.
#[cfg(not(windows))]
pub mod uninstall {
    use std::path::Path;
    use vitra_core::leftovers::{Leftover, ScanEnv};
    use vitra_core::uninstall::InstalledApp;

    pub type ItemResult = (String, Result<(), String>);
    const ONLY_WINDOWS: &str = "Disponível só no Windows.";

    pub fn list_installed() -> Vec<InstalledApp> {
        Vec::new()
    }
    pub fn still_installed(_app: &InstalledApp) -> bool {
        false
    }
    pub fn run_uninstaller(_app: &InstalledApp) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
    pub fn scan_env() -> ScanEnv {
        ScanEnv::default()
    }
    pub fn scan(_app: &InstalledApp, _others: &[InstalledApp], _still: bool) -> (ScanEnv, Vec<Leftover>) {
        (ScanEnv::default(), Vec::new())
    }
    pub fn delete_here(items: &[Leftover], _env: &ScanEnv, _dir: &Path, _label: &str) -> Vec<ItemResult> {
        items.iter().map(|l| (l.id.clone(), Err(ONLY_WINDOWS.into()))).collect()
    }
    pub fn delete_elevated(items: &[Leftover], _dir: &Path, _label: &str) -> Vec<ItemResult> {
        items.iter().map(|l| (l.id.clone(), Err(ONLY_WINDOWS.into()))).collect()
    }
    pub fn cleanup_main(_payload: &str, _result_file: &str) -> i32 {
        1
    }
}
