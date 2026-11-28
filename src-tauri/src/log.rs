//! Registro de eventos do Vitra em `%LOCALAPPDATA%\Vitra\vitra.log`: ajuda a descobrir
//! o que aconteceu quando algo não funciona (atalho, janela em branco…). Nunca guarda
//! senhas, textos digitados nem o conteúdo da área de transferência.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

use vitra_core::timefmt::timestamp;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
/// Acima disso o arquivo antigo vira `vitra.log.old` e começa um novo.
const MAX_BYTES: u64 = 256 * 1024;

/// Define onde o registro fica e guarda o tamanho sob controle.
pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("vitra.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("vitra.log.old"));
    }
    let _ = LOG_PATH.set(path);
}

pub fn info(msg: impl AsRef<str>) {
    let Some(path) = LOG_PATH.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}  {}", timestamp(SystemTime::now()), msg.as_ref());
    }
}

/// Erros da interface (tela em branco, exceções) chegam aqui.
#[tauri::command]
pub fn frontend_log(label: String, message: String) {
    // Limita o tamanho: uma mensagem nunca deve encher o disco.
    let message: String = message.chars().take(2000).collect();
    info(format!("[{label}] {message}"));
}
