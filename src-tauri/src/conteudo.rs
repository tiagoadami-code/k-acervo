//! Leitura do conteúdo dos documentos, para a busca pelo texto.
//!
//! O texto de cada PDF é lido com o PDFium, página por página, e guardado no catálogo
//! (tabela `conteudo_texto`, FTS5). Arquivos de texto (TXT, XML, CSV) entram como uma página
//! só. O conteúdo é guardado pelo hash: o mesmo arquivo em dois lugares, ou movido, não é
//! lido de novo.
//!
//! A leitura roda em segundo plano, um documento por vez, e só lê: nenhum arquivo é alterado.
//! PDFs que são só imagem (digitalizados) ficam marcados como "sem texto": precisam de OCR,
//! previsto para a Fase 2.

use crate::varredura::somente_na_nuvem;
use pdfium_render::prelude::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sobe quando a leitura melhorar (ex.: OCR): os documentos lidos com versão menor são relidos.
pub const VERSAO_LEITOR: i64 = 1;
/// Extensões cujo conteúdo é lido.
pub const EXTENSOES: &[&str] = &["pdf", "txt", "xml", "csv"];
/// Arquivos maiores que isso não são lidos (o catálogo guarda o motivo).
const TAMANHO_MAXIMO: u64 = 300 * 1024 * 1024;
const TAMANHO_MAXIMO_TEXTO: u64 = 30 * 1024 * 1024;
const MAXIMO_PAGINAS: usize = 5000;
const MAXIMO_POR_PAGINA: usize = 1024 * 1024;
/// Menos letras e números que isso no documento inteiro: é imagem, sem texto.
const MINIMO_CARACTERES: usize = 20;

/// Marcas que cercam as palavras achadas no trecho devolvido à tela.
pub const MARCA_INICIO: char = '\u{1}';
pub const MARCA_FIM: char = '\u{2}';

#[derive(Debug, Clone, PartialEq)]
pub enum Leitura {
    /// Texto por página (a primeira é a página 1). Arquivos de texto: uma página, a 0.
    Paginas(Vec<String>),
    Texto(String),
    /// PDF sem texto (imagem): precisa de OCR.
    SemTexto { paginas: usize },
    /// PDF protegido por senha.
    Protegido,
    Erro(String),
}

/// O PDFium carregado (ou o motivo de não ter carregado).
pub struct LeitorPdf {
    pdfium: Option<Pdfium>,
    pub falha: Option<String>,
}

impl LeitorPdf {
    /// Procura a biblioteca do PDFium na pasta indicada e, se não achar, no sistema.
    pub fn carregar(pasta: Option<&Path>) -> LeitorPdf {
        let mut falhas = Vec::new();
        if let Some(p) = pasta {
            match Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(p)) {
                Ok(b) => return LeitorPdf { pdfium: Some(Pdfium::new(b)), falha: None },
                Err(e) => falhas.push(format!("{}: {e}", p.display())),
            }
        }
        match Pdfium::bind_to_system_library() {
            Ok(b) => LeitorPdf { pdfium: Some(Pdfium::new(b)), falha: None },
            Err(e) => {
                falhas.push(format!("sistema: {e}"));
                LeitorPdf {
                    pdfium: None,
                    falha: Some(format!("PDFium não encontrado ({})", falhas.join("; "))),
                }
            }
        }
    }

    pub fn disponivel(&self) -> bool {
        self.pdfium.is_some()
    }

    /// O PDFium carregado, para a pré-visualização.
    pub(crate) fn pdfium(&self) -> Option<&Pdfium> {
        self.pdfium.as_ref()
    }

    /// Lê o texto de cada página do PDF.
    pub fn ler_pdf(&self, bytes: &[u8]) -> Leitura {
        let Some(pdfium) = &self.pdfium else {
            return Leitura::Erro(self.falha.clone().unwrap_or_default());
        };
        let doc = match pdfium.load_pdf_from_byte_slice(bytes, None) {
            Ok(d) => d,
            Err(PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) => {
                return Leitura::Protegido;
            }
            Err(e) => return Leitura::Erro(format!("PDF ilegível: {e}")),
        };
        let mut paginas = Vec::new();
        for pagina in doc.pages().iter().take(MAXIMO_PAGINAS) {
            let texto = pagina.text().map(|t| t.all()).unwrap_or_default();
            paginas.push(cortar(texto, MAXIMO_POR_PAGINA));
        }
        let caracteres: usize = paginas
            .iter()
            .map(|p| p.chars().filter(|c| c.is_alphanumeric()).count())
            .sum();
        if caracteres < MINIMO_CARACTERES {
            Leitura::SemTexto { paginas: paginas.len() }
        } else {
            Leitura::Paginas(paginas)
        }
    }
}

