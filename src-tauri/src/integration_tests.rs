//! Testes de integração com o Windows de verdade (rodam no CI, em `windows-latest`).
//! Marcados `#[ignore]`: rode com `cargo test -p vitra --lib -- --ignored --test-threads=1`.
//! Os do Everything e do Bitwarden precisam deles instalados (o CI instala).

use std::time::{Duration, Instant};

use vitra_core::items::launch_error_message;
use vitra_core::vault::{classify_login_error, parse_status, LoginError, VaultStatus};

use crate::{bw, win};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[test]
#[ignore]
fn discover_lists_installed_apps_without_junk() {
    let apps = win::discover();
    println!("{} apps encontrados; primeiros: {:?}", apps.len(), apps.iter().take(8).map(|a| &a.name).collect::<Vec<_>>());
    assert!(!apps.is_empty(), "nenhum app encontrado em shell:AppsFolder");
    assert!(apps.iter().all(|a| a.target.starts_with("shell:AppsFolder\\")));
    assert!(apps.iter().all(|a| !vitra_core::items::is_junk(&a.name)));
}

#[test]
#[ignore]
fn icons_are_real_pngs() {
    let apps = win::discover();
    let found = apps.iter().take(20).filter_map(|a| win::icon_png(&a.target, 64)).collect::<Vec<_>>();
    println!("{} de {} ícones extraídos", found.len(), apps.len().min(20));
    assert!(!found.is_empty(), "nenhum ícone extraído");
    assert!(found.iter().all(|png| png.starts_with(&PNG_MAGIC)));
    // Também de um caminho comum do sistema.
    let notepad = win::icon_png("C:\\Windows\\System32\\notepad.exe", 64).expect("ícone do notepad");
    assert!(notepad.starts_with(&PNG_MAGIC));
}

#[test]
#[ignore]
fn opening_missing_file_gives_friendly_message_without_dialog() {
    let err = win::open("C:\\nao\\existe\\vitra-teste.exe", "", false).unwrap_err();
    assert_eq!(Some(err), launch_error_message(2));
}

#[test]
#[ignore]
fn empty_recycle_bin_succeeds() {
    win::run_system(vitra_core::system::SystemCommand::EmptyRecycleBin).expect("esvaziar lixeira");
}

#[test]
#[ignore]
fn everything_finds_a_real_file() {
    let dll = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join("Everything64.dll");
    let ev = win::everything::Everything::load(&dll).expect("carregar Everything64.dll");
    assert!(win::everything::installed(), "Everything.exe não encontrado");
    // O Everything leva alguns segundos para abrir e indexar.
    let deadline = Instant::now() + Duration::from_secs(120);
    let hits = loop {
        if ev.probe().is_none() {
            if let Ok(hits) = ev.search("notepad.exe", 20) {
                if !hits.is_empty() {
                    break hits;
                }
            }
        }
        assert!(Instant::now() < deadline, "o Everything não respondeu em 2 min (probe = {:?})", ev.probe());
        std::thread::sleep(Duration::from_secs(2));
    };
    println!("{:?}", hits.iter().take(5).map(|h| &h.path).collect::<Vec<_>>());
    assert!(hits.iter().any(|h| h.path.to_lowercase().ends_with("notepad.exe") && !h.is_dir));
    assert!(hits.iter().all(|h| !h.path.contains("\\WinSxS\\")), "cópias internas do Windows deveriam ficar de fora");
}

