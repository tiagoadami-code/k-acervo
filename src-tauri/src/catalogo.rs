//! Catálogo: o banco de dados SQLite do K-Acervo.
//!
//! A estrutura do banco é criada e atualizada por "migrações" numeradas: cada
//! item de `MIGRACOES` é aplicado uma única vez, na ordem, e o número da última
//! aplicada fica guardado no próprio arquivo (`PRAGMA user_version`). Para mudar
//! a estrutura, acrescente um item novo ao fim da lista; nunca altere os antigos.
//!
//! O catálogo pode ser reconstruído a partir das pastas: os arquivos continuam
//! sendo a fonte da verdade.

use rusqlite::Connection;
use std::path::Path;

const MIGRACOES: &[&str] = &[
    // 1 — documentos e histórico de varreduras.
    r#"
    CREATE TABLE documento (
        id               INTEGER PRIMARY KEY,
        caminho          TEXT    NOT NULL UNIQUE,  -- caminho completo atual do arquivo
        hash             TEXT    NOT NULL,         -- SHA-256 do conteúdo, em hexadecimal
        tamanho          INTEGER NOT NULL,         -- em bytes
        modificado_em    INTEGER NOT NULL,         -- data de modificação do arquivo (nanossegundos desde 1970)
        catalogado_em    TEXT    NOT NULL DEFAULT (datetime('now')),
        ultima_varredura INTEGER,                  -- varredura em que o arquivo foi visto pela última vez
        ausente_desde    TEXT                      -- preenchido quando o arquivo não é mais encontrado
    );
    CREATE INDEX documento_hash ON documento(hash);

    CREATE TABLE varredura (
        id            INTEGER PRIMARY KEY,
        pasta         TEXT    NOT NULL,
        iniciada_em   TEXT    NOT NULL DEFAULT (datetime('now')),
        concluida_em  TEXT,
        novos         INTEGER NOT NULL DEFAULT 0,
        movidos       INTEGER NOT NULL DEFAULT 0,
        editados      INTEGER NOT NULL DEFAULT 0,
        inalterados   INTEGER NOT NULL DEFAULT 0,
        ausentes      INTEGER NOT NULL DEFAULT 0,
        ignorados     INTEGER NOT NULL DEFAULT 0,
        somente_nuvem INTEGER NOT NULL DEFAULT 0,
        erros         INTEGER NOT NULL DEFAULT 0
    );
    "#,
    // 2 — pastas vigiadas: varridas ao abrir o app e acompanhadas pelo vigia de pastas.
    r#"
    CREATE TABLE pasta_vigiada (
        id           INTEGER PRIMARY KEY,
        caminho      TEXT NOT NULL UNIQUE,
        adicionada_em TEXT NOT NULL DEFAULT (datetime('now'))
    );
    "#,
    // 3 — ficha (valores das facetas) e situação de cada documento perante o esquema.
    r#"
    ALTER TABLE documento ADD COLUMN situacao TEXT;  -- no_padrao | fora_do_padrao | fora_do_lugar | excecao; NULL = sem esquema
    ALTER TABLE documento ADD COLUMN motivo TEXT;

    CREATE TABLE ficha (
        documento_id INTEGER NOT NULL REFERENCES documento(id) ON DELETE CASCADE,
        faceta       TEXT    NOT NULL,
        valor        TEXT    NOT NULL,
        origem       TEXT    NOT NULL,  -- automatica (do caminho e do nome) | manual
        PRIMARY KEY (documento_id, faceta, valor)
    );
    CREATE INDEX ficha_faceta_valor ON ficha(faceta, valor);
    "#,
    // 4 — índice de busca (texto completo, sem acentos e sem diferença de maiúsculas).
    //     Uma linha por documento (rowid = documento.id). É derivado: pode ser refeito a
    //     qualquer momento a partir do caminho e da ficha.
    r#"
    CREATE VIRTUAL TABLE busca USING fts5(
        nome,    -- nome do arquivo
        pastas,  -- pastas do caminho, a partir da pasta vigiada
        ficha,   -- valores da ficha (e nomes dos tipos de documento)
        tokenize = 'unicode61 remove_diacritics 2'
    );
    "#,
    // 5 — conteúdo dos documentos (texto lido dos PDFs e arquivos de texto), pelo hash:
    //     cópias e documentos movidos não são lidos de novo. Também é derivado: pode ser
    //     apagado e lido outra vez a partir dos arquivos.
    r#"
    CREATE TABLE conteudo (
        hash     TEXT PRIMARY KEY,
        situacao TEXT    NOT NULL,  -- lido | sem_texto (imagem: precisa de OCR) | protegido | erro
        paginas  INTEGER,
        mensagem TEXT,
        versao   INTEGER NOT NULL,  -- versão do leitor: quando o leitor melhora, o documento é relido
        lido_em  TEXT    NOT NULL
    );
    CREATE VIRTUAL TABLE conteudo_texto USING fts5(
        texto,             -- texto de uma página
        hash UNINDEXED,
        pagina UNINDEXED,  -- 1, 2, 3...; 0 = arquivo sem páginas (TXT, XML, CSV)
        tokenize = 'unicode61 remove_diacritics 2'
    );
    "#,
    // 6: visões (buscas salvas que funcionam como pastas virtuais).
    r#"
    CREATE TABLE visao (
        id          INTEGER PRIMARY KEY,
        nome        TEXT NOT NULL UNIQUE COLLATE NOCASE,
        filtros     TEXT NOT NULL,  -- texto e filtros da busca, em JSON
        criada_em   TEXT NOT NULL,
        alterada_em TEXT NOT NULL
    );
    "#,
    // 7 — nomes novos (0.18.0): faceta → detalhe, dossie → gaveta, tipo_documento →
    //     tipo_arquivo. Os códigos que já usavam esses nomes em Clientes PJ também mudam:
    //     tipo_arquivo → documento, detalhe → anotacoes. A ficha é copiada para uma tabela
    //     nova para que as trocas sejam simultâneas (tipo_arquivo é nome antigo e nome novo).
    r#"
    CREATE TABLE ficha_nova (
        documento_id INTEGER NOT NULL REFERENCES documento(id) ON DELETE CASCADE,
        detalhe      TEXT    NOT NULL,
        valor        TEXT    NOT NULL,
        origem       TEXT    NOT NULL,  -- automatica (do caminho e do nome) | manual
        PRIMARY KEY (documento_id, detalhe, valor)
    );
    INSERT OR IGNORE INTO ficha_nova (documento_id, detalhe, valor, origem)
    SELECT documento_id,
           CASE faceta WHEN 'dossie' THEN 'gaveta' WHEN 'tipo_documento' THEN 'tipo_arquivo'
                       WHEN 'tipo_arquivo' THEN 'documento' WHEN 'detalhe' THEN 'anotacoes'
                       ELSE faceta END,
           valor, origem
      FROM ficha ORDER BY origem = 'manual' DESC, rowid;
    DROP TABLE ficha;
    ALTER TABLE ficha_nova RENAME TO ficha;
    CREATE INDEX ficha_detalhe_valor ON ficha(detalhe, valor);

    UPDATE visao SET filtros = json_remove(json_set(filtros, '$.detalhes', json((
               SELECT json_group_object(
                          CASE j.key WHEN 'dossie' THEN 'gaveta' WHEN 'tipo_documento' THEN 'tipo_arquivo'
                                     WHEN 'tipo_arquivo' THEN 'documento' WHEN 'detalhe' THEN 'anotacoes'
                                     ELSE j.key END,
                          json(j.value))
                 FROM json_each(visao.filtros, '$.facetas') j))), '$.facetas')
     WHERE json_valid(filtros) AND json_type(filtros, '$.facetas') = 'object';
    "#,
    // 8 — histórico das operações com arquivos (renomear e mover), para desfazer. Não depende
    //     do documento continuar no catálogo.
    r#"
    CREATE TABLE operacao (
        id             INTEGER PRIMARY KEY,
        documento_id   INTEGER NOT NULL,
        hash           TEXT    NOT NULL,
        caminho_antes  TEXT    NOT NULL,
        caminho_depois TEXT    NOT NULL,
        situacao       TEXT    NOT NULL,  -- iniciada | feita | desfazendo | desfeita
        feita_em       TEXT    NOT NULL DEFAULT (datetime('now')),
        desfeita_em    TEXT
    );
    CREATE INDEX operacao_documento ON operacao(documento_id);
    "#,
];

