//! Núcleo do K-Acervo: liga as telas ao catálogo, à varredura, ao vigia e aos esquemas.

mod busca;
mod cadastro;
mod catalogo;
mod conteudo;
mod entrada;
mod esquema;
mod ficha;
mod gabinete;
mod gavetas;
mod navegacao;
mod nomes_antigos;
mod operacao;
mod tolerancia;
mod previa;
mod varredura;
mod vigia;
mod visao;

use rusqlite::Connection;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};

/// Catálogo aberto, compartilhado entre as funções chamadas pela tela.
///
/// Uma varredura ocupa o catálogo até terminar. Por isso, toda função que o usa é
/// `command(async)`: ela espera fora da thread da janela, que continua respondendo (inclusive
/// ao botão "Parar varredura").
struct Estado {
    conn: Arc<Mutex<Connection>>,
    arquivo: PathBuf,
    vigia: vigia::Vigia,
    esquemas: Arc<gabinete::Esquemas>,
    leitor: conteudo::Leitor,
    /// Botão "Parar varredura".
    parada: varredura::Parada,
    /// O PDFium, compartilhado entre a leitura do conteúdo e a pré-visualização.
    pdf: Arc<conteudo::LeitorPdf>,
}

#[derive(Serialize)]
struct PastaVigiada {
    caminho: String,
    total_documentos: i64,
    /// "vigiando", "erro" ou "parada".
    situacao: &'static str,
    erro: Option<String>,
    /// Nome do gabinete, se a pasta tem esquema.
    gabinete: Option<String>,
    /// Nome da gaveta no esquema (ex.: "Cliente"), se o gabinete tem gavetas.
    nome_gaveta: Option<String>,
    erro_esquema: Option<String>,
    /// Aviso sobre o esquema (ex.: a pasta vigiada parece ser uma gaveta).
    aviso_esquema: Option<String>,
    /// Documentos por situação perante o esquema (no_padrao, fora_do_padrao...).
    situacoes: std::collections::BTreeMap<String, i64>,
}

#[derive(Serialize)]
struct ModeloEsquema {
    codigo: &'static str,
    nome: &'static str,
}

#[derive(Serialize)]
struct InfoCatalogo {
    arquivo: String,
    total_documentos: i64,
    /// Leitura do conteúdo (texto dos documentos).
    conteudo: conteudo::InfoConteudo,
    /// Se o leitor de PDF não carregou, o motivo.
    falha_pdf: Option<String>,
}

/// Devolve a versão do aplicativo, lida do Cargo.toml na compilação.
#[tauri::command]
fn versao_app() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command(async)]
fn info_catalogo(estado: State<'_, Estado>) -> Result<InfoCatalogo, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    Ok(InfoCatalogo {
        arquivo: estado.arquivo.display().to_string(),
        total_documentos: catalogo::total_documentos(&conn).map_err(|e| e.to_string())?,
        conteudo: conteudo::info(&conn).map_err(|e| e.to_string())?,
        falha_pdf: estado.leitor.falha(),
    })
}

#[tauri::command(async)]
fn listar_pastas_vigiadas(estado: State<'_, Estado>) -> Result<Vec<PastaVigiada>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let pastas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    pastas
        .into_iter()
        .map(|caminho| {
            let total = catalogo::total_na_pasta(&conn, &varredura::prefixo_da_pasta(&caminho))
                .map_err(|e| e.to_string())?;
            let (situacao, erro) = match estado.vigia.situacao(std::path::Path::new(&caminho)) {
                Some(None) => ("vigiando", None),
                Some(Some(e)) => ("erro", Some(e)),
                None => ("parada", None),
            };
            let raiz = std::path::Path::new(&caminho);
            let nome_gaveta = match estado.esquemas.obter(raiz) {
                gabinete::EstadoEsquema::Carregado(e) => e.nome_gaveta().map(str::to_string),
                _ => None,
            };
            let (gabinete, erro_esquema, aviso_esquema) = match estado.esquemas.obter(raiz) {
                gabinete::EstadoEsquema::Sem => (None, None, None),
                gabinete::EstadoEsquema::Carregado(e) => {
                    (Some(e.nome().to_string()), None, e.aviso_raiz(raiz))
                }
                gabinete::EstadoEsquema::ComErro(e) => (None, Some(e), None),
            };
            let situacoes =
                catalogo::contagem_situacoes(&conn, &varredura::prefixo_da_pasta(&caminho))
                    .map_err(|e| e.to_string())?;
            Ok(PastaVigiada {
                caminho,
                total_documentos: total,
                situacao,
                erro,
                gabinete,
                nome_gaveta,
                erro_esquema,
                aviso_esquema,
                situacoes,
            })
        })
        .collect()
}

