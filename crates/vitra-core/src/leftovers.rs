//! Sobras de um programa desinstalado: quais pastas, atalhos e chaves do
//! registro podem ser oferecidas para apagar, com que confiança, e quais
//! nunca podem. Puro, testável em qualquer sistema.
//!
//! Regra de ouro: na dúvida, **não** oferecer. Tudo o que sair daqui ainda
//! passa pela revisão do dono e vai para a Lixeira.

use serde::{Deserialize, Serialize};

use crate::items::fnv1a64;
use crate::uninstall::InstalledApp;

/// Pastas do Windows do usuário atual (texto no estilo do Windows).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScanEnv {
    pub program_files: Vec<String>,
    pub program_data: String,
    pub app_data: String,
    pub local_app_data: String,
    pub local_low: String,
    /// `...\Start Menu\Programs` do usuário e de todos.
    pub start_menus: Vec<String>,
    /// Área de Trabalho do usuário e a pública.
    pub desktops: Vec<String>,
    pub user_profile: String,
    pub windows_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    Certain,
    Maybe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeftoverKind {
    Folder,
    Shortcut,
    Registry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub id: String,
    pub kind: LeftoverKind,
    pub path: String,
    pub size_bytes: u64,
    pub confidence: Confidence,
    pub needs_admin: bool,
}

/// Uma pasta (ou arquivo) que o lado Windows encontrou.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeenDir {
    pub path: String,
    pub size_bytes: u64,
    /// Nomes do que há dentro (só usado para a pasta da empresa).
    pub child_names: Vec<String>,
}

// ---------------------------------------------------------------- caminhos

