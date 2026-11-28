//! Desinstalar no Windows: listar programas, rodar o desinstalador oficial,
//! procurar sobras e apagar (Lixeira e registro com backup).

use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use vitra_core::leftovers::{
    candidate_keys, classify_folder, find_leftovers, is_protected, is_publisher_folder, Leftover,
    LeftoverKind, ScanEnv, SeenDir,
};
use vitra_core::uninstall::{
    app_from_entry, dedupe_apps, parse_store_apps, split_command, AppKind, InstalledApp, RawUninstallEntry,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_WOW64_64KEY, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, SHFileOperationW, SHGetKnownFolderPath, ShellExecuteExW, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, KF_FLAG_DEFAULT, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

const UNINSTALL_ROOTS: [(&str, &str); 3] = [
    ("HKLM", r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKLM", r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

// ------------------------------------------------------------ registro

fn hive(name: &str) -> Option<HKEY> {
    match name.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => Some(HKEY_CURRENT_USER),
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some(HKEY_LOCAL_MACHINE),
        _ => None,
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_key(root: HKEY, sub: &str) -> Option<Key> {
    let mut out = HKEY::default();
    let err = unsafe { RegOpenKeyExW(root, &HSTRING::from(sub), None, KEY_READ | KEY_WOW64_64KEY, &mut out) };
    (err == ERROR_SUCCESS).then_some(Key(out))
}

/// `HKCU\Software\Foo` existe?
pub fn key_exists(full: &str) -> bool {
    let Some((h, sub)) = full.split_once('\\') else { return false };
    hive(h).and_then(|root| open_key(root, sub)).is_some()
}

fn subkeys(key: &Key) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let err = unsafe { RegEnumKeyExW(key.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
        if err != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

fn read_str(key: &Key, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 4096];
    let mut size = (buf.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(
            key.0,
            PCWSTR::null(),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn read_dword(key: &Key, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let err = unsafe {
        RegGetValueW(
            key.0,
            PCWSTR::null(),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (err == ERROR_SUCCESS).then_some(value)
}

fn read_entry(hive_name: &str, base: &str, name: &str, key: &Key) -> RawUninstallEntry {
    RawUninstallEntry {
        key: format!(r"{hive_name}\{base}\{name}"),
        display_name: read_str(key, "DisplayName"),
        publisher: read_str(key, "Publisher"),
        version: read_str(key, "DisplayVersion"),
        install_location: read_str(key, "InstallLocation"),
        uninstall_string: read_str(key, "UninstallString"),
        quiet_uninstall_string: read_str(key, "QuietUninstallString"),
        estimated_size_kb: read_dword(key, "EstimatedSize"),
        install_date: read_str(key, "InstallDate"),
        system_component: read_dword(key, "SystemComponent") == Some(1),
        parent_key_name: read_str(key, "ParentKeyName"),
        release_type: read_str(key, "ReleaseType"),
        windows_installer: read_dword(key, "WindowsInstaller") == Some(1),
    }
}

fn powershell(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Não consegui abrir o PowerShell: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

const STORE_SCRIPT: &str = r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$start = @(Get-StartApps)
@(Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable -and $_.SignatureKind -eq 'Store' } | ForEach-Object {
  $pfn = $_.PackageFamilyName
  $n = ($start | Where-Object { $_.AppID -like "$pfn!*" } | Select-Object -First 1).Name
  $pub = ($_.Publisher -split ',')[0] -replace '^CN=', ''
  [pscustomobject]@{ name = $n; full = $_.PackageFullName; loc = $_.InstallLocation; ver = $_.Version.ToString(); publisher = $pub }
}) | ConvertTo-Json -Compress"#;

/// Programas instalados (registro e Microsoft Store), sem repetidos, por nome.
pub fn list_installed() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    for (hive_name, base) in UNINSTALL_ROOTS {
        let Some(root) = hive(hive_name).and_then(|h| open_key(h, base)) else { continue };
        for name in subkeys(&root) {
            if let Some(k) = open_key(hive(hive_name).unwrap(), &format!(r"{base}\{name}")) {
                if let Some(app) = app_from_entry(&read_entry(hive_name, base, &name, &k)) {
                    apps.push(app);
                }
            }
        }
    }
    match powershell(STORE_SCRIPT) {
        Ok(json) => apps.extend(parse_store_apps(&json)),
        Err(e) => crate::log::info(format!("apps da Store indisponíveis: {e}")),
    }
    dedupe_apps(apps)
}

/// O programa ainda aparece como instalado?
pub fn still_installed(app: &InstalledApp) -> bool {
    match app.kind {
        AppKind::Win32 => app.registry_key.as_deref().is_some_and(key_exists),
        AppKind::Store => {
            let Some(full) = app.package_full_name.as_deref() else { return false };
            let full = full.replace('\'', "''");
            powershell(&format!("if (Get-AppxPackage | Where-Object PackageFullName -eq '{full}') {{ 'sim' }}"))
                .map(|o| o.trim() == "sim")
                .unwrap_or(true)
        }
    }
}

// ------------------------------------------------------------ desinstalar

fn expand_env(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Abre e espera um processo. `admin` pede elevação (UAC).
fn run_and_wait(file: &str, args: &str, admin: bool, show: bool) -> Result<(), String> {
    let verb = HSTRING::from(if admin { "runas" } else { "open" });
    let file_h = HSTRING::from(file);
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file_h.as_ptr()),
        lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(params.as_ptr()) },
        nShow: if show { SW_SHOWNORMAL.0 } else { 0 },
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        if e.code().0 as u32 & 0xFFFF == 1223 {
            "Você cancelou o pedido de permissão.".to_string()
        } else {
            format!("Não consegui abrir o desinstalador ({}).", e.message())
        }
    })?;
    if info.hProcess != HANDLE::default() {
        unsafe {
            WaitForSingleObject(info.hProcess, INFINITE);
            let _ = CloseHandle(info.hProcess);
        }
    }
    Ok(())
}

/// Roda o desinstalador oficial e espera ele fechar. Muitos desinstaladores
/// se copiam para a pasta temporária e continuam abertos: quem confere o fim
/// de verdade é [`still_installed`].
pub fn run_uninstaller(app: &InstalledApp) -> Result<(), String> {
    match app.kind {
        AppKind::Win32 => {
            let cmd = app.uninstall_command.as_deref().ok_or("Este programa não tem desinstalador.")?;
            let (exe, args) = split_command(&expand_env(cmd)).ok_or("O desinstalador deste programa é inválido.")?;
            crate::log::info(format!("desinstalando {}: {exe} {args}", app.name));
            run_and_wait(&exe, &args, false, true)
        }
        AppKind::Store => {
            let full = app.package_full_name.as_deref().ok_or("Pacote da Store desconhecido.")?;
            let full = full.replace('\'', "''");
            crate::log::info(format!("removendo pacote da Store: {full}"));
            powershell(&format!("Remove-AppxPackage -Package '{full}'"))
                .map(|_| ())
                .map_err(|e| format!("A Store não deixou remover: {e}"))
        }
    }
}

// ------------------------------------------------------------ varrer

fn known_desktop() -> Option<String> {
    let p = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.ok()?;
    let s = unsafe { p.to_string() }.ok();
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

pub fn scan_env() -> ScanEnv {
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let profile = var("USERPROFILE");
    let mut program_files = vec![var("ProgramW6432"), var("ProgramFiles"), var("ProgramFiles(x86)")];
    program_files.retain(|p| !p.is_empty());
    program_files.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let mut desktops = vec![format!(r"{profile}\Desktop")];
    if let Some(d) = known_desktop() {
        desktops.push(d);
    }
    if !var("PUBLIC").is_empty() {
        desktops.push(format!(r"{}\Desktop", var("PUBLIC")));
    }
    desktops.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    ScanEnv {
        program_files,
        program_data: var("ProgramData"),
        app_data: var("APPDATA"),
        local_app_data: var("LOCALAPPDATA"),
        local_low: format!(r"{profile}\AppData\LocalLow"),
        start_menus: vec![
            format!(r"{}\Microsoft\Windows\Start Menu\Programs", var("APPDATA")),
            format!(r"{}\Microsoft\Windows\Start Menu\Programs", var("ProgramData")),
        ],
        desktops,
        user_profile: profile,
        windows_dir: var("SystemRoot"),
    }
}

fn is_reparse(meta: &std::fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Tamanho de uma pasta, sem seguir atalhos de pasta (junções) e com limite de tempo.
fn dir_size(path: &Path, deadline: Instant) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if Instant::now() > deadline {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if is_reparse(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(e.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// Filhas diretas (pastas reais, sem junções) de uma pasta.
fn child_dirs(dir: &str) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_dir() && !is_reparse(&m)))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

fn seen(path: &Path, deadline: Instant, with_children: bool) -> SeenDir {
    SeenDir {
        path: path.display().to_string(),
        size_bytes: dir_size(path, deadline),
        child_names: if with_children {
            std::fs::read_dir(path)
                .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default()
        } else {
            vec![]
        },
    }
}

/// Procura as sobras de `app`. `others`: os outros programas ainda instalados.
pub fn scan(app: &InstalledApp, others: &[InstalledApp], still: bool) -> (ScanEnv, Vec<Leftover>) {
    let env = scan_env();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut roots = env.program_files.clone();
    roots.extend([
        env.program_data.clone(),
        env.app_data.clone(),
        env.local_app_data.clone(),
        env.local_low.clone(),
        format!(r"{}\Programs", env.local_app_data),
    ]);
    roots.extend(env.start_menus.iter().cloned());

    let mut dirs = Vec::new();
    for root in &roots {
        for (name, path) in child_dirs(root) {
            if classify_folder(&name, app).is_some() {
                dirs.push(seen(&path, deadline, false));
            } else if is_publisher_folder(&name, app) {
                dirs.push(seen(&path, deadline, true));
                for (sub, sub_path) in child_dirs(&path.display().to_string()) {
                    if classify_folder(&sub, app).is_some() {
                        dirs.push(seen(&sub_path, deadline, false));
                    }
                }
            }
        }
    }
    if let Some(loc) = app.install_location.as_deref() {
        let p = Path::new(loc);
        if p.is_dir() && std::fs::symlink_metadata(p).is_ok_and(|m| !is_reparse(&m)) {
            dirs.push(seen(p, deadline, false));
        }
    }

    let mut shortcuts = Vec::new();
    for dir in env.desktops.iter().chain(env.start_menus.iter()) {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.ends_with(".lnk") && e.metadata().is_ok_and(|m| m.is_file()) {
                shortcuts.push(SeenDir {
                    path: e.path().display().to_string(),
                    size_bytes: e.metadata().map(|m| m.len()).unwrap_or(0),
                    child_names: vec![],
                });
            }
        }
    }

    let keys: Vec<String> = candidate_keys(app).into_iter().filter(|k| key_exists(k)).collect();
    let other_locs: Vec<String> = others
        .iter()
        .filter(|o| o.id != app.id)
        .filter_map(|o| o.install_location.clone())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let found = find_leftovers(app, &env, &dirs, &shortcuts, &keys, &other_locs, still);
    crate::log::info(format!("sobras de {}: {} itens", app.name, found.len()));
    (env, found)
}

// ------------------------------------------------------------ apagar

/// Manda um arquivo ou pasta para a Lixeira, sem perguntas do Windows.
fn to_recycle_bin(path: &str) -> Result<(), String> {
    if !Path::new(path).exists() {
        return Ok(());
    }
    let mut from: Vec<u16> = path.encode_utf16().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(match code {
            5 | 0x78 => "Sem permissão (pode estar em uso).".into(),
            32 => "Está em uso por outro programa. Feche-o e tente de novo.".into(),
            _ => format!("O Windows não deixou mover para a Lixeira (código {code})."),
        });
    }
    if Path::new(path).exists() {
        return Err("Parte dos arquivos está em uso. Feche o programa e tente de novo.".into());
    }
    Ok(())
}

fn safe_file_name(text: &str) -> String {
    let s: String = text.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    s.chars().take(60).collect()
}

/// Exporta a chave (backup `.reg`) e depois a apaga.
fn delete_key(path: &str, backup_dir: &Path, label: &str) -> Result<(), String> {
    if !key_exists(path) {
        return Ok(());
    }
    std::fs::create_dir_all(backup_dir).map_err(|e| format!("Não consegui criar a pasta de backup: {e}"))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let file = backup_dir.join(format!("{stamp}-{}.reg", safe_file_name(label)));
    let reg = |args: &[&str]| {
        Command::new("reg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())
    };
    let exp = reg(&["export", path, &file.display().to_string(), "/y", "/reg:64"])?;
    if !exp.status.success() || !file.is_file() {
        return Err("Não consegui fazer o backup da chave, então não apaguei.".into());
    }
    let del = reg(&["delete", path, "/f", "/reg:64"])?;
    if !del.status.success() {
        return Err("Sem permissão para apagar esta chave.".into());
    }
    Ok(())
}

pub type ItemResult = (String, Result<(), String>);

/// Apaga uma lista já revisada, sem pedir administrador.
pub fn delete_here(items: &[Leftover], env: &ScanEnv, backup_dir: &Path, label: &str) -> Vec<ItemResult> {
    items
        .iter()
        .map(|l| {
            let result = if is_protected(&l.path, env) {
                Err("Local protegido: o Vitra nunca apaga isto.".into())
            } else {
                match l.kind {
                    LeftoverKind::Folder | LeftoverKind::Shortcut => to_recycle_bin(&l.path),
                    LeftoverKind::Registry => delete_key(&l.path, backup_dir, label),
                }
            };
            crate::log::info(format!("apagar {}: {}", l.path, if result.is_ok() { "ok" } else { "falhou" }));
            (l.id.clone(), result)
        })
        .collect()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CleanupJob {
    items: Vec<Leftover>,
    backup_dir: String,
    label: String,
}

/// O argumento que a cópia de administrador recebe (ver [`cleanup_main`]).
pub(crate) fn cleanup_payload(items: &[Leftover], backup_dir: &Path, label: &str) -> String {
    use base64::Engine;
    let job = CleanupJob { items: items.to_vec(), backup_dir: backup_dir.display().to_string(), label: label.into() };
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(&job).unwrap_or_default())
}

/// Apaga o que pede administrador numa cópia do Vitra aberta como
/// administrador (um pedido de UAC para o lote). Os itens vão no próprio
/// argumento (não num arquivo que outro programa poderia trocar).
pub fn delete_elevated(items: &[Leftover], backup_dir: &Path, label: &str) -> Vec<ItemResult> {
    let fail = |msg: &str| items.iter().map(|l| (l.id.clone(), Err(msg.to_string()))).collect::<Vec<_>>();
    if items.is_empty() {
        return vec![];
    }
    let payload = cleanup_payload(items, backup_dir, label);
    if payload.len() > 30_000 {
        return fail("Itens demais de uma vez. Apague em partes.");
    }
    let result_file = std::env::temp_dir().join(format!(
        "vitra-cleanup-{}.json",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default()
    ));
    let Ok(exe) = std::env::current_exe() else { return fail("Não achei o Vitra para pedir permissão.") };
    let args = format!("--cleanup {payload} \"{}\"", result_file.display());
    if let Err(e) = run_and_wait(&exe.display().to_string(), &args, true, false) {
        return fail(&e);
    }
    let text = std::fs::read_to_string(&result_file).unwrap_or_default();
    let _ = std::fs::remove_file(&result_file);
    let done: Vec<(String, Option<String>)> = serde_json::from_str(&text).unwrap_or_default();
    items
        .iter()
        .map(|l| match done.iter().find(|(id, _)| id == &l.id) {
            Some((_, None)) => (l.id.clone(), Ok(())),
            Some((_, Some(err))) => (l.id.clone(), Err(err.clone())),
            None => (l.id.clone(), Err("A cópia de administrador não respondeu.".into())),
        })
        .collect()
}

/// `vitra.exe --cleanup <itens> <resultado>`: roda como administrador, apaga e sai.
pub fn cleanup_main(payload: &str, result_file: &str) -> i32 {
    use base64::Engine;
    let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload) else { return 2 };
    let Ok(job) = serde_json::from_slice::<CleanupJob>(&bytes) else { return 2 };
    let env = scan_env();
    let results = delete_here(&job.items, &env, Path::new(&job.backup_dir), &job.label);
    let out: Vec<(String, Option<String>)> = results.into_iter().map(|(id, r)| (id, r.err())).collect();
    match std::fs::write(result_file, serde_json::to_vec(&out).unwrap_or_default()) {
        Ok(()) => 0,
        Err(_) => 3,
    }
}