/// Inclui uma pasta na lista de vigiadas, começa a vigiá-la e faz a primeira varredura.
#[tauri::command]
async fn adicionar_pasta(
    app: tauri::AppHandle,
    estado: State<'_, Estado>,
    pasta: String,
) -> Result<varredura::Resumo, String> {
    // Desde já: um pedido de parada vale mesmo enquanto esta pasta espera a vez.
    let parar = estado.parada.acompanhar();
    let nova = std::path::absolute(&pasta).map_err(|e| e.to_string())?;
    if !nova.is_dir() {
        return Err(format!("A pasta não existe: {}", nova.display()));
    }
    let nova_txt = nova.to_str().ok_or("Nome de pasta inválido")?.to_string();
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        for existente in catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())? {
            let existente_p = std::path::Path::new(&existente);
            if nova == existente_p {
                return Err("Esta pasta já está sendo vigiada.".into());
            }
            if nova.starts_with(existente_p) {
                return Err(format!("Esta pasta já está dentro de uma pasta vigiada: {existente}"));
            }
            if existente_p.starts_with(&nova) {
                return Err(format!(
                    "Esta pasta contém uma pasta já vigiada ({existente}). \
                     Pare de vigiar aquela antes de incluir esta."
                ));
            }
        }
        catalogo::adicionar_pasta_vigiada(&conn, &nova_txt).map_err(|e| e.to_string())?;
    }
    // Vigiar antes de varrer: o que mudar durante a varredura gera uma atualização depois.
    let _ = estado.vigia.vigiar(&nova);
    varrer_em_segundo_plano(app, &estado, nova_txt, parar).await
}

#[tauri::command(async)]
fn remover_pasta(estado: State<'_, Estado>, pasta: String) -> Result<(), String> {
    estado.vigia.parar(std::path::Path::new(&pasta));
    estado.esquemas.esquecer(std::path::Path::new(&pasta));
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    catalogo::remover_pasta_vigiada(&conn, &pasta).map_err(|e| e.to_string())
}

#[tauri::command]
async fn varrer_pasta(
    app: tauri::AppHandle,
    estado: State<'_, Estado>,
    pasta: String,
) -> Result<varredura::Resumo, String> {
    let parar = estado.parada.acompanhar();
    varrer_em_segundo_plano(app, &estado, pasta, parar).await
}

/// Varre a pasta em segundo plano, enviando o andamento à tela pelo evento "varredura-progresso".
/// Depois, relê o esquema e refaz as fichas automáticas da pasta inteira.
async fn varrer_em_segundo_plano(
    app: tauri::AppHandle,
    estado: &Estado,
    pasta: String,
    parar: impl Fn() -> bool + Send + 'static,
) -> Result<varredura::Resumo, String> {
    let conn = estado.conn.clone();
    let esquemas = estado.esquemas.clone();
    let leitor = estado.leitor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut conn = conn.lock().map_err(|e| e.to_string())?;
        let pedidos = [(PathBuf::from(&pasta), Vec::new())];
        let progresso = avisar_progresso(app, "varredura-progresso");
        let resumo = varredura::varrer_varias(&mut conn, &pedidos, progresso, &parar)?.remove(0);
        let estado_esquema = esquemas.recarregar(std::path::Path::new(&resumo.pasta));
        gabinete::atualizar_fichas(&mut conn, std::path::Path::new(&resumo.pasta), &estado_esquema, None)?;
        leitor.avisar();
        Ok(resumo)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Envia o andamento da varredura à tela, no máximo 5 vezes por segundo.
fn avisar_progresso(
    app: tauri::AppHandle,
    evento: &'static str,
) -> impl Fn(&varredura::Progresso) + Send + 'static {
    let ultimo_aviso = std::cell::Cell::new(Instant::now());
    move |p| {
        if ultimo_aviso.get().elapsed() >= Duration::from_millis(200) {
            ultimo_aviso.set(Instant::now());
            let _ = app.emit(evento, p);
        }
    }
}

/// Para a varredura em andamento. O que já foi lido fica no catálogo. Não usa o catálogo (que
/// está ocupado pela varredura), por isso responde na hora.
#[tauri::command]
fn parar_varredura(estado: State<'_, Estado>) {
    estado.parada.pedir();
}

#[tauri::command(async)]
fn listar_documentos(
    estado: State<'_, Estado>,
    pasta: String,
    situacao: Option<String>,
    limite: i64,
) -> Result<Vec<catalogo::DocumentoListado>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let prefixo = varredura::prefixo_da_pasta(&pasta);
    catalogo::listar_documentos(&conn, &prefixo, situacao.as_deref(), limite)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn modelos_esquema() -> Vec<ModeloEsquema> {
    let mut m: Vec<ModeloEsquema> =
        esquema::MODELOS.iter().map(|(codigo, nome, _)| ModeloEsquema { codigo, nome }).collect();
    esquema::ordenar_para_lista(&mut m, |x| x.nome);
    m
}

/// Aviso a mostrar antes de aplicar o modelo na pasta (ex.: a pasta parece ser uma gaveta).
#[tauri::command]
fn aviso_modelo_esquema(pasta: String, modelo: String) -> Option<String> {
    let (_, _, texto) = esquema::MODELOS.iter().find(|(c, _, _)| *c == modelo)?;
    esquema::EsquemaCompilado::de_texto(texto).ok()?.aviso_raiz(std::path::Path::new(&pasta))
}

/// Cria o arquivo de esquema na pasta vigiada a partir de um modelo (a tela pede confirmação
/// antes) e refaz as fichas. Nunca substitui um esquema existente.
#[tauri::command(async)]
fn aplicar_modelo_esquema(
    estado: State<'_, Estado>,
    pasta: String,
    modelo: String,
) -> Result<(), String> {
    let (_, _, texto) = esquema::MODELOS
        .iter()
        .find(|(c, _, _)| *c == modelo)
        .ok_or("Modelo de esquema desconhecido")?;
    let raiz = std::path::Path::new(&pasta);
    gabinete::criar_esquema(raiz, texto)?;
    reler_esquema(estado, pasta)
}

