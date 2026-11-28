//! Programas instalados: interpretar as entradas `Uninstall` do registro e o
//! comando de desinstalação. Puro, testável em qualquer sistema.

use serde::{Deserialize, Serialize};

use crate::items::fnv1a64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppKind {
    Win32,
    Store,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_command: Option<String>,
    pub size_kb: Option<u64>,
    pub install_date: Option<String>,
    pub kind: AppKind,
    /// Caminho completo da chave, ex.: `HKCU\Software\...\Uninstall\Foo`.
    pub registry_key: Option<String>,
    pub package_full_name: Option<String>,
}

/// O que foi lido de uma chave `Uninstall` (o lado Windows preenche).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawUninstallEntry {
    pub key: String,
    pub display_name: Option<String>,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub estimated_size_kb: Option<u32>,
    pub install_date: Option<String>,
    pub system_component: bool,
    pub parent_key_name: Option<String>,
    pub release_type: Option<String>,
    pub windows_installer: bool,
}

fn clean(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(|s| s.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
}

fn format_date(raw: &str) -> Option<String> {
    let d = raw.trim();
    if d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))
    } else {
        None
    }
}

pub fn app_id(kind: AppKind, key: &str) -> String {
    let prefix = match kind {
        AppKind::Win32 => "w",
        AppKind::Store => "s",
    };
    format!("{prefix}:{:016x}", fnv1a64(&key.to_lowercase()))
}

/// Converte uma entrada do registro num programa da lista, ou `None` se ela
/// não deve aparecer (componente do sistema, atualização, sem nome ou sem
/// desinstalador).
pub fn app_from_entry(e: &RawUninstallEntry) -> Option<InstalledApp> {
    if e.system_component || clean(&e.parent_key_name).is_some() {
        return None;
    }
    if let Some(rt) = clean(&e.release_type) {
        let rt = rt.to_lowercase();
        if ["update", "hotfix", "security"].iter().any(|w| rt.contains(w)) {
            return None;
        }
    }
    let name = clean(&e.display_name)?;
    let uninstall = e
        .uninstall_string
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| e.quiet_uninstall_string.as_deref().map(str::trim).filter(|s| !s.is_empty()))?
        .to_string();
    Some(InstalledApp {
        id: app_id(AppKind::Win32, &e.key),
        name,
        publisher: clean(&e.publisher),
        version: clean(&e.version),
        install_location: clean(&e.install_location)
            .map(|p| p.trim_end_matches(['\\', '/']).to_string())
            .filter(|p| !p.is_empty()),
        uninstall_command: Some(uninstall),
        size_kb: e.estimated_size_kb.filter(|&s| s > 0).map(u64::from),
        install_date: e.install_date.as_deref().and_then(format_date),
        kind: AppKind::Win32,
        registry_key: Some(e.key.clone()),
        package_full_name: None,
    })
}