#[test]
#[ignore]
fn autostart_registers_only_for_current_user() {
    crate::autostart::set(true).expect("ligar");
    assert!(crate::autostart::is_enabled());
    let hkcu = std::process::Command::new("reg")
        .args(["query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "Vitra"])
        .output()
        .unwrap();
    assert!(hkcu.status.success(), "não está em HKCU");
    let hklm = std::process::Command::new("reg")
        .args(["query", "HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "Vitra"])
        .output()
        .unwrap();
    assert!(!hklm.status.success(), "não deveria estar em HKLM");
    crate::autostart::set(false).expect("desligar");
    assert!(!crate::autostart::is_enabled());
}

#[test]
#[ignore]
fn bitwarden_cli_status_is_understood() {
    assert!(bw::find().is_some(), "bw não encontrado");
    let out = bw::run(&["status"], None, None).expect("bw status");
    println!("bw status: {out}");
    let (status, _) = parse_status(&out).expect("status do bw não reconhecido");
    assert_eq!(status, VaultStatus::Unauthenticated);
}

#[test]
#[ignore]
fn bitwarden_wrong_password_message_is_recognised() {
    let err = bw::run(
        &["login", "vitra-teste-inexistente@example.com", "--passwordenv", bw::password_env(), "--raw"],
        None,
        Some("senha-errada-de-teste"),
    )
    .unwrap_err();
    let kind = classify_login_error(&err);
    println!("bw login (senha errada): {err:?} → {kind:?}");
    // O Bitwarden pode exigir captcha/novo dispositivo para contas desconhecidas; o que
    // importa é não cair na mensagem genérica.
    assert!(
        matches!(kind, LoginError::WrongPassword | LoginError::NewDevice | LoginError::TwoFactorRequired),
        "texto da CLI não reconhecido: {err}"
    );
}

// ------------------------------------------------------------ desinstalar

const FAKE: &str = "VitraTesteFalso";
const FAKE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\VitraTesteFalso";

fn reg(args: &[&str]) {
    let out = std::process::Command::new("reg.exe").args(args).output().expect("reg.exe");
    assert!(out.status.success(), "reg {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write_file(path: &std::path::Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"vitra").unwrap();
}

/// Um "programa falso" completo: chave de desinstalação, pasta de instalação,
/// dados no AppData e no ProgramData, atalho e chave própria no registro —
/// e uma pasta vizinha de nome parecido que **não** pode ser apagada.
#[test]
#[ignore]
fn uninstall_fake_app_removes_only_its_leftovers() {
    use std::path::PathBuf;
    use vitra_core::leftovers::{Confidence, LeftoverKind};
    use win::uninstall as w;

    let env = |n: &str| PathBuf::from(std::env::var(n).unwrap());
    let install = env("LOCALAPPDATA").join("Programs").join(FAKE);
    let roaming = env("APPDATA").join(FAKE);
    let neighbour = env("APPDATA").join(format!("{FAKE}NaoMexa"));
    let unrelated = env("APPDATA").join("VitraOutraCoisa");
    let machine = env("ProgramData").join(FAKE);
    let shortcut = env("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{FAKE}.lnk"));
    let own_key = format!(r"HKCU\Software\{FAKE}");
    let backups = std::env::temp_dir().join("vitra-teste-backups");
    let _ = std::fs::remove_dir_all(&backups);

    write_file(&install.join("app.exe"));
    write_file(&roaming.join("config.json"));
    write_file(&neighbour.join("guardar.txt"));
    write_file(&unrelated.join("guardar.txt"));
    write_file(&machine.join("cache.bin"));
    write_file(&shortcut);
    reg(&["add", &own_key, "/v", "Tema", "/d", "escuro", "/f"]);
    reg(&["add", FAKE_KEY, "/v", "DisplayName", "/d", FAKE, "/f"]);
    reg(&["add", FAKE_KEY, "/v", "Publisher", "/d", "Vitra Testes", "/f"]);
    reg(&["add", FAKE_KEY, "/v", "InstallLocation", "/d", &install.display().to_string(), "/f"]);
    // O "desinstalador" apaga só a própria chave (como um desinstalador que deixa sobras).
    reg(&["add", FAKE_KEY, "/v", "UninstallString", "/d", &format!(r#"cmd.exe /c reg delete "{FAKE_KEY}" /f"#), "/f"]);

    // 1. Aparece na lista.
    let apps = w::list_installed();
    println!("{} programas instalados", apps.len());
    let fake = apps.iter().find(|a| a.name == FAKE).expect("programa falso na lista").clone();
    assert!(w::still_installed(&fake));

    // 2. Desinstalador oficial roda e a chave some.
    w::run_uninstaller(&fake).expect("rodar desinstalador");
    let start = Instant::now();
    while w::still_installed(&fake) && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(!w::still_installed(&fake), "a chave de desinstalação continuou lá");

    // 3. Sobras: as do programa "com certeza"; a vizinha só "talvez"; a outra, nada.
    let (scan_env, found) = w::scan(&fake, &apps, false);
    for l in &found {
        println!("sobra: {:?} {:?} admin={} {} ({} bytes)", l.kind, l.confidence, l.needs_admin, l.path, l.size_bytes);
    }
    let get = |p: &std::path::Path| found.iter().find(|l| l.path.eq_ignore_ascii_case(&p.display().to_string()));
    for p in [&install, &roaming, &machine, &shortcut] {
        assert_eq!(get(p).map(|l| l.confidence), Some(Confidence::Certain), "{}", p.display());
    }
    assert_eq!(get(&neighbour).map(|l| l.confidence), Some(Confidence::Maybe));
    assert!(get(&unrelated).is_none());
    let key = found.iter().find(|l| l.kind == LeftoverKind::Registry && l.path.eq_ignore_ascii_case(&own_key));
    assert_eq!(key.map(|l| l.confidence), Some(Confidence::Certain), "chave própria");
    assert!(get(&machine).unwrap().needs_admin);
    assert!(!get(&roaming).unwrap().needs_admin);

    // 4. Apaga só o "com certeza": o que não pede administrador aqui; o resto como a cópia de administrador faria.
    let certain: Vec<_> = found.iter().filter(|l| l.confidence == Confidence::Certain).cloned().collect();
    let (admin, here): (Vec<_>, Vec<_>) = certain.into_iter().partition(|l| l.needs_admin);
    for (id, r) in w::delete_here(&here, &scan_env, &backups, FAKE) {
        assert!(r.is_ok(), "{id}: {r:?}");
    }
    // A cópia de administrador só escreve o resultado na pasta do Vitra.
    let cleanup_dir = env("LOCALAPPDATA").join(r"Vitra\cleanup");
    std::fs::create_dir_all(&cleanup_dir).unwrap();
    let result_file = cleanup_dir.join("teste.json");
    let _ = std::fs::remove_file(&result_file);
    assert_eq!(w::cleanup_main(&w::cleanup_payload(&admin, FAKE), &std::env::temp_dir().join("x.json").display().to_string()), 3);
    let payload = w::cleanup_payload(&admin, FAKE);
    assert_eq!(w::cleanup_main(&payload, &result_file.display().to_string()), 0);
    let admin_results: Vec<(String, Option<String>)> =
        serde_json::from_str(&std::fs::read_to_string(&result_file).unwrap()).unwrap();
    assert!(admin_results.iter().all(|(_, e)| e.is_none()), "{admin_results:?}");

    for p in [&install, &roaming, &machine, &shortcut] {
        assert!(!p.exists(), "não apagou {}", p.display());
    }
    assert!(!w::key_exists(&own_key), "a chave própria continuou");
    assert!(neighbour.join("guardar.txt").exists(), "apagou a pasta vizinha!");
    assert!(unrelated.join("guardar.txt").exists(), "apagou outra pasta!");
    let reg_backups: Vec<_> = std::fs::read_dir(&backups).unwrap().flatten().collect();
    assert!(reg_backups.iter().any(|e| e.file_name().to_string_lossy().ends_with(".reg")), "sem backup .reg");
    // A cópia de administrador recusa o perfil do usuário, mesmo se pedirem.
    let mut in_profile = found.iter().find(|l| !l.needs_admin && l.kind == LeftoverKind::Folder).unwrap().clone();
    write_file(&neighbour.join("guardar.txt"));
    in_profile.path = neighbour.display().to_string();
    let _ = std::fs::remove_file(&result_file);
    assert_eq!(w::cleanup_main(&w::cleanup_payload(&[in_profile], FAKE), &result_file.display().to_string()), 0);
    assert!(neighbour.join("guardar.txt").exists(), "a cópia de administrador apagou algo do perfil!");

    // 5. Um id inventado nunca passa; e um caminho protegido nunca é apagado.
    assert!(vitra_core::leftovers::select_leftovers(&found, &["l:inventado".into()]).is_err());
    let mut evil = found[0].clone();
    evil.path = env("APPDATA").display().to_string();
    let r = w::delete_here(&[evil], &scan_env, &backups, FAKE);
    assert!(r[0].1.is_err());
    assert!(env("APPDATA").exists());

    let _ = std::fs::remove_dir_all(&neighbour);
    let _ = std::fs::remove_dir_all(&unrelated);
}