/// Nomes dos detalhes e dos tipos de arquivo do esquema da pasta (para a tela).
#[tauri::command(async)]
fn rotulos_esquema(estado: State<'_, Estado>, pasta: String) -> Option<esquema::Rotulos> {
    match estado.esquemas.obter(std::path::Path::new(&pasta)) {
        gabinete::EstadoEsquema::Carregado(e) => Some(e.rotulos()),
        _ => None,
    }
}

/// Pasta (na pasta de dados do app) onde ficam as cópias anteriores dos esquemas.
fn pasta_copias(estado: &Estado) -> PathBuf {
    estado
        .arquivo
        .parent()
        .map(|p| p.join("esquemas_anteriores"))
        .unwrap_or_else(|| PathBuf::from("esquemas_anteriores"))
}

/// Detalhes e tipos de arquivo do esquema da pasta, com a contagem de uso de cada valor.
#[tauri::command(async)]
fn ler_cadastro(estado: State<'_, Estado>, pasta: String) -> Result<cadastro::Cadastro, String> {
    let mut c = cadastro::ler_da_pasta(std::path::Path::new(&pasta), &pasta_copias(&estado))?;
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    c.uso = catalogo::contagem_valores(&conn, &varredura::prefixo_da_pasta(&pasta))
        .map_err(|e| e.to_string())?;
    Ok(c)
}

/// Grava o cadastro editado no arquivo de esquema (a tela pede confirmação antes, mostrando a
/// prévia). Com `so_previa`, só devolve a lista de mudanças. Depois de gravar, refaz as fichas.
#[tauri::command(async)]
fn salvar_cadastro(
    estado: State<'_, Estado>,
    pasta: String,
    versao: String,
    cadastro: cadastro::CadastroEditado,
    so_previa: bool,
) -> Result<Vec<String>, String> {
    let raiz = std::path::Path::new(&pasta);
    let mudancas = cadastro::salvar(raiz, &pasta_copias(&estado), &versao, &cadastro, so_previa)?;
    if !so_previa && !mudancas.is_empty() {
        reler_esquema(estado, pasta)?;
    }
    Ok(mudancas)
}

/// Volta o esquema da pasta para a versão anterior à última gravação e refaz as fichas.
#[tauri::command(async)]
fn desfazer_cadastro(estado: State<'_, Estado>, pasta: String) -> Result<(), String> {
    cadastro::desfazer(std::path::Path::new(&pasta), &pasta_copias(&estado))?;
    reler_esquema(estado, pasta)
}

/// Esquema de uma pasta vigiada (raiz de gabinete).
fn esquema_da_raiz(
    estado: &Estado,
    raiz: &str,
) -> Result<std::sync::Arc<esquema::EsquemaCompilado>, String> {
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        conferir_pasta_vigiada(&conn, raiz)?;
    }
    match estado.esquemas.obter(std::path::Path::new(raiz)) {
        gabinete::EstadoEsquema::Carregado(e) => Ok(e),
        gabinete::EstadoEsquema::ComErro(e) => Err(e),
        gabinete::EstadoEsquema::Sem => Err("Esta pasta não tem esquema.".into()),
    }
}

/// Cadastro das gavetas: os identificadores (CNPJ, CPF...) de cada uma.
#[tauri::command(async)]
fn ler_gavetas(estado: State<'_, Estado>, raiz: String) -> Result<gavetas::Cadastro, String> {
    let e = esquema_da_raiz(&estado, &raiz)?;
    gavetas::ler(std::path::Path::new(&raiz), &e)
}

#[tauri::command(async)]
fn salvar_gavetas(
    estado: State<'_, Estado>,
    raiz: String,
    versao: String,
    gavetas: Vec<gavetas::Registro>,
) -> Result<(), String> {
    let e = esquema_da_raiz(&estado, &raiz)?;
    let copias = pasta_copias(&estado).with_file_name("gavetas_anteriores");
    gavetas::salvar(std::path::Path::new(&raiz), &e, &copias, &versao, &gavetas)
}

/// Lê a lista escolhida pela pessoa (CSV) e devolve as linhas para a tela. Nada é gravado.
#[tauri::command(async)]
fn importar_gavetas(
    estado: State<'_, Estado>,
    raiz: String,
    arquivo: String,
) -> Result<Vec<gavetas::Linha>, String> {
    let e = esquema_da_raiz(&estado, &raiz)?;
    let tamanho = std::fs::metadata(&arquivo).map_err(|e| format!("Não foi possível ler a lista: {e}"))?.len();
    if tamanho > 20 * 1024 * 1024 {
        return Err("O arquivo é grande demais para ser uma lista.".into());
    }
    let bytes = std::fs::read(&arquivo).map_err(|e| format!("Não foi possível ler a lista: {e}"))?;
    gavetas::importar(std::path::Path::new(&raiz), &e, &bytes)
}

/// Pasta vigiada (raiz do gabinete) que contém o documento, e o caminho dele.
fn raiz_do_documento(conn: &Connection, documento_id: i64) -> Result<PathBuf, String> {
    let caminho: String = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [documento_id], |l| l.get(0))
        .map_err(|_| "Documento não encontrado no catálogo.".to_string())?;
    catalogo::pastas_vigiadas(conn)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| caminho.starts_with(&varredura::prefixo_da_pasta(p)))
        .map(PathBuf::from)
        .ok_or_else(|| "O documento não está numa pasta vigiada.".to_string())
}

