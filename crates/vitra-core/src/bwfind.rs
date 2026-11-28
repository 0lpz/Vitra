//! Onde procurar a ferramenta do Bitwarden (`bw`) no Windows. Só monta a lista de
//! caminhos possíveis (texto puro, testável em qualquer sistema); quem confere se o
//! arquivo existe é o app.

/// O que se sabe do ambiente do usuário.
#[derive(Default, Clone, Debug)]
pub struct BwEnv {
    /// Lista de pastas separadas por `;` (já com `%VARIÁVEIS%` expandidas).
    pub path: String,
    pub local_app_data: Option<String>,
    pub app_data: Option<String>,
    pub program_data: Option<String>,
    pub user_profile: Option<String>,
    /// Arquivo que o próprio usuário apontou na tela de senhas.
    pub manual: Option<String>,
}

/// Tira aspas, espaços e barras finais de uma pasta.
fn clean_dir(dir: &str) -> String {
    dir.trim().trim_matches('"').trim_end_matches('\\').to_string()
}

fn join(dir: &str, rest: &str) -> String {
    format!("{}\\{}", clean_dir(dir), rest)
}

/// Caminhos onde o `bw` pode estar, do mais provável ao menos: o que o usuário apontou,
/// as pastas do PATH, e os lugares de instalação conhecidos (winget, npm, Chocolatey, Scoop).
pub fn bw_candidates(env: &BwEnv) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(m) = env.manual.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        out.push(m.trim_matches('"').to_string());
    }
    for dir in env.path.split(';').map(clean_dir).filter(|d| !d.is_empty()) {
        out.push(join(&dir, "bw.exe"));
        out.push(join(&dir, "bw.cmd"));
    }
    if let Some(d) = &env.local_app_data {
        out.push(join(d, "Microsoft\\WinGet\\Links\\bw.exe"));
        out.push(join(d, "Vitra\\bw\\bw.exe"));
    }
    if let Some(d) = &env.app_data {
        out.push(join(d, "npm\\bw.cmd"));
    }
    if let Some(d) = &env.program_data {
        out.push(join(d, "chocolatey\\bin\\bw.exe"));
    }
    if let Some(d) = &env.user_profile {
        out.push(join(d, "scoop\\shims\\bw.exe"));
    }
    // Sem repetidos (o Windows não diferencia maiúsculas), mantendo a ordem.
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.to_lowercase()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> BwEnv {
        BwEnv {
            path: r#"C:\Windows\system32;"C:\Tools\";;C:\Users\Ana\bin"#.into(),
            local_app_data: Some(r"C:\Users\Ana\AppData\Local".into()),
            app_data: Some(r"C:\Users\Ana\AppData\Roaming".into()),
            program_data: Some(r"C:\ProgramData".into()),
            user_profile: Some(r"C:\Users\Ana".into()),
            manual: None,
        }
    }

    #[test]
    fn path_entries_are_cleaned_and_try_exe_before_cmd() {
        let c = bw_candidates(&env());
        let i = c.iter().position(|p| p == r"C:\Tools\bw.exe").expect("aspas e barra final removidas");
        assert_eq!(c[i + 1], r"C:\Tools\bw.cmd");
        assert!(c.contains(&r"C:\Users\Ana\bin\bw.exe".to_string()));
        assert!(c.iter().all(|p| !p.contains("\"") && !p.contains(r"\\")), "{c:?}");
    }

    #[test]
    fn manual_choice_comes_first() {
        let mut e = env();
        e.manual = Some(r"D:\Programas\bw.exe".into());
        assert_eq!(bw_candidates(&e)[0], r"D:\Programas\bw.exe");
    }

    #[test]
    fn known_install_locations_are_included() {
        let c = bw_candidates(&env());
        for want in [
            r"C:\Users\Ana\AppData\Local\Microsoft\WinGet\Links\bw.exe",
            r"C:\Users\Ana\AppData\Local\Vitra\bw\bw.exe",
            r"C:\Users\Ana\AppData\Roaming\npm\bw.cmd",
            r"C:\ProgramData\chocolatey\bin\bw.exe",
            r"C:\Users\Ana\scoop\shims\bw.exe",
        ] {
            assert!(c.contains(&want.to_string()), "faltou {want}");
        }
    }

    #[test]
    fn missing_environment_variables_are_skipped() {
        let c = bw_candidates(&BwEnv { path: r"C:\A".into(), ..Default::default() });
        assert_eq!(c, vec![r"C:\A\bw.exe".to_string(), r"C:\A\bw.cmd".to_string()]);
    }

    #[test]
    fn duplicates_are_removed_keeping_order() {
        let mut e = env();
        e.path = r"C:\X;C:\X\;c:\x".into();
        let c = bw_candidates(&e);
        assert_eq!(c.iter().filter(|p| p.eq_ignore_ascii_case(r"C:\X\bw.exe")).count(), 1);
    }
}