/// Abre (ou cria) o catálogo no arquivo indicado e aplica as migrações pendentes.
pub fn abrir(arquivo: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(arquivo)?;
    guardar_copia(&conn, arquivo)?;
    // WAL: modo de gravação mais seguro contra queda de energia e mais rápido.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    preparar(conn)
}

/// Antes de mudar a estrutura de um catálogo existente, guarda uma cópia ao lado dele
/// (ex.: catalogo.antes-da-migracao-7.db): as fichas manuais e as visões só existem ali.
fn guardar_copia(conn: &Connection, arquivo: &Path) -> rusqlite::Result<()> {
    let versao: i64 = conn.pragma_query_value(None, "user_version", |l| l.get(0))?;
    if versao == 0 || versao as usize >= MIGRACOES.len() {
        return Ok(());
    }
    let copia = arquivo.with_extension(format!("antes-da-migracao-{}.db", MIGRACOES.len()));
    if copia.exists() {
        return Ok(());
    }
    // Grava com outro nome e só depois renomeia: uma cópia interrompida não passa por completa.
    let parcial = copia.with_extension("parcial");
    let erro = |e: std::io::Error| rusqlite::Error::ToSqlConversionFailure(Box::new(e));
    if parcial.exists() {
        std::fs::remove_file(&parcial).map_err(erro)?;
    }
    conn.execute("VACUUM INTO ?1", [parcial.to_string_lossy()])?;
    std::fs::rename(&parcial, &copia).map_err(erro)
}