/// Ficha do documento, com todos os detalhes do esquema do gabinete.
#[tauri::command(async)]
fn ler_ficha(estado: State<'_, Estado>, documento_id: i64) -> Result<ficha::Ficha, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let raiz = raiz_do_documento(&conn, documento_id)?;
    match estado.esquemas.obter(&raiz) {
        gabinete::EstadoEsquema::Carregado(e) => ficha::montar(&conn, documento_id, &e),
        gabinete::EstadoEsquema::ComErro(e) => Err(e),
        gabinete::EstadoEsquema::Sem => Err("Esta pasta não tem esquema: aplique um esquema antes \
                                           de editar a ficha."
            .into()),
    }
}

/// Grava as alterações manuais da ficha (só no catálogo; nenhum arquivo é alterado).
#[tauri::command(async)]
fn salvar_ficha(
    estado: State<'_, Estado>,
    documento_id: i64,
    alteracoes: Vec<ficha::Alteracao>,
) -> Result<ficha::Ficha, String> {
    let mut conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let raiz = raiz_do_documento(&conn, documento_id)?;
    let estado_esquema = estado.esquemas.obter(&raiz);
    ficha::salvar(&mut conn, documento_id, &raiz, &estado_esquema, &alteracoes)?;
    match &estado_esquema {
        gabinete::EstadoEsquema::Carregado(e) => ficha::montar(&conn, documento_id, e),
        _ => Err("Esquema indisponível".into()),
    }
}

/// Esquema do gabinete do documento, com a pasta raiz.
fn esquema_do_documento(
    estado: &Estado,
    conn: &Connection,
    documento_id: i64,
) -> Result<(PathBuf, Arc<esquema::EsquemaCompilado>), String> {
    let raiz = raiz_do_documento(conn, documento_id)?;
    match estado.esquemas.obter(&raiz) {
        gabinete::EstadoEsquema::Carregado(e) => Ok((raiz, e)),
        gabinete::EstadoEsquema::ComErro(e) => Err(e),
        gabinete::EstadoEsquema::Sem => Err("Esta pasta não tem esquema.".into()),
    }
}

/// Nome e pasta que o documento deve ter, segundo a ficha. Só mostra: nada é alterado.
#[tauri::command(async)]
fn propor_arquivo(
    estado: State<'_, Estado>,
    documento_id: i64,
) -> Result<operacao::PropostaArquivo, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let (raiz, esquema) = esquema_do_documento(&estado, &conn, documento_id)?;
    operacao::propor(&conn, documento_id, &raiz, &esquema, None, &[])
}

/// Renomeia e move o documento. A tela só chama depois da confirmação da pessoa, com os
/// caminhos que ela viu; se a proposta mudou desde então, nada é feito.
#[tauri::command(async)]
fn renomear_e_mover(
    estado: State<'_, Estado>,
    documento_id: i64,
    caminho_antes: String,
    destino: String,
) -> Result<ficha::Ficha, String> {
    let mut conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let (raiz, esquema) = esquema_do_documento(&estado, &conn, documento_id)?;
    operacao::executar(&mut conn, documento_id, &raiz, &esquema, None, &caminho_antes, &destino)?;
    let estado_esquema = estado.esquemas.obter(&raiz);
    // O arquivo já mudou: uma falha aqui não pode parecer que nada foi feito. A ficha é refeita
    // na próxima varredura.
    let _ = gabinete::atualizar_fichas(&mut conn, &raiz, &estado_esquema, Some(&[documento_id]));
    ficha::montar(&conn, documento_id, &esquema)
}

/// A caixa de entrada de cada gabinete, com os arquivos que esperam ser arquivados.
#[tauri::command(async)]
fn listar_entradas(estado: State<'_, Estado>) -> Result<Vec<entrada::Caixa>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let mut caixas = Vec::new();
    for pasta in catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())? {
        let raiz = PathBuf::from(pasta);
        if let gabinete::EstadoEsquema::Carregado(e) = estado.esquemas.obter(&raiz) {
            caixas.push(entrada::caixa(&conn, &raiz, &e)?);
        }
    }
    Ok(caixas)
}

/// Escreve no esquema do gabinete qual é a pasta da caixa de entrada e a cria, se faltar (a
/// tela pede confirmação antes).
#[tauri::command(async)]
fn definir_caixa_entrada(estado: State<'_, Estado>, raiz: String, pasta: String) -> Result<(), String> {
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        conferir_pasta_vigiada(&conn, &raiz)?;
    }
    let base = std::path::Path::new(&raiz);
    if let gabinete::EstadoEsquema::Carregado(e) = estado.esquemas.obter(base) {
        entrada::conferir_local(&e, &pasta)?;
    }
    cadastro::salvar_caixa_entrada(base, &pasta_copias(&estado), &pasta)?;
    let completa = entrada::juntar(base, &pasta);
    std::fs::create_dir_all(&completa)
        .map_err(|e| format!("Não foi possível criar a pasta {}: {e}", completa.display()))?;
    reler_esquema(estado, raiz)
}

/// Atualiza o esquema pelo modelo que vem com o app. A tela mostra antes as `mudancas`.
#[tauri::command(async)]
fn atualizar_esquema(estado: State<'_, Estado>, raiz: String, mudancas: Vec<String>) -> Result<(), String> {
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        conferir_pasta_vigiada(&conn, &raiz)?;
    }
    cadastro::atualizar_pelo_modelo(std::path::Path::new(&raiz), &pasta_copias(&estado), &mudancas)?;
    reler_esquema(estado, raiz)
}