fn norm(path: &str) -> String {
    let p = path.trim().replace('/', "\\").to_lowercase();
    let p = p.trim_end_matches('\\');
    // `\\?\C:\x` → `c:\x`
    p.strip_prefix(r"\\?\").unwrap_or(p).to_string()
}

fn is_same(a: &str, b: &str) -> bool {
    !b.trim().is_empty() && norm(a) == norm(b)
}

/// `path` está estritamente dentro de `root`?
fn is_inside(path: &str, root: &str) -> bool {
    let (p, r) = (norm(path), norm(root));
    !r.is_empty() && p.len() > r.len() + 1 && p.starts_with(&r) && p.as_bytes()[r.len()] == b'\\'
}

fn is_same_or_inside(path: &str, root: &str) -> bool {
    is_same(path, root) || is_inside(path, root)
}

fn last_seg(path: &str) -> String {
    let p = path.trim().trim_end_matches(['\\', '/']);
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
}

fn parent(path: &str) -> String {
    let p = path.trim().trim_end_matches(['\\', '/']);
    match p.rfind(['\\', '/']) {
        Some(i) => p[..i].to_string(),
        None => String::new(),
    }
}

fn is_registry(path: &str) -> bool {
    let p = norm(path);
    p.starts_with("hkcu\\") || p.starts_with("hklm\\") || p == "hkcu" || p == "hklm"
}

/// Pastas de dados (onde a raiz e algumas filhas são de todos).
fn data_roots(env: &ScanEnv) -> Vec<String> {
    let mut roots = env.program_files.clone();
    roots.extend([
        env.program_data.clone(),
        env.app_data.clone(),
        env.local_app_data.clone(),
        env.local_low.clone(),
        format!(r"{}\Programs", env.local_app_data),
    ]);
    roots.retain(|r| !r.trim().is_empty());
    roots
}

fn all_roots(env: &ScanEnv) -> Vec<String> {
    let mut roots = data_roots(env);
    roots.extend(env.start_menus.iter().cloned());
    roots.extend(env.desktops.iter().cloned());
    roots.retain(|r| !r.trim().is_empty());
    roots
}

/// Filhas das pastas de dados que são compartilhadas ou do sistema.
const SHARED_CHILDREN: [&str; 14] = [
    "common files",
    "microsoft",
    "microsoft shared",
    "windows",
    "windowsapps",
    "packages",
    "programs",
    "temp",
    "windows defender",
    "windows nt",
    "internet explorer",
    "modifiableswindowsapps",
    "package cache",
    "crashdumps",
];

/// Pastas do Menu Iniciar que são do Windows.
const START_MENU_SYSTEM: [&str; 9] = [
    "startup",
    "inicializar",
    "accessibility",
    "acessibilidade",
    "administrative tools",
    "ferramentas administrativas",
    "system tools",
    "windows powershell",
    "windows accessories",
];

/// Pastas pessoais dentro do perfil: nada dentro delas vira sobra
/// (a Área de Trabalho só aceita atalhos soltos).
const PERSONAL: [&str; 15] = [
    "documents",
    "documentos",
    "pictures",
    "imagens",
    "videos",
    "music",
    "músicas",
    "downloads",
    "onedrive",
    "saved games",
    "favorites",
    "contacts",
    "links",
    "searches",
    "3d objects",
];

/// Um caminho que nunca pode ser apagado pelo Vitra.
pub fn is_protected(path: &str, env: &ScanEnv) -> bool {
    if is_registry(path) {
        return is_protected_key(path);
    }
    let p = norm(path);
    let b = p.as_bytes();
    // Só caminhos absolutos com letra de disco; raízes de disco nunca.
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return true;
    }
    if p.contains("\\..\\") || p.ends_with("\\..") || p.contains("\\.\\") {
        return true;
    }
    if is_same_or_inside(path, &env.windows_dir) {
        return true;
    }
    let roots = all_roots(env);
    if roots.iter().any(|r| is_same(path, r)) || is_same(path, &env.user_profile) {
        return true;
    }
    // Pasta que contém alguma raiz (ex.: `C:\Users`, `C:\Users\Ana\AppData`).
    if roots.iter().chain([&env.user_profile]).any(|r| is_inside(r, path)) {
        return true;
    }
    // Menu Iniciar e Área de Trabalho: regras próprias.
    if let Some(sm) = env.start_menus.iter().find(|r| is_inside(path, r)) {
        let first = first_below(path, sm);
        return START_MENU_SYSTEM.contains(&first.as_str())
            || first.starts_with("windows ")
            || first.starts_with("microsoft ");
    }
    if let Some(desk) = env.desktops.iter().find(|r| is_inside(path, r)) {
        // Só um atalho solto, direto na Área de Trabalho.
        return !(norm(&parent(path)) == norm(desk) && p.ends_with(".lnk"));
    }
    // Pastas pessoais.
    if !env.user_profile.trim().is_empty() && is_inside(path, &env.user_profile) {
        let first = first_below(path, &env.user_profile);
        if PERSONAL.contains(&first.as_str()) || first == "desktop" || first == "área de trabalho" {
            return true;
        }
    }
    // Filhas compartilhadas das pastas de dados, e tudo dentro delas.
    for root in data_roots(env) {
        if is_inside(path, &root) && SHARED_CHILDREN.contains(&first_below(path, &root).as_str()) {
            // `%LOCALAPPDATA%\Programs\X` é uma raiz própria, não compartilhada.
            let programs = format!(r"{}\Programs", env.local_app_data);
            if is_inside(path, &programs) {
                continue;
            }
            return true;
        }
    }
    false
}

/// Primeiro pedaço de `path` logo abaixo de `root` (em minúsculas).
fn first_below(path: &str, root: &str) -> String {
    let (p, r) = (norm(path), norm(root));
    p[r.len() + 1..].split('\\').next().unwrap_or_default().to_string()
}

const UNINSTALL_KEY: &str = r"software\microsoft\windows\currentversion\uninstall";
const UNINSTALL_KEY_WOW: &str = r"software\wow6432node\microsoft\windows\currentversion\uninstall";

