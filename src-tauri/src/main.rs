// Sem janela de console no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `vitra.exe --cleanup <itens> <resultado>`: a cópia aberta como administrador
    // para apagar sobras protegidas. Apaga, responde e sai, sem abrir janela.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--cleanup") {
        std::process::exit(vitra_lib::cleanup_main(&args[2..]));
    }
    vitra_lib::run()
}