/// Catálogo temporário, só na memória (usado nos testes).
#[cfg(test)]
pub fn abrir_em_memoria() -> rusqlite::Result<Connection> {
    preparar(Connection::open_in_memory()?)
}

fn preparar(mut conn: Connection) -> rusqlite::Result<Connection> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    let versao: i64 = conn.pragma_query_value(None, "user_version", |l| l.get(0))?;
    for (i, sql) in MIGRACOES.iter().enumerate().skip(versao as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(conn)
}

/// Quantidade de documentos presentes (não ausentes) no catálogo.
pub fn total_documentos(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT count(*) FROM documento WHERE ausente_desde IS NULL",
        [],
        |l| l.get(0),
    )
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ValorFicha {
    pub detalhe: String,
    pub valor: String,
    pub origem: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DocumentoListado {
    pub id: i64,
    pub caminho: String,
    pub hash: String,
    pub tamanho: i64,
    pub ausente: bool,
    pub situacao: Option<String>,
    pub motivo: Option<String>,
    pub ficha: Vec<ValorFicha>,
}

/// Lista os documentos cujo caminho começa com `prefixo` (uma pasta), em ordem de caminho.
/// `situacao` filtra pela situação perante o esquema (ex.: "fora_do_padrao").
pub fn listar_documentos(
    conn: &Connection,
    prefixo: &str,
    situacao: Option<&str>,
    limite: i64,
) -> rusqlite::Result<Vec<DocumentoListado>> {
    // substr em vez de LIKE: "_" e "%" são comuns nos nomes de pasta (ex.: 00_PERMANENTE)
    // e teriam significado especial no LIKE.
    let mut st = conn.prepare(
        "SELECT id, caminho, hash, tamanho, ausente_desde IS NOT NULL, situacao, motivo
           FROM documento
          WHERE substr(caminho, 1, ?1) = ?2
            AND (?3 IS NULL OR situacao = ?3)
          ORDER BY ausente_desde IS NOT NULL, caminho
          LIMIT ?4",
    )?;
    let linhas = st.query_map(
        rusqlite::params![prefixo.chars().count() as i64, prefixo, situacao, limite],
        |l| {
            Ok(DocumentoListado {
                id: l.get(0)?,
                caminho: l.get(1)?,
                hash: l.get(2)?,
                tamanho: l.get(3)?,
                ausente: l.get(4)?,
                situacao: l.get(5)?,
                motivo: l.get(6)?,
                ficha: Vec::new(),
            })
        },
    )?;
    let mut documentos: Vec<DocumentoListado> = linhas.collect::<rusqlite::Result<_>>()?;
    carregar_fichas(conn, &mut documentos)?;
    Ok(documentos)
}

fn carregar_fichas(conn: &Connection, documentos: &mut [DocumentoListado]) -> rusqlite::Result<()> {
    let mut st = conn.prepare_cached(
        "SELECT detalhe, valor, origem FROM ficha WHERE documento_id = ?1 ORDER BY rowid",
    )?;
    for d in documentos.iter_mut() {
        let valores = st.query_map([d.id], |l| {
            Ok(ValorFicha { detalhe: l.get(0)?, valor: l.get(1)?, origem: l.get(2)? })
        })?;
        d.ficha = valores.collect::<rusqlite::Result<_>>()?;
    }
    Ok(())
}

/// Os documentos indicados, na ordem dada, com a ficha.
pub fn documentos_por_id(conn: &Connection, ids: &[i64]) -> rusqlite::Result<Vec<DocumentoListado>> {
    let mut st = conn.prepare_cached(
        "SELECT id, caminho, hash, tamanho, ausente_desde IS NOT NULL, situacao, motivo
           FROM documento WHERE id = ?1",
    )?;
    let mut documentos = Vec::with_capacity(ids.len());
    for id in ids {
        let d = st.query_row([id], |l| {
            Ok(DocumentoListado {
                id: l.get(0)?,
                caminho: l.get(1)?,
                hash: l.get(2)?,
                tamanho: l.get(3)?,
                ausente: l.get(4)?,
                situacao: l.get(5)?,
                motivo: l.get(6)?,
                ficha: Vec::new(),
            })
        })?;
        documentos.push(d);
    }
    carregar_fichas(conn, &mut documentos)?;
    Ok(documentos)
}

/// Quantos documentos presentes há em cada situação, dentro da pasta.
pub fn contagem_situacoes(
    conn: &Connection,
    prefixo: &str,
) -> rusqlite::Result<std::collections::BTreeMap<String, i64>> {
    let mut st = conn.prepare(
        "SELECT coalesce(situacao, 'sem_esquema'), count(*) FROM documento
          WHERE ausente_desde IS NULL AND substr(caminho, 1, ?1) = ?2
          GROUP BY 1",
    )?;
    let linhas = st.query_map(
        rusqlite::params![prefixo.chars().count() as i64, prefixo],
        |l| Ok((l.get::<_, String>(0)?, l.get::<_, i64>(1)?)),
    )?;
    linhas.collect()
}

/// Documentos presentes por detalhe e valor da ficha (detalhe → valor → quantidade).
pub fn contagem_valores(
    conn: &Connection,
    prefixo: &str,
) -> rusqlite::Result<std::collections::BTreeMap<String, std::collections::BTreeMap<String, i64>>> {
    let mut st = conn.prepare(
        "SELECT f.detalhe, f.valor, count(DISTINCT f.documento_id)
           FROM ficha f JOIN documento d ON d.id = f.documento_id
          WHERE d.ausente_desde IS NULL AND substr(d.caminho, 1, ?1) = ?2
          GROUP BY f.detalhe, f.valor",
    )?;
    let linhas = st.query_map(
        rusqlite::params![prefixo.chars().count() as i64, prefixo],
        |l| Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?, l.get::<_, i64>(2)?)),
    )?;
    let mut mapa: std::collections::BTreeMap<String, std::collections::BTreeMap<String, i64>> =
        Default::default();
    for linha in linhas {
        let (detalhe, valor, n) = linha?;
        mapa.entry(detalhe).or_default().insert(valor, n);
    }
    Ok(mapa)
}

