//! Chama a CLI oficial do Bitwarden (`bw`). A senha mestra vai por variável de ambiente
//! (`--passwordenv`) e a sessão por `BW_SESSION`: nada de segredo na linha de comando.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use vitra_core::bwfind::{bw_candidates, BwEnv};

const PASSWORD_ENV: &str = "VITRA_BW_PW";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Pasta de dados do Vitra (guarda o arquivo que o usuário apontar).
pub fn init(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

fn manual_file() -> Option<PathBuf> {
    DATA_DIR.get().map(|d| d.join("bw-path.txt"))
}

fn read_manual() -> Option<String> {
    let text = std::fs::read_to_string(manual_file()?).ok()?;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

/// Guarda o `bw` que o usuário apontou. Só aceita um arquivo que se chame `bw` (exe, cmd ou bat).
pub fn set_manual(path: &str) -> Result<(), String> {
    let p = std::path::Path::new(path.trim().trim_matches('"'));
    let stem_ok = p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("bw"));
    let ext_ok = p
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["exe", "cmd", "bat"].contains(&e.to_ascii_lowercase().as_str()));
    if !p.is_file() || !stem_ok || !ext_ok {
        return Err("Esse arquivo não parece ser a ferramenta do Bitwarden (bw).".into());
    }
    let file = manual_file().ok_or("Não consegui guardar a escolha.")?;
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(file, p.display().to_string()).map_err(|_| "Não consegui guardar a escolha.".to_string())
}

/// Lista de pastas (PATH) que o Windows tem agora no registro: pega programas instalados
/// depois que o Vitra abriu, que o PATH herdado do processo não enxerga.
#[cfg(windows)]
fn registry_path() -> String {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };
    let read = |root: HKEY, key: &str| -> Option<String> {
        let (key, value) = (HSTRING::from(key), HSTRING::from("Path"));
        let mut buf = vec![0u16; 32_768];
        let mut size = (buf.len() * 2) as u32;
        let err = unsafe {
            RegGetValueW(
                root,
                &key,
                &value,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        if err.is_err() {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
    };
    [
        read(HKEY_CURRENT_USER, "Environment"),
        read(HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(";")
}

#[cfg(not(windows))]
fn registry_path() -> String {
    String::new()
}

fn search_env() -> BwEnv {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let inherited = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.display().to_string()).collect::<Vec<_>>().join(";"))
        .unwrap_or_default();
    BwEnv {
        path: format!("{inherited};{}", registry_path()),
        local_app_data: var("LOCALAPPDATA"),
        app_data: var("APPDATA"),
        program_data: var("ProgramData"),
        user_profile: var("USERPROFILE"),
        manual: read_manual(),
    }
}

/// Onde a CLI pode estar: o que o usuário apontou, o PATH (inclusive o mais novo do registro)
/// e os lugares de instalação conhecidos.
pub fn find() -> Option<PathBuf> {
    let candidates = bw_candidates(&search_env());
    let found = candidates.iter().map(PathBuf::from).find(|p| p.is_file());
    if found.is_none() {
        crate::log::info(format!("ferramenta do Bitwarden (bw) não encontrada; procurei em {} lugares", candidates.len()));
    }
    found
}

/// Roda `bw` e devolve o stdout; em erro, o stderr (ou stdout) para interpretar.
pub fn run(args: &[&str], session: Option<&str>, password: Option<&str>) -> Result<String, String> {
    run_env(args, session, password, &[])
}

/// Como `run`, com variáveis extras (ex.: `BW_CLIENTID`/`BW_CLIENTSECRET` da chave de API).
pub fn run_env(
    args: &[&str],
    session: Option<&str>,
    password: Option<&str>,
    extra: &[(&str, &str)],
) -> Result<String, String> {
    let exe = find().ok_or_else(|| "A ferramenta do Bitwarden não está instalada.".to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(args).env("BW_NOINTERACTION", "true").env_remove("BW_SESSION");
    if let Some(s) = session {
        cmd.env("BW_SESSION", s);
    }
    if let Some(p) = password {
        cmd.env(PASSWORD_ENV, p);
    }
    for (k, v) in extra {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut out = cmd.output().map_err(|_| "Não consegui executar a ferramenta do Bitwarden.".to_string())?;
    let result = if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { err })
    };
    // A saída pode ter a chave de sessão ou o cofre inteiro: apaga os buffers brutos.
    zeroize::Zeroize::zeroize(&mut out.stdout);
    zeroize::Zeroize::zeroize(&mut out.stderr);
    result
}

pub fn password_env() -> &'static str {
    PASSWORD_ENV
}

/// Instala a CLI pelo winget; sem winget, abre a página oficial.
#[cfg(windows)]
pub fn install() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("winget")
        .args([
            "install",
            "--id",
            "Bitwarden.CLI",
            "-e",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let ok = match &output {
        Ok(o) => {
            let code = o.status.code();
            let tail: String = String::from_utf8_lossy(&o.stdout)
                .lines()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .join(" | ");
            crate::log::info(format!("winget Bitwarden.CLI: código {code:?}; {tail}"));
            code.is_some_and(vitra_core::files::winget_succeeded)
        }
        Err(e) => {
            crate::log::info(format!("winget não executou: {e}"));
            false
        }
    };
    if ok && find().is_some() {
        return Ok(());
    }
    crate::win::open("https://bitwarden.com/help/cli/", "", false)?;
    Err("Abri a página da ferramenta do Bitwarden. Instale e clique em Verificar de novo.".into())
}

#[cfg(not(windows))]
pub fn install() -> Result<(), String> {
    Err("Disponível só no Windows.".into())
}
