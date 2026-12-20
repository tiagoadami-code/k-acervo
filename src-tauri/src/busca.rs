//! Busca por nome e ficha, com filtros por faceta e contagem de cada valor.
//!
//! O índice (tabela `busca`, FTS5) tem uma linha por documento: o nome do arquivo, as pastas
//! a partir da pasta vigiada e os valores da ficha. Ele é refeito junto com a ficha
//! (`acervo::atualizar_fichas`), então acompanha o vigia de pastas e as edições manuais.
//!
//! Tolerância: acentos e maiúsculas são ignorados, e cada palavra digitada vale como começo
//! de palavra ("insc" acha "inscrição"). Todas as palavras precisam aparecer.
//!
//! O conteúdo (texto dos PDFs, lido por `conteudo`) fica noutro índice, uma linha por página.

use crate::catalogo::{self, DocumentoListado};
use crate::conteudo;
use crate::varredura::prefixo_da_pasta;
use rusqlite::{Connection, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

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

/// Letras digitadas a partir das quais o conteúdo também é consultado.
const MINIMO_LETRAS_CONTEUDO: usize = 3;
/// Teto de páginas achadas no conteúdo (as mais relevantes), para a busca não travar.
const MAXIMO_PAGINAS_ACHADAS: usize = 20_000;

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
    /// Se as palavras foram achadas no texto: o trecho (palavras entre as marcas
    /// `conteudo::MARCA_INICIO` e `MARCA_FIM`) e a página (0 = arquivo sem páginas).
    pub trecho: Option<String>,
    pub pagina: Option<i64>,
    /// Quantas páginas têm todas as palavras.
    pub paginas_achadas: i64,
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
    /// Quantos foram achados pelo nome ou pela ficha, e quantos só pelo conteúdo.
    pub pelo_nome: i64,
    pub pelo_conteudo: i64,
}