fn cortar(mut texto: String, maximo: usize) -> String {
    if texto.len() > maximo {
        let mut i = maximo;
        while !texto.is_char_boundary(i) {
            i -= 1;
        }
        texto.truncate(i);
    }
    texto
}

fn extensao(caminho: &Path) -> String {
    caminho.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Lê o conteúdo já carregado na memória, conforme a extensão do arquivo.
pub fn ler_bytes(leitor: &LeitorPdf, ext: &str, bytes: &[u8]) -> Leitura {
    match ext {
        "pdf" => leitor.ler_pdf(bytes),
        "xml" => Leitura::Texto(texto_do_xml(&decodificar(bytes))),
        _ => Leitura::Texto(decodificar(bytes)),
    }
}

/// Texto de um arquivo: UTF-8 (com ou sem BOM), UTF-16 com BOM ou, se nada disso, Windows-1252.
pub fn decodificar(bytes: &[u8]) -> String {
    if let Some(resto) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(resto).into_owned();
    }
    for (bom, le) in [([0xFF, 0xFE], true), ([0xFE, 0xFF], false)] {
        if let Some(resto) = bytes.strip_prefix(&bom) {
            let unidades: Vec<u16> = resto
                .chunks_exact(2)
                .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
                .collect();
            return String::from_utf16_lossy(&unidades);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn windows_1252(b: u8) -> char {
    const FAIXA_80: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => FAIXA_80[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Tira as marcações do XML e deixa só os valores (ex.: CNPJ, nome, valores da nota).
fn texto_do_xml(xml: &str) -> String {
    let mut saida = String::with_capacity(xml.len() / 2);
    let mut dentro = false;
    for c in xml.chars() {
        match c {
            '<' => {
                dentro = true;
                saida.push(' ');
            }
            '>' => dentro = false,
            _ if !dentro => saida.push(c),
            _ => {}
        }
    }
    saida
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Grava a leitura de um conteúdo (pelo hash), trocando a anterior.
pub fn gravar(conn: &mut Connection, hash: &str, leitura: &Leitura) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM conteudo_texto WHERE hash = ?1", [hash])?;
    let (situacao, paginas, mensagem): (&str, Option<i64>, Option<String>) = match leitura {
        Leitura::Paginas(p) => ("lido", Some(p.len() as i64), None),
        Leitura::Texto(_) => ("lido", None, None),
        Leitura::SemTexto { paginas } => ("sem_texto", Some(*paginas as i64), None),
        Leitura::Protegido => ("protegido", None, None),
        Leitura::Erro(e) => ("erro", None, Some(e.clone())),
    };
    tx.execute(
        "INSERT OR REPLACE INTO conteudo (hash, situacao, paginas, mensagem, versao, lido_em)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))",
        params![hash, situacao, paginas, mensagem, VERSAO_LEITOR],
    )?;
    {
        let mut st = tx.prepare_cached(
            "INSERT INTO conteudo_texto (texto, hash, pagina) VALUES (?1, ?2, ?3)",
        )?;
        match leitura {
            Leitura::Paginas(p) => {
                for (i, texto) in p.iter().enumerate() {
                    if !texto.trim().is_empty() {
                        st.execute(params![texto, hash, (i + 1) as i64])?;
                    }
                }
            }
            Leitura::Texto(t) if !t.trim().is_empty() => {
                st.execute(params![cortar(t.clone(), TAMANHO_MAXIMO_TEXTO as usize), hash, 0])?;
            }
            _ => {}
        }
    }
    tx.commit()
}

/// Expressão SQL com a situação da leitura do documento `d`: lido, sem_texto, protegido,
/// erro, pendente (na fila) ou nao_lido (formato que não é lido).
pub fn expressao_leitura() -> String {
    format!(
        "CASE WHEN NOT ({}) THEN 'nao_lido' ELSE coalesce((SELECT CASE WHEN c.versao >= {VERSAO_LEITOR} \
         THEN c.situacao ELSE 'pendente' END FROM conteudo c WHERE c.hash = d.hash), 'pendente') END",
        filtro_extensoes()
    )
}

fn filtro_extensoes() -> String {
    EXTENSOES
        .iter()
        .map(|e| format!("lower(d.caminho) LIKE '%.{e}'"))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Conteúdos ainda não lidos (um caminho de cada hash), sem os que devem ser pulados agora.
pub fn pendentes(
    conn: &Connection,
    limite: usize,
    pular: &HashSet<String>,
) -> rusqlite::Result<Vec<(String, String)>> {
    let sql = format!(
        "SELECT d.hash, min(d.caminho) FROM documento d
          WHERE d.ausente_desde IS NULL AND ({})
            AND NOT EXISTS (SELECT 1 FROM conteudo c WHERE c.hash = d.hash AND c.versao >= ?1)
          GROUP BY d.hash LIMIT ?2",
        filtro_extensoes()
    );
    let mut st = conn.prepare_cached(&sql)?;
    let linhas = st.query_map(params![VERSAO_LEITOR, (limite + pular.len()) as i64], |l| {
        Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?))
    })?;
    let mut lista = Vec::new();
    for l in linhas {
        let (hash, caminho) = l?;
        if !pular.contains(&hash) {
            lista.push((hash, caminho));
        }
        if lista.len() >= limite {
            break;
        }
    }
    Ok(lista)
}

/// Apaga o conteúdo de hashes que nenhum documento usa mais.
pub fn limpar_orfaos(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM conteudo_texto WHERE hash NOT IN (SELECT hash FROM documento);
         DELETE FROM conteudo WHERE hash NOT IN (SELECT hash FROM documento);",
    )
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct InfoConteudo {
    /// Documentos (presentes, com extensão lida) por situação da leitura.
    pub lidos: i64,
    pub sem_texto: i64,
    pub protegidos: i64,
    pub erros: i64,
    pub pendentes: i64,
}

/// Resumo da leitura, contado por documento presente.
pub fn info(conn: &Connection) -> rusqlite::Result<InfoConteudo> {
    let sql = format!(
        "SELECT CASE WHEN c.versao >= ?1 THEN c.situacao ELSE 'pendente' END, count(*)
           FROM documento d LEFT JOIN conteudo c ON c.hash = d.hash
          WHERE d.ausente_desde IS NULL AND ({})
          GROUP BY 1",
        filtro_extensoes()
    );
    let mut st = conn.prepare(&sql)?;
    let mut info = InfoConteudo::default();
    for l in st.query_map([VERSAO_LEITOR], |l| Ok((l.get::<_, String>(0)?, l.get::<_, i64>(1)?)))? {
        let (situacao, n) = l?;
        match situacao.as_str() {
            "lido" => info.lidos += n,
            "sem_texto" => info.sem_texto += n,
            "protegido" => info.protegidos += n,
            "erro" => info.erros += n,
            _ => info.pendentes += n,
        }
    }
    Ok(info)
}

/// Trecho da página (linha `rowid` do índice) com as palavras achadas entre as marcas.
pub fn trecho(conn: &Connection, rowid: i64, consulta: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT snippet(conteudo_texto, 0, ?1, ?2, '…', 16) FROM conteudo_texto
          WHERE conteudo_texto MATCH ?3 AND rowid = ?4",
        params![MARCA_INICIO.to_string(), MARCA_FIM.to_string(), consulta, rowid],
        |l| l.get(0),
    )
    .optional()
}

/// Lê um documento do disco. `None` = pular por enquanto (sumiu, está só na nuvem ou mudou
/// desde a varredura: o vigia vai atualizar o hash e ele volta a ficar pendente).
pub fn ler_arquivo(leitor: &LeitorPdf, caminho: &Path, hash: &str) -> Option<Leitura> {
    let meta = std::fs::metadata(caminho).ok()?;
    if !meta.is_file() || somente_na_nuvem(caminho, &meta) {
        return None;
    }
    let ext = extensao(caminho);
    let maximo = if ext == "pdf" { TAMANHO_MAXIMO } else { TAMANHO_MAXIMO_TEXTO };
    if meta.len() > maximo {
        return Some(Leitura::Erro(format!(
            "Arquivo grande demais para ler ({} MB)",
            meta.len() / 1024 / 1024
        )));
    }
    let bytes = std::fs::read(caminho).ok()?;
    let atual: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if atual != hash {
        return None;
    }
    Some(ler_bytes(leitor, &ext, &bytes))
}

#[derive(Debug, Clone, Serialize)]
pub struct Progresso {
    /// Documentos ainda por ler.
    pub pendentes: i64,
    /// Lidos nesta rodada.
    pub lidos: i64,
    /// false = a rodada terminou.
    pub lendo: bool,
    /// Se o PDFium não carregou, o motivo.
    pub falha_pdf: Option<String>,
}

/// Leitura em segundo plano. Avise quando o catálogo mudar; sem aviso, confere a cada minuto.
#[derive(Clone)]
pub struct Leitor {
    aviso: Sender<()>,
    /// Motivo de o PDFium não ter carregado.
    falha: Arc<Mutex<Option<String>>>,
}

impl Leitor {
    pub fn iniciar(
        conn: Arc<Mutex<Connection>>,
        leitor: Arc<LeitorPdf>,
        ao_progresso: impl Fn(Progresso) + Send + 'static,
    ) -> Leitor {
        let (aviso, chegada) = mpsc::channel::<()>();
        let falha = Arc::new(Mutex::new(leitor.falha.clone()));
        std::thread::Builder::new()
            .name("leitura-conteudo".into())
            .spawn(move || {
                loop {
                    rodada(&conn, &leitor, &ao_progresso);
                    match chegada.recv_timeout(Duration::from_secs(60)) {
                        Err(RecvTimeoutError::Disconnected) => return,
                        _ => while chegada.try_recv().is_ok() {},
                    }
                }
            })
            .expect("tarefa de leitura");
        Leitor { aviso, falha }
    }

    pub fn avisar(&self) {
        let _ = self.aviso.send(());
    }

    pub fn falha(&self) -> Option<String> {
        self.falha.lock().ok().and_then(|f| f.clone())
    }
}

fn contar_pendentes(conn: &Arc<Mutex<Connection>>) -> i64 {
    conn.lock().ok().and_then(|c| info(&c).ok()).map(|i| i.pendentes).unwrap_or(0)
}

/// Lê tudo o que estiver pendente.
pub fn rodada(conn: &Arc<Mutex<Connection>>, leitor: &LeitorPdf, ao_progresso: &impl Fn(Progresso)) {
    let mut pular: HashSet<String> = HashSet::new();
    let mut lidos = 0i64;
    let mut ultimo_aviso = Instant::now() - Duration::from_secs(1);
    loop {
        let lote = match conn.lock() {
            Ok(c) => pendentes(&c, 20, &pular).unwrap_or_default(),
            Err(_) => return,
        };
        if lote.is_empty() {
            break;
        }
        for (hash, caminho) in lote {
            // Sem PDFium, os PDFs ficam pendentes (não são marcados como erro).
            if !leitor.disponivel() && extensao(Path::new(&caminho)) == "pdf" {
                pular.insert(hash);
                continue;
            }
            // Lê sem segurar o catálogo: a tela e o vigia continuam livres.
            let Some(leitura) = ler_arquivo(leitor, Path::new(&caminho), &hash) else {
                pular.insert(hash);
                continue;
            };
            if let Ok(mut c) = conn.lock() {
                if gravar(&mut c, &hash, &leitura).is_err() {
                    pular.insert(hash);
                    continue;
                }
            }
            lidos += 1;
            if ultimo_aviso.elapsed() >= Duration::from_millis(500) {
                ultimo_aviso = Instant::now();
                ao_progresso(Progresso {
                    pendentes: contar_pendentes(conn),
                    lidos,
                    lendo: true,
                    falha_pdf: leitor.falha.clone(),
                });
            }
        }
    }
    if lidos > 0 {
        if let Ok(c) = conn.lock() {
            let _ = limpar_orfaos(&c);
        }
    }
    ao_progresso(Progresso {
        pendentes: contar_pendentes(conn),
        lidos,
        lendo: false,
        falha_pdf: leitor.falha.clone(),
    });
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::{catalogo, varredura};
    use std::fs;
    use std::sync::OnceLock;

    /// O PDFium só pode ser carregado uma vez por processo. Nos testes, vem da pasta em
    /// KACERVO_PDFIUM (ou do sistema). Sem ele, os testes de PDF avisam e não rodam.
    pub fn leitor() -> Option<&'static LeitorPdf> {
        static LEITOR: OnceLock<LeitorPdf> = OnceLock::new();
        let l = LEITOR.get_or_init(|| {
            let pasta = std::env::var_os("KACERVO_PDFIUM").map(std::path::PathBuf::from);
            LeitorPdf::carregar(pasta.as_deref())
        });
        if !l.disponivel() {
            // Com a pasta indicada (como na compilação do GitHub), a falta do PDFium é erro.
            assert!(std::env::var_os("KACERVO_PDFIUM").is_none(), "PDFium não carregou: {:?}", l.falha);
            eprintln!("PDFium indisponível, teste de PDF não executado: {:?}", l.falha);
            return None;
        }
        Some(l)
    }

    /// Um leitor sem PDFium (não tenta carregar a biblioteca).
    pub fn leitor_vazio() -> LeitorPdf {
        LeitorPdf { pdfium: None, falha: Some("sem PDFium (teste)".into()) }
    }

    /// Cria um PDF com um texto por página.
    pub fn pdf_com_paginas(leitor: &LeitorPdf, paginas: &[&str]) -> Vec<u8> {
        let pdfium = leitor.pdfium.as_ref().unwrap();
        let mut doc = pdfium.create_new_pdf().unwrap();
        let fonte = doc.fonts_mut().helvetica();
        for texto in paginas {
            let mut pagina = doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4()).unwrap();
            if !texto.is_empty() {
                pagina
                    .objects_mut()
                    .create_text_object(PdfPoints::new(50.0), PdfPoints::new(700.0), texto, fonte, PdfPoints::new(12.0))
                    .unwrap();
            }
        }
        doc.save_to_bytes().unwrap()
    }

    #[test]
    fn decodifica_textos_do_windows() {
        assert_eq!(decodificar("ação".as_bytes()), "ação");
        assert_eq!(decodificar(&[0xEF, 0xBB, 0xBF, b'o', b'k']), "ok");
        assert_eq!(decodificar(&[b'a', 0xE7, 0xE3, b'o', b' ', 0x96]), "ação –");
        assert_eq!(decodificar(&[0xFF, 0xFE, b'C', 0, 0xC7, 0]), "CÇ");
    }

    #[test]
    fn xml_vira_texto() {
        let t = texto_do_xml("<?xml version=\"1.0\"?><emit><CNPJ>12345678000199</CNPJ><xNome>A &amp; B</xNome></emit>");
        assert!(t.contains("12345678000199"));
        assert!(t.contains("A & B"));
        assert!(!t.contains("CNPJ"));
    }

    #[test]
    fn le_pdf_por_pagina_e_reconhece_imagem() {
        let Some(l) = leitor() else { return };
        let bytes = pdf_com_paginas(l, &["Capitulo um", "", "Split payment no pagamento"]);
        match l.ler_pdf(&bytes) {
            Leitura::Paginas(p) => {
                assert_eq!(p.len(), 3);
                assert!(p[0].contains("Capitulo um"));
                assert!(p[1].trim().is_empty());
                assert!(p[2].contains("Split payment"));
            }
            outro => panic!("esperava páginas: {outro:?}"),
        }
        assert_eq!(l.ler_pdf(&pdf_com_paginas(l, &["", ""])), Leitura::SemTexto { paginas: 2 });
        assert!(matches!(l.ler_pdf(b"nao e pdf"), Leitura::Erro(_)));
    }

    #[test]
    fn rodada_le_uma_vez_por_hash_e_limpa_orfaos() {
        let Some(l) = leitor() else { return };
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap();
        let pdf = pdf_com_paginas(l, &["Inscricao estadual do contribuinte"]);
        fs::write(raiz.join("a.pdf"), &pdf).unwrap();
        fs::write(raiz.join("copia.pdf"), &pdf).unwrap();
        fs::write(raiz.join("nota.xml"), "<x><CNPJ>11222333000181</CNPJ></x>").unwrap();
        fs::write(raiz.join("planilha.xlsx"), "nao lido").unwrap();
        let mut c = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut c, &raiz, |_| {}).unwrap();
        let conn = Arc::new(Mutex::new(c));

        assert_eq!(info(&conn.lock().unwrap()).unwrap().pendentes, 3);
        let progressos = Mutex::new(Vec::new());
        rodada(&conn, l, &|p| progressos.lock().unwrap().push(p));
        let ultimo = progressos.lock().unwrap().last().cloned().unwrap();
        assert_eq!(ultimo.lidos, 2, "a cópia tem o mesmo hash: lida uma vez");
        assert!(!ultimo.lendo);
        let c = conn.lock().unwrap();
        let i = info(&c).unwrap();
        assert_eq!((i.lidos, i.pendentes), (3, 0), "contado por documento");
        let n: i64 = c.query_row("SELECT count(*) FROM conteudo_texto", [], |l| l.get(0)).unwrap();
        assert_eq!(n, 2);
        drop(c);

        fs::remove_file(raiz.join("nota.xml")).unwrap();
        let mut c = conn.lock().unwrap();
        varredura::varrer(&mut c, &raiz, |_| {}).unwrap();
        c.execute("DELETE FROM documento WHERE ausente_desde IS NOT NULL", []).unwrap();
        limpar_orfaos(&c).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM conteudo_texto", [], |l| l.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn arquivo_editado_depois_da_varredura_fica_para_depois() {
        let Some(l) = leitor() else { return };
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.txt");
        fs::write(&arq, "primeiro").unwrap();
        let hash = varredura::calcular_hash(&arq).unwrap();
        fs::write(&arq, "segundo").unwrap();
        assert!(ler_arquivo(l, &arq, &hash).is_none());
        let hash = varredura::calcular_hash(&arq).unwrap();
        assert_eq!(ler_arquivo(l, &arq, &hash), Some(Leitura::Texto("segundo".into())));
    }
}
