# Vitra — Desinstalar sem sobras: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Criar a aba **Desinstalar**: listar os programas, rodar o desinstalador oficial, achar as sobras, deixar o dono conferir e mandar o que ele marcou para a Lixeira (registro com backup).

**Architecture:** As regras ficam em `vitra-core`, em Rust puro e testável em qualquer sistema:
- `uninstall.rs`: interpretar as entradas do registro e o comando de desinstalação;
- `leftovers.rs`: proteção de caminhos, confiança e montagem das sobras a partir do que foi visto no disco e no registro.

O Windows fica em `src-tauri/src/win/uninstall.rs`:
- listar (registro e `Get-AppxPackage`);
- rodar o desinstalador e esperar;
- varrer as pastas candidatas;
- apagar (Lixeira e `reg`).

O modo `--cleanup` roda as remoções que pedem administrador. O frontend nunca manda caminhos, só ids da última varredura.

**Spec:** `docs/superpowers/specs/2026-11-28-vitra-desinstalar-design.md`

## Global Constraints

- Nada é apagado sem estar marcado pelo dono, e o backend revalida cada item com `is_protected` antes de apagar.
- Arquivos vão para a Lixeira; chaves do registro são exportadas para `%LOCALAPPDATA%\Vitra\backups\<data>-<programa>.reg` antes de serem apagadas.
- "Com certeza" vem marcada e "talvez" vem desmarcada.
- Interface em pt-BR, no mesmo visual do painel.

## Review Focus