/// Procura nos documentos presentes das pastas vigiadas: pelo nome, pela ficha e pelo
/// conteúdo. Primeiro vêm os achados pelo nome ou pela ficha; depois, os achados só no texto.
/// No texto, todas as palavras precisam estar na mesma página.
pub fn buscar(
    conn: &Connection,
    filtros: &Filtros,
    pastas_vigiadas: &[String],
    limite: usize,
) -> rusqlite::Result<Resultado> {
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
            pelo_nome: 0,
            pelo_conteudo: 0,
        });
    }
    let prefixos: Vec<(String, String)> =
        pastas.iter().map(|p| ((*p).clone(), prefixo_da_pasta(p))).collect();

    // Condições dos filtros, comuns às duas consultas.
    let mut cond = String::from(" WHERE d.ausente_desde IS NULL AND (");
    let mut cond_args: Vec<Value> = Vec::new();
    for (i, (_, prefixo)) in prefixos.iter().enumerate() {
        if i > 0 {
            cond.push_str(" OR ");
        }
        cond.push_str("substr(d.caminho, 1, ?) = ?");
        cond_args.push(Value::Integer(prefixo.chars().count() as i64));
        cond_args.push(Value::Text(prefixo.clone()));
    }
    cond.push(')');
    if let Some(s) = &filtros.situacao {
        if s == "sem_esquema" {
            cond.push_str(" AND d.situacao IS NULL");
        } else {
            cond.push_str(" AND d.situacao = ?");
            cond_args.push(Value::Text(s.clone()));
        }
    }
    for (faceta, valores) in &filtros.facetas {
        if valores.is_empty() {
            continue;
        }
        let marcas = vec!["?"; valores.len()].join(", ");
        cond.push_str(&format!(
            " AND d.id IN (SELECT documento_id FROM ficha WHERE faceta = ? AND valor IN ({marcas}))"
        ));
        cond_args.push(Value::Text(faceta.clone()));
        cond_args.extend(valores.iter().map(|v| Value::Text(v.clone())));
    }

    let consulta = consulta_fts(&filtros.texto);
    let com_consulta = |q: &str| -> Vec<Value> {
        let mut a = vec![Value::Text(q.to_string())];
        a.extend(cond_args.iter().cloned());
        a
    };

    // Pelo nome e pela ficha.
    let pelo_nome: Vec<(i64, String)> = {
        let (sql, args) = match &consulta {
            Some(q) => (
                format!(
                    "SELECT d.id, d.caminho FROM documento d
                       JOIN busca ON busca.rowid = d.id AND busca MATCH ?{cond}
                      ORDER BY bm25(busca, 10.0, 2.0, 5.0), d.caminho"
                ),
                com_consulta(q),
            ),
            None => (
                format!("SELECT d.id, d.caminho FROM documento d{cond} ORDER BY d.caminho"),
                cond_args.clone(),
            ),
        };
        let mut st = conn.prepare(&sql)?;
        let linhas = st.query_map(params_from_iter(args.iter()), |l| Ok((l.get(0)?, l.get(1)?)))?;
        linhas.collect::<rusqlite::Result<_>>()?
    };

    // Pelo conteúdo: uma linha por página achada, da mais relevante para a menos.
    // Só a partir de 3 letras: "d" acharia quase todas as páginas.
    let letras = filtros.texto.chars().filter(|c| c.is_alphanumeric()).count();
    let pelo_texto: Vec<(i64, String, i64, i64)> = match &consulta {
        Some(q) if letras >= MINIMO_LETRAS_CONTEUDO => {
            let sql = format!(
                "SELECT d.id, d.caminho, conteudo_texto.rowid, conteudo_texto.pagina
                   FROM conteudo_texto JOIN documento d ON d.hash = conteudo_texto.hash{cond}
                    AND conteudo_texto MATCH ?
                  ORDER BY bm25(conteudo_texto) LIMIT {MAXIMO_PAGINAS_ACHADAS}"
            );
            let mut args = cond_args.clone();
            args.push(Value::Text(q.clone()));
            let mut st = conn.prepare(&sql)?;
            let linhas = st.query_map(params_from_iter(args.iter()), |l| {
                Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?))
            })?;
            linhas.collect::<rusqlite::Result<_>>()?
        }
        _ => Vec::new(),
    };

    let total_pelo_nome = pelo_nome.len() as i64;
    let mut encontrados = pelo_nome;
    let mut ja: HashSet<i64> = encontrados.iter().map(|(id, _)| *id).collect();
    // Documento → (linha da melhor página, página, quantas páginas).
    let mut no_texto: HashMap<i64, (i64, i64, i64)> = HashMap::new();
    for (id, caminho, rowid, pagina) in pelo_texto {
        no_texto.entry(id).and_modify(|e| e.2 += 1).or_insert((rowid, pagina, 1));
        if ja.insert(id) {
            encontrados.push((id, caminho));
        }
    }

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
    let mut documentos = Vec::with_capacity(primeiros.len());
    for d in catalogo::documentos_por_id(conn, &primeiros)? {
        let pasta = pasta_de(&d.caminho);
        let (trecho, pagina, paginas_achadas) = match (no_texto.get(&d.id), &consulta) {
            (Some(&(rowid, pagina, n)), Some(q)) => {
                (conteudo::trecho(conn, rowid, q)?, Some(pagina), n)
            }
            _ => (None, None, 0),
        };
        documentos.push(DocumentoEncontrado { documento: d, pasta, trecho, pagina, paginas_achadas });
    }

    Ok(Resultado {
        total: encontrados.len() as i64,
        documentos,
        facetas,
        situacoes,
        pastas: por_pasta
            .into_iter()
            .map(|(valor, quantidade)| Contagem { valor, quantidade })
            .collect(),
        pelo_nome: total_pelo_nome,
        pelo_conteudo: encontrados.len() as i64 - total_pelo_nome,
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

    #[test]
    fn acha_pelo_conteudo_com_trecho_e_pagina() {
        let Some(l) = conteudo::testes::leitor() else { return };
        let mut c = cenario();
        let pdf = conteudo::testes::pdf_com_paginas(
            l,
            &["Lei Complementar", "O split payment ocorre no pagamento", "Split payment de novo"],
        );
        let cad = c.raiz.join("0123 - EMPRESA EXEMPLO/00_PERMANENTE/01_CADASTRO");
        fs::write(cad.join("Norma.pdf"), &pdf).unwrap();
        fs::write(cad.join("Nota.txt"), "Lembrete: pedir o recibo da DAS").unwrap();
        varredura::varrer(&mut c.conn, &c.raiz, |_| {}).unwrap();
        let conn = std::sync::Arc::new(std::sync::Mutex::new(c.conn));
        conteudo::rodada(&conn, l, &|_| {});
        c.conn = std::sync::Arc::into_inner(conn).unwrap().into_inner().unwrap();

        let r = achar(&c, texto("split pagamento"));
        assert_eq!((r.total, r.pelo_nome, r.pelo_conteudo), (1, 0, 1));
        let d = &r.documentos[0];
        assert!(d.documento.caminho.ends_with("Norma.pdf"));
        assert_eq!(d.pagina, Some(2), "as duas palavras só estão juntas na página 2");
        assert_eq!(d.paginas_achadas, 1);
        let t = d.trecho.as_deref().unwrap();
        assert!(t.contains(&format!("{}split{}", conteudo::MARCA_INICIO, conteudo::MARCA_FIM)), "{t:?}");
        assert_eq!(achar(&c, texto("split payment")).documentos[0].paginas_achadas, 2);

        // Achado pelo nome vem antes do achado só no texto; arquivo de texto não tem página.
        let r = achar(&c, texto("das"));
        assert_eq!((r.pelo_nome, r.pelo_conteudo), (1, 1));
        assert_eq!(achar(&c, texto("da")).pelo_conteudo, 0, "menos de 3 letras: só nome e ficha");
        assert!(r.documentos[0].documento.caminho.ends_with("DAS_GUIA.pdf"));
        assert_eq!(r.documentos[1].pagina, Some(0));

        // Os filtros valem também para o conteúdo.
        let mut f = texto("split");
        f.situacao = Some("no_padrao".into());
        assert_eq!(achar(&c, f).total, 0);
    }
}