/// Copia para a caixa de entrada os arquivos escolhidos pela pessoa. Os originais ficam onde estão.
#[tauri::command(async)]
fn adicionar_entrada(
    estado: State<'_, Estado>,
    raiz: String,
    arquivos: Vec<String>,
) -> Result<entrada::Adicao, String> {
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        conferir_pasta_vigiada(&conn, &raiz)?;
    }
    let raiz = PathBuf::from(raiz);
    match estado.esquemas.obter(&raiz) {
        gabinete::EstadoEsquema::Carregado(e) => entrada::adicionar(&raiz, &e, &arquivos),
        _ => Err("O gabinete não tem esquema válido.".into()),
    }
}

/// Abre um arquivo da caixa de entrada: os campos da ficha e o que o nome já diz.
#[tauri::command(async)]
fn abrir_entrada(estado: State<'_, Estado>, documento_id: i64) -> Result<entrada::Aberto, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let (raiz, esquema) = esquema_do_documento(&estado, &conn, documento_id)?;
    entrada::abrir(&conn, documento_id, &raiz, &esquema)
}

/// Nome e pasta para os valores digitados na caixa de entrada. Só mostra: nada é gravado.
#[tauri::command(async)]
fn conferir_entrada(
    estado: State<'_, Estado>,
    documento_id: i64,
    escolha: entrada::Escolha,
) -> Result<entrada::Conferencia, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let (raiz, esquema) = esquema_do_documento(&estado, &conn, documento_id)?;
    entrada::conferir(&conn, documento_id, &raiz, &esquema, &escolha)
}

/// Arquiva: salva a ficha, renomeia e move. A tela só chama depois da confirmação da pessoa.
#[tauri::command(async)]
fn arquivar_entrada(
    estado: State<'_, Estado>,
    documento_id: i64,
    escolha: entrada::Escolha,
    caminho_antes: String,
    destino: String,
) -> Result<(), String> {
    let mut conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let raiz = raiz_do_documento(&conn, documento_id)?;
    let estado_esquema = estado.esquemas.obter(&raiz);
    entrada::arquivar(&mut conn, documento_id, &raiz, &estado_esquema, &escolha, &caminho_antes, &destino)
}

/// Histórico das operações com arquivos, da mais recente para a mais antiga.
#[tauri::command(async)]
fn listar_operacoes(estado: State<'_, Estado>, limite: i64) -> Result<Vec<operacao::Operacao>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    operacao::listar(&conn, limite).map_err(|e| e.to_string())
}

/// Desfaz uma operação do histórico (a tela pede confirmação antes).
#[tauri::command(async)]
fn desfazer_operacao(estado: State<'_, Estado>, operacao_id: i64) -> Result<(), String> {
    let mut conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let vigiadas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    let raiz = operacao::conferir_pasta(&conn, operacao_id, &vigiadas)?;
    let documento = operacao::desfazer(&mut conn, operacao_id)?;
    let estado_esquema = estado.esquemas.obter(&raiz);
    let _ = gabinete::atualizar_fichas(&mut conn, &raiz, &estado_esquema, Some(&[documento]));
    Ok(())
}

/// Troca a pasta vigiada pela pasta acima dela (quando a vigiada é uma gaveta): leva o arquivo
/// de esquema para cima (sem substituir outro) e para de vigiar a pasta. A tela pede confirmação
/// antes e, em seguida, inclui a pasta acima com `adicionar_pasta`. Devolve a pasta acima e um
/// aviso, se o esquema da gaveta ficou onde estava.
#[tauri::command(async)]
fn trocar_pela_pasta_acima(
    estado: State<'_, Estado>,
    pasta: String,
) -> Result<(String, Option<String>), String> {
    let raiz = PathBuf::from(&pasta);
    let acima = raiz.parent().ok_or("A pasta não tem pasta acima.")?.to_path_buf();
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        for existente in catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())? {
            let p = std::path::Path::new(&existente);
            if p != raiz && (acima.starts_with(p) || p.starts_with(&acima)) {
                return Err(format!(
                    "A pasta acima já está ou contém outra pasta vigiada ({existente}). \
                     Pare de vigiar aquela antes."
                ));
            }
        }
    }
    let (acima, resultado) = gabinete::levar_esquema_para_cima(&raiz)?;
    let aviso = match resultado {
        gabinete::EsquemaLevado::PastaAcimaJaTinha => Some(format!(
            "A pasta acima já tinha esquema, e ele foi mantido. O {} que estava na gaveta \
             ficou lá (o app o ignora); você pode apagá-lo pelo Explorador.",
            esquema::ARQUIVO_ESQUEMA
        )),
        _ => None,
    };
    remover_pasta(estado, pasta)?;
    Ok((acima.to_str().ok_or("Nome de pasta inválido")?.to_string(), aviso))
}

#[derive(Serialize)]
struct ResultadoBusca {
    #[serde(flatten)]
    resultado: busca::Resultado,
    /// Nomes dos detalhes e dos tipos de arquivo de todos os gabinetes.
    rotulos: esquema::Rotulos,
    /// Pasta vigiada → nome do gabinete.
    gabinetes: std::collections::BTreeMap<String, String>,
}

