//! Núcleo do K-Acervo.
//!
//! Por enquanto só abre a janela e informa a versão. As próximas etapas da
//! Fase 1 acrescentam aqui a varredura de pastas, o catálogo e a busca.

/// Devolve a versão do aplicativo, lida do Cargo.toml na compilação.
#[tauri::command]
fn versao_app() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![versao_app])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o K-Acervo");
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn versao_nao_vazia() {
        assert!(!versao_app().is_empty());
    }
}
