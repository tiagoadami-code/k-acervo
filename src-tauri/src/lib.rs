//! Núcleo do K-Acervo: liga as telas ao catálogo e à varredura de pastas.

mod catalogo;
mod varredura;

use rusqlite::Connection;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};

/// Catálogo aberto, compartilhado entre as funções chamadas pela tela.
struct Estado {
    conn: Arc<Mutex<Connection>>,
    arquivo: PathBuf,
}

#[derive(Serialize)]
struct InfoCatalogo {
    arquivo: String,
    total_documentos: i64,
}

/// Devolve a versão do aplicativo, lida do Cargo.toml na compilação.
#[tauri::command]
fn versao_app() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
fn info_catalogo(estado: State<'_, Estado>) -> Result<InfoCatalogo, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    Ok(InfoCatalogo {
        arquivo: estado.arquivo.display().to_string(),
        total_documentos: catalogo::total_documentos(&conn).map_err(|e| e.to_string())?,
    })
}

/// Varre a pasta em segundo plano, enviando o andamento à tela pelo evento "varredura-progresso".
#[tauri::command]
async fn varrer_pasta(
    app: tauri::AppHandle,
    estado: State<'_, Estado>,
    pasta: String,
) -> Result<varredura::Resumo, String> {
    let conn = estado.conn.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut conn = conn.lock().map_err(|e| e.to_string())?;
        let mut ultimo_aviso = Instant::now() - Duration::from_secs(1);
        varredura::varrer(&mut conn, std::path::Path::new(&pasta), |p| {
            // No máximo 5 avisos por segundo, para não sobrecarregar a tela.
            if ultimo_aviso.elapsed() >= Duration::from_millis(200) {
                ultimo_aviso = Instant::now();
                let _ = app.emit("varredura-progresso", p);
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn listar_documentos(
    estado: State<'_, Estado>,
    pasta: String,
    limite: i64,
) -> Result<Vec<catalogo::DocumentoListado>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let prefixo = varredura::prefixo_da_pasta(&pasta);
    catalogo::listar_documentos(&conn, &prefixo, limite).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // O catálogo fica na pasta de dados do aplicativo
            // (no Windows: %APPDATA%\br.com.tadami.kacervo\catalogo.db).
            let pasta_dados = app.path().app_data_dir()?;
            std::fs::create_dir_all(&pasta_dados)?;
            let arquivo = pasta_dados.join("catalogo.db");
            let conn = catalogo::abrir(&arquivo)?;
            app.manage(Estado { conn: Arc::new(Mutex::new(conn)), arquivo });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            versao_app,
            info_catalogo,
            varrer_pasta,
            listar_documentos
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o K-Acervo");
}