fn is_protected_key(path: &str) -> bool {
    let p = norm(path);
    let rest = p.get(5..).unwrap_or_default(); // depois de "hkcu\" ou "hklm\"
    // A chave de desinstalação de um programa (exatamente um nível abaixo).
    for base in [UNINSTALL_KEY, UNINSTALL_KEY_WOW] {
        if let Some(name) = rest.strip_prefix(base).and_then(|r| r.strip_prefix('\\')) {
            return name.is_empty() || name.contains('\\');
        }
    }
    let rest = rest
        .strip_prefix(r"software\wow6432node\")
        .or_else(|| rest.strip_prefix(r"software\"));
    let Some(rest) = rest else { return true };
    let segs: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
    match segs.first() {
        None => true,
        Some(first) => {
            const SYSTEM: [&str; 9] = [
                "microsoft", "classes", "policies", "wow6432node", "clients",
                "registeredapplications", "intel", "nvidia corporation", "odbc",
            ];
            SYSTEM.contains(first) || segs.len() > 2
        }
    }
}

// ---------------------------------------------------------------- nomes

fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// Minúsculas, sem acentos e só letras e números.
pub fn normalize(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(fold_char)
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn is_version_token(t: &str) -> bool {
    let t = t.trim_matches(|c: char| c == '(' || c == ')' || c == '[' || c == ']');
    let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.') && t.chars().any(|c| c.is_ascii_digit())
}

fn is_arch_token(t: &str) -> bool {
    let t = t.trim_matches(|c: char| c == '(' || c == ')' || c == '[' || c == ']').to_lowercase();
    ["x64", "x86", "64-bit", "32-bit", "64bit", "32bit", "amd64", "arm64", "win64", "win32"].contains(&t.as_str())
}

/// Nomes genéricos demais para concluir que uma pasta é do programa.
const GENERIC: [&str; 40] = [
    "app", "apps", "application", "applications", "data", "program", "programs",
    "files", "file", "common", "shared", "temp", "tmp", "cache", "caches", "logs",
    "log", "config", "settings", "update", "updater", "updates", "setup", "install",
    "installer", "bin", "lib", "microsoft", "windows", "system", "user", "users",
    "local", "roaming", "default", "tools", "games", "software", "plugins", "packages",
];

fn is_usable_key(k: &str) -> bool {
    k.len() >= 3 && !GENERIC.contains(&k) && !k.bytes().all(|b| b.is_ascii_digit())
}

/// Formas normalizadas do nome do programa que contam como "o mesmo nome".
pub fn name_keys(app: &InstalledApp) -> Vec<String> {
    let mut keys = vec![normalize(&app.name)];
    let stripped: Vec<&str> = app
        .name
        .split([' ', '-', '_'])
        .filter(|t| !t.is_empty() && !is_version_token(t) && !is_arch_token(t))
        .collect();
    keys.push(normalize(&stripped.join(" ")));
    keys.retain(|k| is_usable_key(k));
    keys.dedup();
    keys
}

fn publisher_keys(app: &InstalledApp) -> Vec<String> {
    let Some(p) = app.publisher.as_deref() else { return vec![] };
    let mut keys = vec![normalize(p)];
    // "Spotify AB", "Valve Corporation", "Foo, Inc." → também a primeira palavra.
    if let Some(first) = p.split([' ', ',']).find(|t| !t.is_empty()) {
        keys.push(normalize(first));
    }
    keys.retain(|k| is_usable_key(k));
    keys.dedup();
    keys
}

/// Confiança de que uma pasta (ou atalho, sem o `.lnk`) com este nome é do
/// programa. `None`: não é (ou o nome é curto/genérico demais).
pub fn classify_folder(name: &str, app: &InstalledApp) -> Option<Confidence> {
    let n = normalize(name);
    if !is_usable_key(&n) {
        return None;
    }
    let keys = name_keys(app);
    if keys.contains(&n) {
        return Some(Confidence::Certain);
    }
    for k in &keys {
        // A pasta contém o nome do programa ("SpotifyWidget")…
        let folder_has_name = k.len() >= 4 && k.len() * 2 >= n.len() && n.contains(k.as_str());
        // …ou o nome do programa contém a pasta ("Discord PTB" → "Discord").
        let name_has_folder = n.len() >= 5 && n.len() * 2 >= k.len() && k.contains(n.as_str());
        if folder_has_name || name_has_folder {
            return Some(Confidence::Maybe);
        }
    }
    None
}

/// A pasta tem nome da empresa do programa?
pub fn is_publisher_folder(name: &str, app: &InstalledApp) -> bool {
    let n = normalize(name);
    is_usable_key(&n) && publisher_keys(app).contains(&n)
}

/// Chaves do registro que podem ter ficado (o lado Windows confere quais existem).
pub fn candidate_keys(app: &InstalledApp) -> Vec<String> {
    let mut names: Vec<String> = vec![app.name.trim().to_string()];
    let stripped: Vec<&str> = app
        .name
        .split(' ')
        .filter(|t| !t.is_empty() && !is_version_token(t) && !is_arch_token(t))
        .collect();
    names.push(stripped.join(" "));
    names.retain(|n| is_usable_key(&normalize(n)) && !n.contains('\\'));
    names.dedup();
    let publisher = app.publisher.as_deref().map(str::trim).filter(|p| {
        !p.contains('\\') && is_usable_key(&normalize(p))
    });
    let mut out = Vec::new();
    for hive in [r"HKCU\Software", r"HKLM\Software", r"HKLM\Software\WOW6432Node"] {
        for n in &names {
            out.push(format!(r"{hive}\{n}"));
            if let Some(p) = publisher {
                out.push(format!(r"{hive}\{p}\{n}"));
            }
        }
    }
    if let Some(k) = &app.registry_key {
        out.push(k.clone());
    }
    out
}

// ---------------------------------------------------------------- montagem

fn leftover_id(path: &str) -> String {
    format!("l:{:016x}", fnv1a64(&norm(path)))
}

fn needs_admin(path: &str, env: &ScanEnv) -> bool {
    if is_registry(path) {
        return !norm(path).starts_with("hkcu\\");
    }
    // Dentro do próprio perfil não precisa de administrador; fora, sim.
    !is_inside(path, &env.user_profile)
}

/// Monta a lista de sobras a partir do que o lado Windows encontrou.
///
/// - `dirs`: pastas candidatas (filhas das raízes, e filhas da pasta da empresa);
/// - `shortcuts`: arquivos `.lnk` da Área de Trabalho e do Menu Iniciar;
/// - `keys`: chaves de [`candidate_keys`] que existem;
/// - `other_installs`: pastas de instalação dos **outros** programas;
/// - `still_installed`: o programa ainda aparece como instalado (o
///   desinstalador falhou ou foi cancelado): nada vem marcado.
pub fn find_leftovers(
    app: &InstalledApp,
    env: &ScanEnv,
    dirs: &[SeenDir],
    shortcuts: &[SeenDir],
    keys: &[String],
    other_installs: &[String],
    still_installed: bool,
) -> Vec<Leftover> {
    let mut out: Vec<Leftover> = Vec::new();
    let roots = all_roots(env);
    let install = app.install_location.as_deref().filter(|p| !p.trim().is_empty());
    let mut push = |kind, path: &str, size_bytes, confidence| {
        if is_protected(path, env) || out.iter().any(|l: &Leftover| is_same(&l.path, path)) {
            return;
        }
        let confidence = if still_installed { Confidence::Maybe } else { confidence };
        out.push(Leftover {
            id: leftover_id(path),
            kind,
            path: path.trim().to_string(),
            size_bytes,
            confidence,
            needs_admin: needs_admin(path, env),
        });
    };

    for d in dirs {
        // Nunca uma pasta que contém (ou é) a instalação de outro programa.
        if other_installs.iter().any(|o| is_same_or_inside(o, &d.path)) {
            continue;
        }
        if install.is_some_and(|i| is_same(&d.path, i)) {
            push(LeftoverKind::Folder, &d.path, d.size_bytes, Confidence::Certain);
            continue;
        }
        // Só filhas das raízes (ou netas, dentro da pasta da empresa).
        let par = parent(&d.path);
        let under_root = roots.iter().any(|r| is_same(&par, r));
        let under_publisher = !under_root
            && roots.iter().any(|r| is_same(&parent(&par), r))
            && is_publisher_folder(&last_seg(&par), app);
        if !under_root && !under_publisher {
            continue;
        }
        let name = last_seg(&d.path);
        if let Some(conf) = classify_folder(&name, app) {
            push(LeftoverKind::Folder, &d.path, d.size_bytes, conf);
        } else if under_root && is_publisher_folder(&name, app) {
            // A pasta da empresa só entra se tiver apenas coisas deste programa.
            let only_this = d.child_names.iter().all(|c| classify_folder(c, app).is_some());
            if only_this {
                push(LeftoverKind::Folder, &d.path, d.size_bytes, Confidence::Maybe);
            }
        }
    }

    for s in shortcuts {
        let file = last_seg(&s.path);
        let Some(stem) = file.strip_suffix(".lnk").or_else(|| file.strip_suffix(".LNK")) else {
            continue;
        };
        if let Some(conf) = classify_folder(stem, app) {
            push(LeftoverKind::Shortcut, &s.path, s.size_bytes, conf);
        }
    }

    // A pasta de instalação conta mesmo fora das raízes (ex.: `D:\Jogos\X`).
    if let Some(i) = install {
        if let Some(d) = dirs.iter().find(|d| is_same(&d.path, i)) {
            if !other_installs.iter().any(|o| is_same_or_inside(o, i)) {
                push(LeftoverKind::Folder, i, d.size_bytes, Confidence::Certain);
            }
        }
    }

    let allowed_keys = candidate_keys(app);
    for k in keys {
        if allowed_keys.iter().any(|a| is_same(a, k)) {
            push(LeftoverKind::Registry, k, 0, Confidence::Certain);
        }
    }

    out.sort_by(|a, b| {
        (a.confidence != Confidence::Certain, a.kind as u8, norm(&a.path))
            .cmp(&(b.confidence != Confidence::Certain, b.kind as u8, norm(&b.path)))
    });
    out
}

/// Só itens da última varredura podem ser apagados.
pub fn select_leftovers(scan: &[Leftover], ids: &[String]) -> Result<Vec<Leftover>, String> {
    let mut out = Vec::new();
    for id in ids {
        match scan.iter().find(|l| &l.id == id) {
            Some(l) if !out.iter().any(|o: &Leftover| o.id == l.id) => out.push(l.clone()),
            Some(_) => {}
            None => return Err("Item desconhecido. Faça a varredura de novo.".into()),
        }
    }
    Ok(out)
}

/// Tamanho para o dono ler: "1,5 GB", "320 MB", "12 KB".
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        let tenths = (bytes * 10 + GB / 2) / GB;
        format!("{},{} GB", tenths / 10, tenths % 10)
    } else if bytes >= MB {
        format!("{} MB", (bytes + MB / 2) / MB)
    } else if bytes == 0 {
        "0 KB".into()
    } else {
        format!("{} KB", bytes.div_ceil(KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uninstall::AppKind;

    fn env() -> ScanEnv {
        ScanEnv {
            program_files: vec![r"C:\Program Files".into(), r"C:\Program Files (x86)".into()],
            program_data: r"C:\ProgramData".into(),
            app_data: r"C:\Users\Ana\AppData\Roaming".into(),
            local_app_data: r"C:\Users\Ana\AppData\Local".into(),
            local_low: r"C:\Users\Ana\AppData\LocalLow".into(),
            start_menus: vec![
                r"C:\Users\Ana\AppData\Roaming\Microsoft\Windows\Start Menu\Programs".into(),
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs".into(),
            ],
            desktops: vec![r"C:\Users\Ana\Desktop".into(), r"C:\Users\Public\Desktop".into()],
            user_profile: r"C:\Users\Ana".into(),
            windows_dir: r"C:\Windows".into(),
        }
    }

    fn app(name: &str, publisher: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: "w:1".into(),
            name: name.into(),
            publisher: publisher.map(Into::into),
            version: None,
            install_location: None,
            uninstall_command: Some("x".into()),
            size_kb: None,
            install_date: None,
            kind: AppKind::Win32,
            registry_key: Some(format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}")),
            package_full_name: None,
        }
    }

    fn dir(path: &str) -> SeenDir {
        SeenDir { path: path.into(), size_bytes: 100, child_names: vec![] }
    }

    fn find(a: &InstalledApp, dirs: &[SeenDir]) -> Vec<Leftover> {
        find_leftovers(a, &env(), dirs, &[], &[], &[], false)
    }

    #[test]
    fn protected_roots_and_system() {
        let e = env();
        for p in [
            r"C:\", "C:", r"D:\", r"C:\Windows", r"C:\Windows\System32\foo", r"C:\Program Files",
            r"c:/program files (x86)/", r"C:\ProgramData", r"C:\Users", r"C:\Users\Ana",
            r"C:\Users\Ana\AppData", r"C:\Users\Ana\AppData\Roaming", r"C:\Users\Ana\AppData\Local\Programs",
            "relativo\\pasta", "", r"\\servidor\share\x", r"C:\Program Files\..\Windows",
        ] {
            assert!(is_protected(p, &e), "{p}");
        }
    }

    #[test]
    fn protected_shared_and_personal() {
        let e = env();
        for p in [
            r"C:\Program Files\Common Files",
            r"C:\Program Files\Common Files\Foo",
            r"C:\Program Files (x86)\Microsoft\Edge",
            r"C:\Users\Ana\AppData\Roaming\Microsoft",
            r"C:\Users\Ana\AppData\Local\Microsoft\Teams",
            r"C:\Users\Ana\AppData\Local\Packages\Foo",
            r"C:\Users\Ana\AppData\Local\Temp\Foo",
            r"C:\Users\Ana\Documents",
            r"C:\Users\Ana\Documents\Foo",
            r"C:\Users\Ana\Downloads\Foo",
            r"C:\Users\Ana\Desktop\Pasta",
            r"C:\Users\Ana\Desktop\foto.png",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Windows PowerShell",
            r"C:\ProgramData\Microsoft\Windows",
        ] {
            assert!(is_protected(p, &e), "{p}");
        }
        for p in [
            r"C:\Program Files\Foo",
            r"C:\Users\Ana\AppData\Roaming\Foo",
            r"C:\Users\Ana\AppData\Local\Programs\Foo",
            r"C:\Users\Ana\Desktop\Foo.lnk",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Foo",
            r"D:\Jogos\Foo",
        ] {
            assert!(!is_protected(p, &e), "{p}");
        }
    }

    #[test]
    fn protected_registry() {
        let e = env();
        for k in [
            "HKCU", r"HKCU\Software", r"HKLM\Software\Microsoft", r"HKCU\Software\Microsoft\Office",
            r"HKLM\Software\Classes\foo", r"HKLM\System\CurrentControlSet",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKCU\Software\Foo\Bar\Baz",
        ] {
            assert!(is_protected(k, &e), "{k}");
        }
        for k in [
            r"HKCU\Software\Foo", r"HKCU\Software\Empresa\Foo", r"HKLM\Software\WOW6432Node\Foo",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Foo",
        ] {
            assert!(!is_protected(k, &e), "{k}");
        }
    }

    #[test]
    fn never_contains_other_installs() {
        let mut a = app("Foo", Some("Acme"));
        a.install_location = Some(r"C:\Program Files\Acme\Foo".into());
        let mut acme = dir(r"C:\Program Files\Acme");
        acme.child_names = vec!["Foo".into()];
        let dirs = [acme, dir(r"C:\Program Files\Acme\Foo"), dir(r"C:\Users\Ana\AppData\Roaming\Foo")];
        let others = [r"C:\Program Files\Acme\Bar".to_string(), r"c:\users\ana\appdata\roaming\foo".to_string()];
        let out = find_leftovers(&a, &env(), &dirs, &[], &[], &others, false);
        let paths: Vec<&str> = out.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(paths, [r"C:\Program Files\Acme\Foo"]);
    }

    #[test]
    fn generic_and_short_names_ignored() {
        for name in ["Go", "App", "Data", "Microsoft", "Common", "Update"] {
            let a = app(name, Some("Microsoft Corporation"));
            let dirs = [
                dir(&format!(r"C:\Program Files\{name}")),
                dir(&format!(r"C:\Users\Ana\AppData\Roaming\{name}")),
            ];
            assert!(find(&a, &dirs).is_empty(), "{name}");
        }
        assert_eq!(classify_folder("Go", &app("Go", None)), None);
    }

    #[test]
    fn exact_name_is_certain() {
        let a = app("Foo Bar 2.1 (x64)", None);
        let out = find(&a, &[dir(r"C:\Users\Ana\AppData\Roaming\FooBar"), dir(r"C:\Program Files\foo-bar")]);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|l| l.confidence == Confidence::Certain && l.kind == LeftoverKind::Folder));
    }

    #[test]
    fn publisher_subfolder_is_certain() {
        let a = app("Foo", Some("Acme, Inc."));
        let mut acme = dir(r"C:\Users\Ana\AppData\Local\Acme");
        acme.child_names = vec!["Foo".into()];
        let out = find(&a, &[acme, dir(r"C:\Users\Ana\AppData\Local\Acme\Foo"), dir(r"C:\Users\Ana\AppData\Local\Outra\Foo")]);
        let got: Vec<(&str, Confidence)> = out.iter().map(|l| (l.path.as_str(), l.confidence)).collect();
        assert_eq!(
            got,
            [
                (r"C:\Users\Ana\AppData\Local\Acme\Foo", Confidence::Certain),
                (r"C:\Users\Ana\AppData\Local\Acme", Confidence::Maybe),
            ]
        );
        // A pasta da empresa com outro programa dentro não entra.
        let mut acme = dir(r"C:\Users\Ana\AppData\Local\Acme");
        acme.child_names = vec!["Foo".into(), "Bar".into()];
        assert!(find(&a, &[acme]).is_empty());
    }

    #[test]
    fn similar_name_is_maybe() {
        let a = app("Spotify", None);
        let out = find(&a, &[dir(r"C:\Users\Ana\AppData\Local\SpotifyWidget"), dir(r"C:\Users\Ana\AppData\Local\Spot")]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].confidence, Confidence::Maybe);
        assert_eq!(classify_folder("SpotifyMegaToolkitPro", &a), None);
    }

    #[test]
    fn install_location_and_uninstall_key_are_certain() {
        let mut a = app("Foo", None);
        a.install_location = Some(r"D:\Jogos\Coisa".into());
        let keys = [
            r"HKCU\Software\Foo".to_string(),
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Foo".to_string(),
            r"HKCU\Software\Outro".to_string(),
        ];
        let out = find_leftovers(&a, &env(), &[dir(r"D:\Jogos\Coisa")], &[], &keys, &[], false);
        let got: Vec<(&str, Confidence)> = out.iter().map(|l| (l.path.as_str(), l.confidence)).collect();
        assert_eq!(
            got,
            [
                (r"D:\Jogos\Coisa", Confidence::Certain),
                (r"HKCU\Software\Foo", Confidence::Certain),
                (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Foo", Confidence::Certain),
            ]
        );
        // Se ainda está instalado, nada vem como "com certeza".
        let out = find_leftovers(&a, &env(), &[dir(r"D:\Jogos\Coisa")], &[], &keys, &[], true);
        assert!(out.iter().all(|l| l.confidence == Confidence::Maybe));
    }

    #[test]
    fn install_location_never_protected_place() {
        let mut a = app("Foo", None);
        for loc in [r"C:\Program Files", r"C:\Users\Ana", r"D:\", r"C:\Users\Ana\Documents\Foo"] {
            a.install_location = Some(loc.into());
            assert!(find(&a, &[dir(loc)]).is_empty(), "{loc}");
        }
    }

    #[test]
    fn shortcuts_by_name() {
        let a = app("Foo", None);
        let lnks = [
            dir(r"C:\Users\Ana\Desktop\Foo.lnk"),
            dir(r"C:\Users\Public\Desktop\Foo.lnk"),
            dir(r"C:\Users\Ana\Desktop\Outro.lnk"),
            dir(r"C:\Users\Ana\Desktop\Foo.txt"),
        ];
        let out = find_leftovers(&a, &env(), &[], &lnks, &[], &[], false);
        let got: Vec<(&str, bool)> = out.iter().map(|l| (l.path.as_str(), l.needs_admin)).collect();
        assert_eq!(got, [(r"C:\Users\Ana\Desktop\Foo.lnk", false), (r"C:\Users\Public\Desktop\Foo.lnk", true)]);
        assert!(out.iter().all(|l| l.kind == LeftoverKind::Shortcut));
    }

    #[test]
    fn admin_needed_for_program_files_and_hklm() {
        let a = app("Foo", None);
        let dirs = [dir(r"C:\Program Files\Foo"), dir(r"C:\ProgramData\Foo"), dir(r"C:\Users\Ana\AppData\Roaming\Foo")];
        let keys = [r"HKLM\Software\Foo".to_string(), r"HKCU\Software\Foo".to_string()];
        let out = find_leftovers(&a, &env(), &dirs, &[], &keys, &[], false);
        let admin = |p: &str| out.iter().find(|l| l.path == p).unwrap().needs_admin;
        assert!(admin(r"C:\Program Files\Foo"));
        assert!(admin(r"C:\ProgramData\Foo"));
        assert!(!admin(r"C:\Users\Ana\AppData\Roaming\Foo"));
        assert!(admin(r"HKLM\Software\Foo"));
        assert!(!admin(r"HKCU\Software\Foo"));
    }

    #[test]
    fn only_candidate_keys_and_root_children() {
        let a = app("Foo", None);
        let keys = [r"HKCU\Software\Foo\Sub".to_string(), r"HKCU\Software\Bar".to_string()];
        let dirs = [dir(r"C:\Users\Ana\AppData\Roaming\Qualquer\Coisa\Foo"), dir(r"E:\Foo")];
        assert!(find_leftovers(&a, &env(), &dirs, &[], &keys, &[], false).is_empty());
    }

    #[test]
    fn select_leftovers_rejects_unknown_ids() {
        let a = app("Foo", None);
        let scan = find(&a, &[dir(r"C:\Program Files\Foo"), dir(r"C:\ProgramData\Foo")]);
        let ok = select_leftovers(&scan, &[scan[1].id.clone(), scan[1].id.clone()]).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].path, scan[1].path);
        assert!(select_leftovers(&scan, &["l:inventado".into()]).is_err());
        assert!(select_leftovers(&scan, &[]).unwrap().is_empty());
    }

    #[test]
    fn ids_are_stable() {
        assert_eq!(leftover_id(r"C:\Program Files\Foo\"), leftover_id(r"c:/program files/foo"));
    }

    #[test]
    fn format_size_pt_br() {
        assert_eq!(format_size(0), "0 KB");
        assert_eq!(format_size(100), "1 KB");
        assert_eq!(format_size(12 * 1024), "12 KB");
        assert_eq!(format_size(320 * 1024 * 1024), "320 MB");
        assert_eq!(format_size(1536 * 1024 * 1024), "1,5 GB");
    }
}