/// Junta entradas repetidas (mesmo nome e versão, como 32 e 64 bits do mesmo
/// programa) e ordena por nome.
pub fn dedupe_apps(apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    let mut out: Vec<InstalledApp> = Vec::new();
    for app in apps {
        let dup = out.iter().any(|o| {
            o.name.eq_ignore_ascii_case(&app.name)
                && o.version.as_deref().map(str::to_lowercase) == app.version.as_deref().map(str::to_lowercase)
        });
        if !dup {
            out.push(app);
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Separa o executável dos argumentos de um `UninstallString`.
/// `MsiExec.exe /I{GUID}` vira `/X{GUID}` (o `/I` reinstalaria).
pub fn split_command(cmd: &str) -> Option<(String, String)> {
    split_command_with(cmd, |_| false)
}

/// Como [`split_command`], mas sem aspas tenta, do mais curto ao mais longo,
/// cada pedaço até um espaço que `is_file` diga existir
/// (`C:\Program Files\Foo Tools\un.bat /x`), como o próprio Windows faz.
pub fn split_command_with(cmd: &str, is_file: impl Fn(&str) -> bool) -> Option<(String, String)> {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return None;
    }
    let existing = (!cmd.starts_with('"'))
        .then(|| {
            cmd.char_indices()
                .filter(|(_, c)| *c == ' ')
                .map(|(i, _)| i)
                .chain([cmd.len()])
                .find(|&i| is_file(&cmd[..i]))
        })
        .flatten();
    let (exe, args) = if let Some(i) = existing {
        (cmd[..i].to_string(), cmd[i..].trim().to_string())
    } else if let Some(rest) = cmd.strip_prefix('"') {
        let end = rest.find('"')?;
        (rest[..end].to_string(), rest[end + 1..].trim().to_string())
    } else {
        let lower = cmd.to_lowercase();
        match lower.find(".exe") {
            Some(i) if lower[i + 4..].is_empty() || lower[i + 4..].starts_with(' ') => {
                (cmd[..i + 4].to_string(), cmd[i + 4..].trim().to_string())
            }
            _ => match cmd.split_once(' ') {
                Some((e, a)) => (e.to_string(), a.trim().to_string()),
                None => (cmd.to_string(), String::new()),
            },
        }
    };
    if exe.trim().is_empty() {
        return None;
    }
    let stem = exe.rsplit(['\\', '/']).next().unwrap_or(&exe).to_lowercase();
    let args = if stem == "msiexec.exe" || stem == "msiexec" {
        msi_to_uninstall(&args)
    } else {
        args
    };
    Some((exe, args))
}

fn msi_to_uninstall(args: &str) -> String {
    args.split(' ')
        .map(|part| {
            let lower = part.to_lowercase();
            if lower.starts_with("/i") && !lower.starts_with("/in") {
                format!("/X{}", &part[2..])
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Deserialize)]
struct RawStoreApp {
    name: Option<String>,
    full: Option<String>,
    loc: Option<String>,
    ver: Option<String>,
    publisher: Option<String>,
}

/// Lê o JSON do PowerShell (um objeto ou uma lista) com os apps da Store.
/// Sem nome visível ou sem pacote, o app não entra.
pub fn parse_store_apps(json: &str) -> Vec<InstalledApp> {
    let json = json.trim();
    if json.is_empty() {
        return Vec::new();
    }
    let raws: Vec<RawStoreApp> = if json.starts_with('[') {
        serde_json::from_str(json).unwrap_or_default()
    } else {
        serde_json::from_str::<RawStoreApp>(json).map(|r| vec![r]).unwrap_or_default()
    };
    raws.into_iter()
        .filter_map(|r| {
            let name = clean(&r.name)?;
            let full = clean(&r.full)?;
            Some(InstalledApp {
                id: app_id(AppKind::Store, &full),
                name,
                publisher: clean(&r.publisher),
                version: clean(&r.ver),
                install_location: clean(&r.loc),
                uninstall_command: None,
                size_kb: None,
                install_date: None,
                kind: AppKind::Store,
                registry_key: None,
                package_full_name: Some(full),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> RawUninstallEntry {
        RawUninstallEntry {
            key: format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}"),
            display_name: Some(name.into()),
            uninstall_string: Some(format!(r#""C:\Program Files\{name}\uninst.exe""#)),
            ..Default::default()
        }
    }

    #[test]
    fn ignores_system_components_and_updates() {
        let mut e = entry("Foo");
        e.system_component = true;
        assert!(app_from_entry(&e).is_none());
        let mut e = entry("KB123");
        e.parent_key_name = Some("Office".into());
        assert!(app_from_entry(&e).is_none());
        let mut e = entry("Patch");
        e.release_type = Some("Security Update".into());
        assert!(app_from_entry(&e).is_none());
        assert!(app_from_entry(&entry("Foo")).is_some());
    }

    #[test]
    fn requires_name_and_uninstaller() {
        let mut e = entry("Foo");
        e.display_name = Some("  ".into());
        assert!(app_from_entry(&e).is_none());
        let mut e = entry("Foo");
        e.uninstall_string = None;
        assert!(app_from_entry(&e).is_none());
        e.quiet_uninstall_string = Some("foo.exe /S".into());
        assert_eq!(app_from_entry(&e).unwrap().uninstall_command.as_deref(), Some("foo.exe /S"));
    }

    #[test]
    fn formats_install_date_and_cleans_fields() {
        let mut e = entry("Foo");
        e.install_date = Some("20241103".into());
        e.install_location = Some(r#""C:\Apps\Foo\""#.into());
        e.estimated_size_kb = Some(2048);
        let app = app_from_entry(&e).unwrap();
        assert_eq!(app.install_date.as_deref(), Some("2024-11-03"));
        assert_eq!(app.install_location.as_deref(), Some(r"C:\Apps\Foo"));
        assert_eq!(app.size_kb, Some(2048));
        assert!(app.id.starts_with("w:"));
        e.install_date = Some("ontem".into());
        assert_eq!(app_from_entry(&e).unwrap().install_date, None);
    }

    #[test]
    fn split_command_quoted_and_unquoted() {
        assert_eq!(
            split_command(r#""C:\Program Files\Foo\unins000.exe" /SILENT"#),
            Some((r"C:\Program Files\Foo\unins000.exe".into(), "/SILENT".into()))
        );
        assert_eq!(
            split_command(r"C:\Program Files\Foo\uninstall.exe --x"),
            Some((r"C:\Program Files\Foo\uninstall.exe".into(), "--x".into()))
        );
        assert_eq!(split_command("cmd /c exit 0"), Some(("cmd".into(), "/c exit 0".into())));
        assert_eq!(split_command("   "), None);
    }

    #[test]
    fn split_command_finds_unquoted_path_with_spaces() {
        let exists = |p: &str| p == r"C:\Program Files\Foo Tools\un.bat";
        assert_eq!(
            split_command_with(r"C:\Program Files\Foo Tools\un.bat /x", exists),
            Some((r"C:\Program Files\Foo Tools\un.bat".into(), "/x".into()))
        );
        let exists = |p: &str| p == r"C:\Apps\Foo.exe Tools\uninstall.exe";
        assert_eq!(
            split_command_with(r"C:\Apps\Foo.exe Tools\uninstall.exe /S", exists),
            Some((r"C:\Apps\Foo.exe Tools\uninstall.exe".into(), "/S".into()))
        );
    }

    #[test]
    fn msiexec_install_becomes_uninstall() {
        assert_eq!(
            split_command("MsiExec.exe /I{1234-ABCD}"),
            Some(("MsiExec.exe".into(), "/X{1234-ABCD}".into()))
        );
        assert_eq!(
            split_command("MsiExec.exe /X{1234-ABCD} /qn"),
            Some(("MsiExec.exe".into(), "/X{1234-ABCD} /qn".into()))
        );
    }

    #[test]
    fn parses_store_apps_json() {
        let one = r#"{"name":"Spotify","full":"SpotifyAB.SpotifyMusic_1.2_x64__zpdnek","loc":"C:\\Program Files\\WindowsApps\\X","ver":"1.2","publisher":"Spotify AB"}"#;
        let apps = parse_store_apps(one);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].kind, AppKind::Store);
        assert_eq!(apps[0].package_full_name.as_deref(), Some("SpotifyAB.SpotifyMusic_1.2_x64__zpdnek"));
        assert!(apps[0].id.starts_with("s:"));
        let many = r#"[{"name":null,"full":"A_1"},{"name":"B","full":"B_1"},{"name":"C"}]"#;
        assert_eq!(parse_store_apps(many).iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["B"]);
        assert!(parse_store_apps("").is_empty());
        assert!(parse_store_apps("lixo").is_empty());
    }

    #[test]
    fn dedupe_same_name_version() {
        let mut a = app_from_entry(&entry("Zeta")).unwrap();
        a.version = Some("1.0".into());
        let mut b = a.clone();
        b.id = "w:other".into();
        let c = app_from_entry(&entry("alpha")).unwrap();
        let out = dedupe_apps(vec![a, b, c]);
        assert_eq!(out.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["alpha", "Zeta"]);
    }
}