pub fn pastas_vigiadas(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare("SELECT caminho FROM pasta_vigiada ORDER BY caminho")?;
    let linhas = st.query_map([], |l| l.get(0))?;
    linhas.collect()
}

pub fn adicionar_pasta_vigiada(conn: &Connection, caminho: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT OR IGNORE INTO pasta_vigiada (caminho) VALUES (?1)", [caminho])?;
    Ok(())
}

/// Tira a pasta da lista de vigiadas. Os documentos dela continuam no catálogo.
pub fn remover_pasta_vigiada(conn: &Connection, caminho: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM pasta_vigiada WHERE caminho = ?1", [caminho])?;
    Ok(())
}

/// Quantidade de documentos presentes dentro de uma pasta.
pub fn total_na_pasta(conn: &Connection, prefixo: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT count(*) FROM documento
          WHERE ausente_desde IS NULL AND substr(caminho, 1, ?1) = ?2",
        rusqlite::params![prefixo.chars().count() as i64, prefixo],
        |l| l.get(0),
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn migracoes_aplicadas_uma_vez() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("catalogo.db");
        let conn = abrir(&arq).unwrap();
        let v: i64 = conn.pragma_query_value(None, "user_version", |l| l.get(0)).unwrap();
        assert_eq!(v as usize, MIGRACOES.len());
        drop(conn);
        // Reabrir não deve reaplicar nada nem dar erro.
        let conn = abrir(&arq).unwrap();
        assert_eq!(total_documentos(&conn).unwrap(), 0);
    }

    #[test]
    fn migracao_7_troca_os_nomes_sem_perder_valores() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("catalogo.db");
        {
            let c = Connection::open(&arq).unwrap();
            for sql in &MIGRACOES[..6] {
                c.execute_batch(sql).unwrap();
            }
            c.pragma_update(None, "user_version", 6).unwrap();
            // "GUIA" repetido de propósito: os nomes antigos e novos se cruzam.
            c.execute_batch(
                r#"INSERT INTO documento (id, caminho, hash, tamanho, modificado_em) VALUES (1, 'C:\a.pdf', 'h', 1, 1);
                   INSERT INTO ficha VALUES (1, 'dossie', '0123 - X', 'automatica'),
                     (1, 'tipo_documento', 'GUIA', 'manual'), (1, 'tipo_arquivo', 'GUIA', 'automatica'),
                     (1, 'detalhe', 'ITAU', 'manual'), (1, 'natureza', 'Periódico', 'automatica');
                   INSERT INTO visao (nome, filtros, criada_em, alterada_em) VALUES
                     ('A', '{"texto":"das","pasta":null,"facetas":{"tipo_documento":["DAS","ISS"],"tipo_arquivo":["GUIA"]}}', '1', '1'),
                     ('B', '{"texto":"x","facetas":{}}', '1', '1');"#,
            )
            .unwrap();
        }
        let conn = abrir(&arq).unwrap();
        let d = &documentos_por_id(&conn, &[1]).unwrap()[0];
        let mut ficha: Vec<(&str, &str, &str)> =
            d.ficha.iter().map(|v| (v.detalhe.as_str(), v.valor.as_str(), v.origem.as_str())).collect();
        ficha.sort();
        assert_eq!(
            ficha,
            [
                ("anotacoes", "ITAU", "manual"),
                ("documento", "GUIA", "automatica"),
                ("gaveta", "0123 - X", "automatica"),
                ("natureza", "Periódico", "automatica"),
                ("tipo_arquivo", "GUIA", "manual"),
            ]
        );
        let visoes = crate::visao::listar(&conn).unwrap();
        assert_eq!(visoes[0].filtros.texto, "das");
        assert_eq!(visoes[0].filtros.detalhes["tipo_arquivo"], ["DAS", "ISS"]);
        assert_eq!(visoes[0].filtros.detalhes["documento"], ["GUIA"]);
        assert!(visoes[1].filtros.detalhes.is_empty() && visoes[1].filtros.texto == "x");
        // Apagar o documento continua apagando a ficha.
        conn.execute("DELETE FROM documento", []).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM ficha", [], |l| l.get::<_, i64>(0)).unwrap(), 0);
        // A cópia de segurança tem o catálogo como estava.
        let copia = Connection::open(dir.path().join(format!("catalogo.antes-da-migracao-{}.db", MIGRACOES.len()))).unwrap();
        let n: i64 = copia.query_row("SELECT count(*) FROM ficha WHERE faceta = 'detalhe'", [], |l| l.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn pastas_vigiadas_sem_repeticao() {
        let conn = abrir_em_memoria().unwrap();
        adicionar_pasta_vigiada(&conn, r"C:\Teste").unwrap();
        adicionar_pasta_vigiada(&conn, r"C:\Teste").unwrap();
        assert_eq!(pastas_vigiadas(&conn).unwrap(), vec![r"C:\Teste".to_string()]);
        remover_pasta_vigiada(&conn, r"C:\Teste").unwrap();
        assert!(pastas_vigiadas(&conn).unwrap().is_empty());
    }
}