/// Busca por nome, ficha e conteúdo em todas as pastas vigiadas (ou numa), com filtros e contagens.
#[tauri::command(async)]
fn buscar(
    estado: State<'_, Estado>,
    filtros: busca::Filtros,
    limite: usize,
) -> Result<ResultadoBusca, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let pastas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    let resultado = busca::buscar_com(&conn, &filtros, &pastas, limite, &tolerancia_dos_esquemas(&estado, &pastas)).map_err(|e| e.to_string())?;
    let mut rotulos = esquema::Rotulos {
        gabinete: String::new(),
        detalhes: Default::default(),
        tipos: Default::default(),
    };
    let mut gabinetes = std::collections::BTreeMap::new();
    for p in &pastas {
        if let gabinete::EstadoEsquema::Carregado(e) = estado.esquemas.obter(std::path::Path::new(p)) {
            let r = e.rotulos();
            for (k, v) in r.detalhes {
                rotulos.detalhes.entry(k).or_insert(v);
            }
            for (k, v) in r.tipos {
                rotulos.tipos.entry(k).or_insert(v);
            }
            gabinetes.insert(p.clone(), r.gabinete);
        }
    }
    Ok(ResultadoBusca { resultado, rotulos, gabinetes })
}

/// Navegação: cada pasta vigiada (gabinete) com as suas gavetas.
#[tauri::command(async)]
fn navegar_raizes(estado: State<'_, Estado>) -> Result<Vec<navegacao::Raiz>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let pastas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    let mut raizes = Vec::new();
    for p in pastas {
        let caminho = std::path::Path::new(&p);
        if !caminho.is_dir() {
            continue;
        }
        let esquema = match estado.esquemas.obter(caminho) {
            gabinete::EstadoEsquema::Carregado(e) => Some(e),
            _ => None,
        };
        raizes.push(navegacao::raiz(&conn, caminho, esquema.as_deref())?);
    }
    Ok(raizes)
}

fn conferir_pasta_vigiada(conn: &Connection, pasta: &str) -> Result<(), String> {
    let vigiadas = catalogo::pastas_vigiadas(conn).map_err(|e| e.to_string())?;
    if navegacao::dentro_das_vigiadas(std::path::Path::new(pasta), &vigiadas) {
        Ok(())
    } else {
        Err("Esta pasta não está dentro de uma pasta vigiada.".into())
    }
}

/// Navegação: pastas logo abaixo de uma pasta.
#[tauri::command(async)]
fn navegar_subpastas(estado: State<'_, Estado>, pasta: String) -> Result<Vec<navegacao::Entrada>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    conferir_pasta_vigiada(&conn, &pasta)?;
    navegacao::subpastas(&conn, std::path::Path::new(&pasta), |_| "pasta")
}

/// Abreviações de todos os gabinetes vigiados, para a busca.
fn tolerancia_dos_esquemas(estado: &Estado, pastas: &[String]) -> tolerancia::Tolerancia {
    let esquemas: Vec<_> = pastas
        .iter()
        .filter_map(|p| match estado.esquemas.obter(std::path::Path::new(p)) {
            gabinete::EstadoEsquema::Carregado(e) => Some(e),
            _ => None,
        })
        .collect();
    tolerancia::Tolerancia::nova(
        esquemas.iter().flat_map(|e| e.esquema.abreviacoes.iter().map(|(s, m)| (s.as_str(), m.as_str()))),
    )
}

/// Mais documentos que isso numa visão não entram na lista da navegação (a busca afunila).
const LIMITE_VISAO: usize = 1000;

#[derive(Serialize)]
struct VisaoComTotal {
    #[serde(flatten)]
    visao: visao::Visao,
    /// Quantos documentos a visão encontra agora.
    total: i64,
}

/// Visões salvas, com quantos documentos cada uma encontra agora.
#[tauri::command]
async fn listar_visoes(estado: State<'_, Estado>) -> Result<Vec<VisaoComTotal>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let pastas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    let tol = tolerancia_dos_esquemas(&estado, &pastas);
    let mut lista = Vec::new();
    for v in visao::listar(&conn).map_err(|e| e.to_string())? {
        let total = busca::buscar_com(&conn, &v.filtros, &pastas, 0, &tol).map(|r| r.total).unwrap_or(0);
        lista.push(VisaoComTotal { visao: v, total });
    }
    Ok(lista)
}

/// Salva a busca como visão (sem `id`: nova; com `id`: altera a existente).
#[tauri::command(async)]
fn salvar_visao(
    estado: State<'_, Estado>,
    id: Option<i64>,
    nome: String,
    filtros: busca::Filtros,
) -> Result<i64, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    visao::salvar(&conn, id, &nome, &filtros)
}

/// Exclui a visão. Só a busca salva some: nenhum documento é tocado.
#[tauri::command(async)]
fn excluir_visao(estado: State<'_, Estado>, id: i64) -> Result<(), String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    visao::excluir(&conn, id).map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ConteudoVisao {
    visao: visao::Visao,
    total: i64,
    arquivos: Vec<navegacao::Arquivo>,
}