1. **Pasta compartilhada ou pessoal** (`C:\Program Files\Common Files`, `%APPDATA%\Microsoft`, Documentos, raiz `C:\`) nunca vira sobra → `leftovers::protected_*`.
2. **Pasta que contém outro programa instalado** nunca vira sobra → `leftovers::never_contains_other_installs`.
3. **Nome curto ou genérico** ("Go", "App", "Data", "Microsoft") nunca vira sobra → `leftovers::generic_and_short_names_ignored`.
4. **Desinstalador que termina antes do fim** (copia-se para a pasta temporária): o Vitra espera a chave sumir ou o "Já terminei" → teste de UI `UninstallSection › Já terminei procura as sobras`.
5. **O frontend manda um id que não é da última varredura:** recusado → `select_leftovers_rejects_unknown_ids`.

---

### Task 1: `vitra-core::uninstall`

- `#[serde(rename_all="camelCase")] struct InstalledApp { id, name, publisher: Option<String>, version: Option<String>, install_location: Option<String>, uninstall_command: Option<String>, size_kb: Option<u64>, install_date: Option<String>, kind: AppKind /* win32|store */, registry_key: Option<String>, package_full_name: Option<String> }`
- `struct RawUninstallEntry { key: String, display_name, publisher, version, install_location, uninstall_string, quiet_uninstall_string, estimated_size_kb: Option<u32>, install_date, system_component: bool, parent_key_name: Option<String>, release_type: Option<String>, windows_installer: bool }`
- `fn app_from_entry(e: &RawUninstallEntry) -> Option<InstalledApp>`: `None` para componentes do sistema, atualizações (pai ou `ReleaseType` com Update/Hotfix/Security), entradas sem nome e entradas sem desinstalador. O id é `"w:"` + hash da chave. A data `YYYYMMDD` vira `YYYY-MM-DD`.
- `fn dedupe_apps(apps) -> Vec<InstalledApp>`: entradas com mesmo nome e versão viram uma só; ordena por nome.
- `fn split_command(cmd: &str) -> Option<(String, String)>`: separa o executável (com ou sem aspas, ou até o `.exe`) dos argumentos. `MsiExec.exe /I{GUID}` vira `/X{GUID}`.
- Testes: `ignores_system_components_and_updates`, `requires_name_and_uninstaller`, `formats_install_date`, `split_command_quoted_and_unquoted`, `msiexec_install_becomes_uninstall`, `dedupe_same_name_version`.

### Task 2: `vitra-core::leftovers`

- `struct ScanEnv { program_files: Vec<String>, program_data, app_data, local_app_data, local_low, start_menus: Vec<String>, desktops: Vec<String>, user_profile, windows_dir }` (texto estilo Windows).
- `fn is_protected(path: &str, env: &ScanEnv) -> bool`: verdadeiro para as raízes da `ScanEnv`, raízes de disco, qualquer coisa dentro da pasta do Windows, `Common Files`, `Microsoft`, `Windows`, `Packages` (direto na raiz) e as pastas pessoais (`Documents`, `Desktop`, `Pictures`, `Videos`, `Music`, `Downloads`, `OneDrive`, `Saved Games`) e o próprio perfil. Sem diferenciar maiúsculas; aceita `/` e `\`.
- `fn name_keys(app: &InstalledApp) -> Vec<String>`: nome normalizado (minúsculas, sem acentos e pontuação), também sem versão (`v1.2`, `1.2.3`) e sem `(x64)`/`64-bit`.
- `enum Confidence { Certain, Maybe }`; `enum LeftoverKind { Folder, Shortcut, Registry }`
- `#[serde(rename_all="camelCase")] struct Leftover { id, kind, path, size_bytes: u64, confidence, needs_admin: bool }`
- `fn classify_folder(name: &str, parent_is_publisher_dir: bool, app: &InstalledApp) -> Option<Confidence>`
- `fn find_leftovers(app, env, seen_dirs: &[SeenDir { path, size_bytes, child_names: Vec<String> }], seen_keys: &[String], other_install_locations: &[String]) -> Vec<Leftover>`: aplica as regras do spec. A pasta de instalação existente entra como `Certain`. A chave `Uninstall` que ficou entra como `Certain`. Atalhos `.lnk` com o nome entram como `Certain`. `needs_admin` vale para Program Files, ProgramData e HKLM. O id é `"l:"` + hash do caminho.
- `fn select_leftovers(scan: &[Leftover], ids: &[String]) -> Result<Vec<Leftover>, String>`: só ids da varredura; qualquer outro → "Item desconhecido. Faça a varredura de novo."
- `fn format_size(bytes) -> String` ("1,5 GB", "320 MB", "12 KB")
- Testes: os 5 do Review Focus, mais `exact_name_is_certain`, `publisher_subfolder_is_certain`, `similar_name_is_maybe`, `install_location_and_uninstall_key_are_certain`, `admin_needed_for_program_files_and_hklm`, `format_size_pt_br`.

### Task 3: Windows (`src-tauri/src/win/uninstall.rs`) + comandos + `--cleanup`

- `list_installed() -> Vec<InstalledApp>`: registro com `RegEnumKeyExW` e `RegGetValueW`, mais PowerShell `Get-AppxPackage | Where {-not $_.IsFramework -and $_.SignatureKind -eq 'Store'}`.
- `run_uninstaller(app) -> Result<(), String>`: `ShellExecuteExW` com `SEE_MASK_NOCLOSEPROCESS`, esperando o processo; para a Store, `Remove-AppxPackage`.
- `still_installed(app) -> bool`: a chave ou o pacote ainda existe.
- `scan(app, others) -> Vec<Leftover>`: lista as pastas filhas das raízes (1 nível, mais 2 para `Empresa\Programa`) com o tamanho somado, os atalhos e as chaves candidatas (`RegOpenKeyExW`). Depois chama `find_leftovers`.
- `delete(items, backup_dir) -> Vec<(id, Result<(), String>)>`: revalida `is_protected`; pastas e atalhos com `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO|FOF_NOCONFIRMATION|FOF_NOERRORUI|FOF_SILENT)`; registro com `reg export` e `reg delete /f`. Itens com `needs_admin` vão para um JSON em `%TEMP%`, rodados com `vitra.exe --cleanup <json> <resultado>` via `ShellExecuteExW("runas")`, esperando o resultado.
- `main.rs`: se `args[1] == "--cleanup"`, executa a remoção e sai, sem abrir janela.
- Comandos: `uninstall_list`, `uninstall_run(id)`, `uninstall_status(id) -> bool`, `uninstall_scan(id) -> Vec<Leftover>`, `uninstall_delete(id, leftover_ids) -> DeleteSummary { freed_bytes, failed: Vec<(path, motivo)>, backup_dir }`. O estado guarda a última lista e a última varredura.
- Verificação: `cargo clippy -p vitra --target x86_64-pc-windows-msvc --tests` limpo.

### Task 4: Interface (`src/panel/UninstallSection.tsx`)

- Etapas: `lista` → `desinstalando` → `conferir` → (próximo selecionado) → `resumo`.
- Testes: `lista com busca e seleção`, `Desinstalar selecionados chama onRun do primeiro`, `Já terminei procura as sobras`, `sobras com certeza vêm marcadas e talvez desmarcadas`, `Mover para a Lixeira manda só os ids marcados`, `Pular vai para o próximo`, `resumo mostra espaço liberado e falhas`.

### Task 5: Teste no Windows de verdade (CI)

- Teste de integração (`#[ignore]`):
  1. cria um "programa falso" (`VitraTesteFalso`): a chave `HKCU\…\Uninstall\VitraTesteFalso`, com `UninstallString = cmd /c exit 0` e `InstallLocation` em `%LOCALAPPDATA%\Programs\VitraTesteFalso`;
  2. cria pastas em `%APPDATA%\VitraTesteFalso`, um atalho no Menu Iniciar e a chave `HKCU\Software\VitraTesteFalso`;
  3. cria uma pasta vizinha `%APPDATA%\VitraTesteFalsoNaoMexa`, que não pode ser tocada;
  4. lista e confere que o falso aparece; varre e confere as sobras e a confiança; apaga e confere que tudo sumiu menos a vizinha, e que o backup `.reg` existe.
- README, CHANGELOG e versão 0.2.0.
