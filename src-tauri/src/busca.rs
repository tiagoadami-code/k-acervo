//! Busca por nome e ficha, com filtros por faceta e contagem de cada valor.
//!
//! O índice (tabela `busca`, FTS5) tem uma linha por documento: o nome do arquivo, as pastas
//! a partir da pasta vigiada e os valores da ficha. Ele é refeito junto com a ficha
//! (`acervo::atualizar_fichas`), então acompanha o vigia de pastas e as edições manuais.
//!
//! Tolerância: acentos e maiúsculas são ignorados, e cada palavra digitada vale como começo
//! de palavra ("insc" acha "inscrição"). Todas as palavras precisam aparecer.

use crate::catalogo::{self, DocumentoListado};
use crate::varredura::prefixo_da_pasta;
use rusqlite::{Connection, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Grava (ou regrava) a linha do documento no índice.
pub fn indexar(conn: &Connection, id: i64, relativo: &str, ficha: &str) -> rusqlite::Result<()> {
    let relativo = relativo.trim_start_matches(['\\', '/']);
    let (pastas, nome) = match relativo.rfind(['\\', '/']) {
        Some(i) => (&relativo[..i], &relativo[i + 1..]),
        None => ("", relativo),
    };
    conn.execute("DELETE FROM busca WHERE rowid = ?1", [id])?;
    conn.execute(
        "INSERT INTO busca (rowid, nome, pastas, ficha) VALUES (?1, ?2, ?3, ?4)",
        params![id, nome, pastas, ficha],
    )?;
    Ok(())
}

/// Transforma o que a pessoa digitou numa consulta do índice: cada palavra entre aspas
/// (para não ser lida como comando) e com * (começo de palavra).
pub fn consulta_fts(texto: &str) -> Option<String> {
    let palavras: Vec<String> = texto
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(|p| format!("\"{p}\"*"))
        .collect();
    (!palavras.is_empty()).then(|| palavras.join(" "))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filtros {
    #[serde(default)]
    pub texto: String,
    /// Pasta vigiada (acervo). `None` = todas.
    #[serde(default)]
    pub pasta: Option<String>,
    #[serde(default)]
    pub situacao: Option<String>,
    /// Faceta → valores aceitos (qualquer um deles). Facetas diferentes: todas valem.
    #[serde(default)]
    pub facetas: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentoEncontrado {
    #[serde(flatten)]
    pub documento: DocumentoListado,
    /// Pasta vigiada em que o documento está.
    pub pasta: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Contagem {
    pub valor: String,
    pub quantidade: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Resultado {
    pub total: i64,
    pub documentos: Vec<DocumentoEncontrado>,
    /// Faceta → valores com a quantidade de documentos encontrados (dos mais comuns aos menos).
    pub facetas: BTreeMap<String, Vec<Contagem>>,
    pub situacoes: Vec<Contagem>,
    pub pastas: Vec<Contagem>,
}

/// Procura nos documentos presentes das pastas vigiadas.
pub fn buscar(
    conn: &Connection,
    filtros: &Filtros,
    pastas_vigiadas: &[String],
    limite: usize,
) -> rusqlite::Result<Resultado> {
    let mut sql = String::from("SELECT d.id, d.caminho FROM documento d");
    let mut args: Vec<Value> = Vec::new();
    let consulta = consulta_fts(&filtros.texto);
    if let Some(q) = &consulta {
        sql.push_str(" JOIN busca ON busca.rowid = d.id AND busca MATCH ?");
        args.push(Value::Text(q.clone()));
    }
    sql.push_str(" WHERE d.ausente_desde IS NULL");

    // Só dentro das pastas vigiadas (ou da escolhida).
    let pastas: Vec<&String> = match &filtros.pasta {
        Some(p) => pastas_vigiadas.iter().filter(|x| *x == p).collect(),
        None => pastas_vigiadas.iter().collect(),
    };
    if pastas.is_empty() {
        return Ok(Resultado {
            total: 0,
            documentos: Vec::new(),
            facetas: BTreeMap::new(),
            situacoes: Vec::new(),
            pastas: Vec::new(),
        });
    }
    let prefixos: Vec<(String, String)> =
        pastas.iter().map(|p| ((*p).clone(), prefixo_da_pasta(p))).collect();
    sql.push_str(" AND (");
    for (i, (_, prefixo)) in prefixos.iter().enumerate() {
        if i > 0 {
            sql.push_str(" OR ");
        }
        sql.push_str("substr(d.caminho, 1, ?) = ?");
        args.push(Value::Integer(prefixo.chars().count() as i64));
        args.push(Value::Text(prefixo.clone()));
    }
    sql.push(')');

    if let Some(s) = &filtros.situacao {
        if s == "sem_esquema" {
            sql.push_str(" AND d.situacao IS NULL");
        } else {
            sql.push_str(" AND d.situacao = ?");
            args.push(Value::Text(s.clone()));
        }
    }
    for (faceta, valores) in &filtros.facetas {
        if valores.is_empty() {
            continue;
        }
        let marcas = vec!["?"; valores.len()].join(", ");
        sql.push_str(&format!(
            " AND d.id IN (SELECT documento_id FROM ficha WHERE faceta = ? AND valor IN ({marcas}))"
        ));
        args.push(Value::Text(faceta.clone()));
        args.extend(valores.iter().map(|v| Value::Text(v.clone())));
    }
    sql.push_str(if consulta.is_some() { " ORDER BY bm25(busca, 10.0, 2.0, 5.0), d.caminho" } else { " ORDER BY d.caminho" });

    let encontrados: Vec<(i64, String)> = {
        let mut st = conn.prepare(&sql)?;
        let linhas = st.query_map(params_from_iter(args.iter()), |l| Ok((l.get(0)?, l.get(1)?)))?;
        linhas.collect::<rusqlite::Result<_>>()?
    };

    // Guarda o conjunto encontrado numa tabela temporária, para as contagens.
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS resultado_busca (id INTEGER PRIMARY KEY);
         DELETE FROM resultado_busca;",
    )?;
    {
        let mut st = conn.prepare_cached("INSERT INTO resultado_busca (id) VALUES (?1)")?;
        for (id, _) in &encontrados {
            st.execute([id])?;
        }
    }
    let contar = |sql: &str| -> rusqlite::Result<Vec<(String, String, i64)>> {
        let mut st = conn.prepare(sql)?;
        let linhas = st.query_map([], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)))?;
        linhas.collect()
    };
    let mut facetas: BTreeMap<String, Vec<Contagem>> = BTreeMap::new();
    for (faceta, valor, quantidade) in contar(
        "SELECT f.faceta, f.valor, count(DISTINCT f.documento_id)
           FROM ficha f JOIN resultado_busca r ON r.id = f.documento_id
          GROUP BY f.faceta, f.valor
          ORDER BY 3 DESC, 2",
    )? {
        facetas.entry(faceta).or_default().push(Contagem { valor, quantidade });
    }
    let situacoes = contar(
        "SELECT '', coalesce(d.situacao, 'sem_esquema'), count(*)
           FROM documento d JOIN resultado_busca r ON r.id = d.id
          GROUP BY 2 ORDER BY 3 DESC",
    )?
    .into_iter()
    .map(|(_, valor, quantidade)| Contagem { valor, quantidade })
    .collect();

    let pasta_de = |caminho: &str| -> String {
        prefixos
            .iter()
            .find(|(_, prefixo)| caminho.starts_with(prefixo.as_str()))
            .map(|(p, _)| p.clone())
            .unwrap_or_default()
    };
    let mut por_pasta: BTreeMap<String, i64> = BTreeMap::new();
    for (_, caminho) in &encontrados {
        *por_pasta.entry(pasta_de(caminho)).or_default() += 1;
    }

    let primeiros: Vec<i64> = encontrados.iter().take(limite).map(|(id, _)| *id).collect();
    let documentos = catalogo::documentos_por_id(conn, &primeiros)?
        .into_iter()
        .map(|d| {
            let pasta = pasta_de(&d.caminho);
            DocumentoEncontrado { documento: d, pasta }
        })
        .collect();

    Ok(Resultado {
        total: encontrados.len() as i64,
        documentos,
        facetas,
        situacoes,
        pastas: por_pasta
            .into_iter()
            .map(|(valor, quantidade)| Contagem { valor, quantidade })
            .collect(),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::acervo::{self, Esquemas, criar_esquema};
    use crate::{esquema::MODELOS, ficha, varredura};
    use std::fs;

    #[test]
    fn consulta_protege_e_usa_comeco_de_palavra() {
        assert_eq!(consulta_fts("lc 214").unwrap(), "\"lc\"* \"214\"*");
        assert_eq!(consulta_fts("2026-11 \"DAS\" OR").unwrap(), "\"2026\"* \"11\"* \"DAS\"* \"OR\"*");
        assert!(consulta_fts("  - _ ").is_none());
    }

    struct Cenario {
        _dir: tempfile::TempDir,
        raiz: std::path::PathBuf,
        conn: Connection,
        pastas: Vec<String>,
    }

    fn cenario() -> Cenario {
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap().join("PESSOA JURIDICA");
        let cli = raiz.join("0123 - EMPRESA EXEMPLO");
        let mes = cli.join("20_FISCAL").join("2026").join("2026-11");
        let cad = cli.join("00_PERMANENTE").join("01_CADASTRO");
        fs::create_dir_all(&mes).unwrap();
        fs::create_dir_all(&cad).unwrap();
        fs::write(mes.join("2026-11_0123_DAS_GUIA.pdf"), "das").unwrap();
        fs::write(mes.join("2026-11_0123_DCTFWEB_RECIBO.pdf"), "dctf").unwrap();
        fs::write(cad.join("Inscrição Estadual.pdf"), "ie").unwrap();
        criar_esquema(&raiz, MODELOS[0].2).unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        let estado = Esquemas::default().recarregar(&raiz);
        acervo::atualizar_fichas(&mut conn, &raiz, &estado, None).unwrap();
        let pastas = vec![raiz.to_string_lossy().into_owned()];
        Cenario { _dir: dir, raiz, conn, pastas }
    }

    fn achar(c: &Cenario, f: Filtros) -> Resultado {
        buscar(&c.conn, &f, &c.pastas, 100).unwrap()
    }

    fn texto(t: &str) -> Filtros {
        Filtros { texto: t.into(), ..Default::default() }
    }

    #[test]
    fn acha_pelo_nome_sem_acento_e_pelo_comeco() {
        let c = cenario();
        assert_eq!(achar(&c, texto("inscricao")).total, 1);
        assert_eq!(achar(&c, texto("INSCR estad")).total, 1);
        assert_eq!(achar(&c, texto("das 2026-11")).total, 1);
        assert_eq!(achar(&c, texto("2026-11")).total, 2);
        assert_eq!(achar(&c, texto("nada disso")).total, 0);
        assert_eq!(achar(&c, texto("")).total, 3, "sem texto: todos");
    }

    #[test]
    fn acha_pela_ficha_e_pelo_nome_do_tipo() {
        let c = cenario();
        // "Recibo" está na ficha (tipo do arquivo) e "Simples" no nome do tipo DAS.
        let r = achar(&c, texto("simples nacional"));
        assert_eq!(r.total, 1);
        assert!(r.documentos[0].documento.caminho.ends_with("DAS_GUIA.pdf"));
        assert_eq!(r.documentos[0].pasta, c.pastas[0]);
        // Pelo nome do cliente (pasta do dossiê).
        assert_eq!(achar(&c, texto("empresa exemplo")).total, 3);
    }

    #[test]
    fn filtros_e_contagens() {
        let c = cenario();
        let r = achar(&c, texto(""));
        let tipos = &r.facetas["tipo_documento"];
        assert!(tipos.iter().any(|x| x.valor == "DAS" && x.quantidade == 1));
        assert!(r.situacoes.iter().any(|x| x.valor == "no_padrao" && x.quantidade == 2));

        let mut f = texto("");
        f.facetas.insert("tipo_arquivo".into(), vec!["GUIA".into(), "RECIBO".into()]);
        assert_eq!(achar(&c, f.clone()).total, 2, "valores da mesma faceta: qualquer um");
        f.facetas.insert("tipo_documento".into(), vec!["DAS".into()]);
        assert_eq!(achar(&c, f).total, 1, "facetas diferentes: todas");

        let f = Filtros { situacao: Some("fora_do_padrao".into()), ..Default::default() };
        assert_eq!(achar(&c, f).total, 1);
        let f = Filtros { pasta: Some("/outra".into()), ..Default::default() };
        assert_eq!(achar(&c, f).total, 0);
    }

    #[test]
    fn ficha_manual_entra_na_busca_e_ausente_sai() {
        let mut c = cenario();
        let id: i64 = c
            .conn
            .query_row("SELECT id FROM documento WHERE caminho LIKE '%Estadual.pdf'", [], |l| l.get(0))
            .unwrap();
        let estado = Esquemas::default().recarregar(&c.raiz);
        ficha::salvar(
            &mut c.conn,
            id,
            &c.raiz,
            &estado,
            &[ficha::Alteracao { faceta: "orgao".into(), valores: Some(vec!["SEFAZ-SP".into()]) }],
        )
        .unwrap();
        assert_eq!(achar(&c, texto("sefaz")).total, 1);

        fs::remove_file(c.raiz.join("0123 - EMPRESA EXEMPLO/00_PERMANENTE/01_CADASTRO/Inscrição Estadual.pdf")).unwrap();
        varredura::varrer(&mut c.conn, &c.raiz, |_| {}).unwrap();
        assert_eq!(achar(&c, texto("sefaz")).total, 0, "ausente não aparece");
    }
}