/// Navegação: os documentos que a visão encontra (até `LIMITE_VISAO`).
#[tauri::command]
async fn navegar_visao(estado: State<'_, Estado>, id: i64) -> Result<ConteudoVisao, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let v = visao::obter(&conn, id).map_err(|e| e.to_string())?.ok_or("A visão não existe mais.")?;
    let pastas = catalogo::pastas_vigiadas(&conn).map_err(|e| e.to_string())?;
    let r = busca::buscar_com(&conn, &v.filtros, &pastas, LIMITE_VISAO, &tolerancia_dos_esquemas(&estado, &pastas)).map_err(|e| e.to_string())?;
    let itens: Vec<(i64, Option<i64>)> = r.documentos.iter().map(|d| (d.documento.id, d.pagina)).collect();
    let arquivos = navegacao::arquivos_por_id(&conn, &itens).map_err(|e| e.to_string())?;
    Ok(ConteudoVisao { visao: v, total: r.total, arquivos })
}

/// Navegação: documentos que estão direto na pasta.
#[tauri::command(async)]
fn navegar_arquivos(estado: State<'_, Estado>, pasta: String) -> Result<Vec<navegacao::Arquivo>, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    conferir_pasta_vigiada(&conn, &pasta)?;
    navegacao::arquivos(&conn, std::path::Path::new(&pasta)).map_err(|e| e.to_string())
}

/// Abre uma pasta (vigiada) no Explorador de Arquivos.
#[tauri::command(async)]
fn abrir_pasta(estado: State<'_, Estado>, pasta: String) -> Result<(), String> {
    {
        let conn = estado.conn.lock().map_err(|e| e.to_string())?;
        conferir_pasta_vigiada(&conn, &pasta)?;
    }
    tauri_plugin_opener::open_path(&pasta, None::<&str>).map_err(|e| e.to_string())
}

fn caminho_do_documento(estado: &Estado, documento_id: i64) -> Result<PathBuf, String> {
    let conn = estado.conn.lock().map_err(|e| e.to_string())?;
    let caminho: String = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [documento_id], |l| l.get(0))
        .map_err(|_| "Documento não encontrado no catálogo.".to_string())?;
    let caminho = PathBuf::from(caminho);
    if !caminho.exists() {
        return Err(format!("O arquivo não foi encontrado: {}", caminho.display()));
    }
    Ok(caminho)
}

/// Abre o documento no programa padrão do Windows (só leitura pelo app: nada é alterado).
#[tauri::command(async)]
fn abrir_documento(estado: State<'_, Estado>, documento_id: i64) -> Result<(), String> {
    let caminho = caminho_do_documento(&estado, documento_id)?;
    tauri_plugin_opener::open_path(&caminho, None::<&str>).map_err(|e| e.to_string())
}

/// Abre o Explorador na pasta do documento, com ele selecionado.
#[tauri::command(async)]
fn mostrar_na_pasta(estado: State<'_, Estado>, documento_id: i64) -> Result<(), String> {
    let caminho = caminho_do_documento(&estado, documento_id)?;
    tauri_plugin_opener::reveal_item_in_dir(&caminho).map_err(|e| e.to_string())
}

/// Diz se o documento tem pré-visualização (PDF ou imagem) e, no PDF, as páginas.
/// `abrir_da_nuvem`: a pessoa pediu para mostrar um arquivo que está só na nuvem.
#[tauri::command]
async fn info_previa(
    estado: State<'_, Estado>,
    documento_id: i64,
    abrir_da_nuvem: bool,
) -> Result<previa::InfoPrevia, String> {
    let caminho = caminho_do_documento(&estado, documento_id)?;
    let pdf = estado.pdf.clone();
    tauri::async_runtime::spawn_blocking(move || previa::info(&pdf, &caminho, abrir_da_nuvem))
        .await
        .map_err(|e| e.to_string())
}

/// Atende os pedidos da tela ao endereço interno da pré-visualização. Só entrega documentos
/// do catálogo, procurados pelo número (nunca por um caminho vindo da tela):
/// `/pagina?doc=ID&p=N&w=LARGURA` (página do PDF em JPEG) e `/arquivo?doc=ID` (imagem).
/// Arquivo só na nuvem só é entregue (e baixado) com `&nuvem=1`.
fn responder_previa(app: &tauri::AppHandle, pedido: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    use tauri::http::{header, Response, StatusCode};
    let erro = |status: StatusCode, msg: String| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(msg.into_bytes())
            .unwrap_or_default()
    };
    let parametros: std::collections::HashMap<&str, &str> = pedido
        .uri()
        .query()
        .unwrap_or("")
        .split('&')
        .filter_map(|p| p.split_once('='))
        .collect();
    let numero = |nome: &str| parametros.get(nome).and_then(|v| v.parse::<i64>().ok());
    // `nuvem=1`: a pessoa pediu "Baixar e mostrar" para um arquivo que está só na nuvem.
    let abrir_da_nuvem = numero("nuvem") == Some(1);
    let Some(estado) = app.try_state::<Estado>() else {
        return erro(StatusCode::SERVICE_UNAVAILABLE, "O catálogo ainda não abriu.".into());
    };
    let Some(id) = numero("doc") else {
        return erro(StatusCode::BAD_REQUEST, "Documento não informado.".into());
    };
    let caminho = match caminho_do_documento(&estado, id) {
        Ok(c) => c,
        Err(e) => return erro(StatusCode::NOT_FOUND, e),
    };
    let (corpo, tipo) = match pedido.uri().path() {
        "/pagina" => {
            let pagina = numero("p").unwrap_or(1).max(1) as usize;
            let largura = numero("w").unwrap_or(800).clamp(100, previa::LARGURA_MAXIMA as i64) as u32;
            match previa::desenhar_pagina(&estado.pdf, &caminho, pagina, largura, abrir_da_nuvem) {
                Ok(jpeg) => (jpeg, "image/jpeg"),
                Err(e) => return erro(StatusCode::UNPROCESSABLE_ENTITY, e),
            }
        }
        "/arquivo" => match previa::ler_imagem(&caminho, abrir_da_nuvem) {
            Ok(imagem) => imagem,
            Err(e) => return erro(StatusCode::UNPROCESSABLE_ENTITY, e),
        },
        _ => return erro(StatusCode::NOT_FOUND, "Endereço desconhecido.".into()),
    };
    Response::builder()
        .header(header::CONTENT_TYPE, tipo)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        // A tela põe o hash no endereço: a mesma página do mesmo conteúdo pode ser reaproveitada.
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(corpo)
        .unwrap_or_default()
}

/// Lê de novo o esquema da pasta e refaz as fichas automáticas.
#[tauri::command(async)]
fn reler_esquema(estado: State<'_, Estado>, pasta: String) -> Result<(), String> {
    let raiz = std::path::Path::new(&pasta);
    let estado_esquema = estado.esquemas.recarregar(raiz);
    if let gabinete::EstadoEsquema::ComErro(e) = &estado_esquema {
        return Err(e.clone());
    }
    let mut conn = estado.conn.lock().map_err(|e| e.to_string())?;
    gabinete::atualizar_fichas(&mut conn, raiz, &estado_esquema, None).map(|_| ())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Atualização automática: procura versões novas publicadas no GitHub (Releases).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        // Pré-visualização: a tela pede as páginas por um endereço interno (kacervo://).
        .register_asynchronous_uri_scheme_protocol("kacervo", |ctx, pedido, resposta| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || resposta.respond(responder_previa(&app, &pedido)));
        })
        .setup(|app| {
            // O catálogo fica na pasta de dados do aplicativo
            // (no Windows: %APPDATA%\br.com.tadami.kacervo\catalogo.db).
            let pasta_dados = app.path().app_data_dir()?;
            std::fs::create_dir_all(&pasta_dados)?;
            let arquivo = pasta_dados.join("catalogo.db");
            let mut conn = catalogo::abrir(&arquivo)?;
            // Uma operação interrompida (queda de energia) é acertada antes de varrer. Uma falha
            // aqui não impede o app de abrir: ela é tentada de novo na próxima vez.
            if let Err(e) = operacao::recuperar(&mut conn) {
                eprintln!("Operações interrompidas não conferidas: {e}");
            }
            let conn = Arc::new(Mutex::new(conn));

            let esquemas: Arc<gabinete::Esquemas> = Arc::default();
            // Leitura do conteúdo em segundo plano. O PDFium (pdfium.dll) é instalado junto
            // com o aplicativo, na pasta dos recursos.
            // O PDFium só pode ser carregado uma vez: a leitura e a pré-visualização o dividem.
            let pdf = Arc::new(conteudo::LeitorPdf::carregar(app.path().resource_dir().ok().as_deref()));
            let app_leitor = app.handle().clone();
            let leitor = conteudo::Leitor::iniciar(conn.clone(), pdf.clone(), move |p| {
                let _ = app_leitor.emit("conteudo-progresso", p);
            });
            let app_vigia = app.handle().clone();
            let leitor_vigia = leitor.clone();
            let parada = varredura::Parada::default();
            let vigia = vigia::Vigia::iniciar(
                conn.clone(),
                esquemas.clone(),
                parada.clone(),
                avisar_progresso(app.handle().clone(), "varredura-automatica"),
                move |atualizacao| {
                    let _ = app_vigia.emit("catalogo-atualizado", atualizacao);
                    leitor_vigia.avisar();
                },
            )?;
            // Ao abrir: vigiar cada pasta e varrê-la inteira, para captar o que mudou
            // enquanto o app estava fechado.
            let pastas = catalogo::pastas_vigiadas(&conn.lock().expect("catálogo"))?;
            for pasta in pastas {
                let caminho = PathBuf::from(&pasta);
                if vigia.vigiar(&caminho).is_ok() {
                    vigia.varrer_completa(&caminho);
                }
            }
            app.manage(Estado { conn, arquivo, vigia, esquemas, leitor, parada, pdf });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            versao_app,
            info_catalogo,
            listar_pastas_vigiadas,
            adicionar_pasta,
            remover_pasta,
            varrer_pasta,
            parar_varredura,
            listar_documentos,
            modelos_esquema,
            aplicar_modelo_esquema,
            aviso_modelo_esquema,
            trocar_pela_pasta_acima,
            buscar,
            navegar_raizes,
            navegar_subpastas,
            navegar_arquivos,
            listar_visoes,
            salvar_visao,
            excluir_visao,
            navegar_visao,
            abrir_pasta,
            abrir_documento,
            mostrar_na_pasta,
            info_previa,
            reler_esquema,
            rotulos_esquema,
            ler_cadastro,
            salvar_cadastro,
            desfazer_cadastro,
            ler_ficha,
            salvar_ficha,
            propor_arquivo,
            listar_entradas,
            definir_caixa_entrada,
            adicionar_entrada,
            ler_gavetas,
            salvar_gavetas,
            importar_gavetas,
            atualizar_esquema,
            abrir_entrada,
            conferir_entrada,
            arquivar_entrada,
            renomear_e_mover,
            listar_operacoes,
            desfazer_operacao
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o K-Acervo");
}
