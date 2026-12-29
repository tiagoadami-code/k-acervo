//! Navegação em 4 áreas: gavetas, pastas em árvore, arquivos e detalhes.
//!
//! As pastas vêm do disco (assim aparecem também as pastas vazias do modelo de pastas); as
//! contagens e os arquivos vêm do catálogo. Só lê: nada é criado, movido ou renomeado.

use crate::catalogo::{self, DocumentoListado};
use crate::conteudo;
use crate::esquema::{EsquemaCompilado, normalizar};
use crate::varredura::{deve_ignorar, prefixo_da_pasta, somente_na_nuvem};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct Entrada {
    pub nome: String,
    pub caminho: String,
    /// Documentos presentes nesta pasta e em todas as de dentro.
    pub documentos: i64,
    pub tem_subpastas: bool,
    /// Pastas logo abaixo da raiz: "gaveta", "especial" (ex.: ##00_MODELOS) ou "outra"
    /// (fora do padrão das gavetas); gabinete sem gavetas: "pasta". Demais níveis: "pasta".
    pub tipo: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Raiz {
    pub pasta: String,
    pub gabinete: Option<String>,
    /// Nome da gaveta no esquema (ex.: "Cliente"); `None` = gabinete sem gavetas.
    pub nome_gaveta: Option<String>,
    pub documentos: i64,
    /// Documentos soltos na própria raiz (fora de qualquer pasta).
    pub documentos_na_raiz: i64,
    pub gavetas: Vec<Entrada>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Arquivo {
    #[serde(flatten)]
    pub documento: DocumentoListado,
    pub nome: String,
    /// Data de modificação do arquivo, em milissegundos desde 1970.
    pub modificado_em: i64,
    /// Situação da leitura do conteúdo (ver `conteudo::expressao_leitura`).
    pub leitura: String,
    pub paginas: Option<i64>,
    /// Numa visão: a página em que as palavras foram achadas no conteúdo.
    pub pagina: Option<i64>,
    /// O arquivo está só na nuvem (OneDrive/Google Drive, sem cópia no computador)?
    /// Só lê os atributos do arquivo: nada é baixado.
    pub na_nuvem: bool,
}

fn esta_na_nuvem(caminho: &str) -> bool {
    let p = Path::new(caminho);
    std::fs::symlink_metadata(p).map(|m| somente_na_nuvem(p, &m)).unwrap_or(false)
}

/// Documentos presentes dentro da pasta, contados por pasta filha (pelo nome);
/// a chave "" guarda os que estão direto na pasta.
fn contar_por_filha(conn: &Connection, pasta: &Path) -> rusqlite::Result<HashMap<String, i64>> {
    let prefixo = prefixo_da_pasta(&pasta.to_string_lossy());
    let mut st = conn.prepare_cached(
        "SELECT caminho FROM documento
          WHERE ausente_desde IS NULL AND substr(caminho, 1, ?1) = ?2",
    )?;
    let mut contagem: HashMap<String, i64> = HashMap::new();
    let linhas = st.query_map(params![prefixo.chars().count() as i64, prefixo], |l| {
        l.get::<_, String>(0)
    })?;
    for caminho in linhas {
        let caminho = caminho?;
        let resto = &caminho[prefixo.len()..];
        let filha = match resto.find(['\\', '/']) {
            Some(i) => &resto[..i],
            None => "",
        };
        *contagem.entry(filha.to_string()).or_default() += 1;
    }
    Ok(contagem)
}

fn tem_subpastas(pasta: &Path) -> bool {
    std::fs::read_dir(pasta)
        .map(|it| it.flatten().any(|e| e.file_type().is_ok_and(|t| t.is_dir()) && visivel(&e.file_name().to_string_lossy())))
        .unwrap_or(false)
}

fn visivel(nome: &str) -> bool {
    !deve_ignorar(nome) && !nome.starts_with('.') && !nome.starts_with('$')
}

/// Pastas logo abaixo de `pasta`, em ordem alfabética (sem acentos e sem maiúsculas).
pub fn subpastas(
    conn: &Connection,
    pasta: &Path,
    tipo: impl Fn(&str) -> &'static str,
) -> Result<Vec<Entrada>, String> {
    let contagem = contar_por_filha(conn, pasta).map_err(|e| e.to_string())?;
    let leitura = std::fs::read_dir(pasta)
        .map_err(|e| format!("Não foi possível abrir a pasta {}: {e}", pasta.display()))?;
    let mut lista: Vec<Entrada> = leitura
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let nome = e.file_name().to_string_lossy().into_owned();
            visivel(&nome).then(|| {
                let caminho = e.path();
                Entrada {
                    documentos: contagem.get(&nome).copied().unwrap_or(0),
                    tem_subpastas: tem_subpastas(&caminho),
                    tipo: tipo(&nome),
                    caminho: caminho.to_string_lossy().into_owned(),
                    nome,
                }
            })
        })
        .collect();
    lista.sort_by_cached_key(|e| normalizar(&e.nome));
    Ok(lista)
}

/// A raiz de um gabinete com as suas gavetas (ou, sem gavetas, as pastas de primeiro nível).
pub fn raiz(
    conn: &Connection,
    pasta: &Path,
    esquema: Option<&EsquemaCompilado>,
) -> Result<Raiz, String> {
    let contagem = contar_por_filha(conn, pasta).map_err(|e| e.to_string())?;
    let tipo = |nome: &str| esquema.map(|e| e.tipo_pasta_gaveta(nome)).unwrap_or("pasta");
    let mut gavetas = subpastas(conn, pasta, tipo)?;
    // Gavetas primeiro, depois as especiais (##...) e as outras pastas.
    let ordem = |t: &str| match t {
        "gaveta" | "pasta" => 0,
        "especial" => 1,
        _ => 2,
    };
    gavetas.sort_by_key(|e| ordem(e.tipo));
    Ok(Raiz {
        pasta: pasta.to_string_lossy().into_owned(),
        gabinete: esquema.map(|e| e.nome().to_string()),
        nome_gaveta: esquema.and_then(|e| e.nome_gaveta()).map(str::to_string),
        documentos: contagem.values().sum(),
        documentos_na_raiz: contagem.get("").copied().unwrap_or(0),
        gavetas,
    })
}

/// Documentos presentes que estão direto na pasta (não nas de dentro), por nome.
pub fn arquivos(conn: &Connection, pasta: &Path) -> rusqlite::Result<Vec<Arquivo>> {
    let prefixo = prefixo_da_pasta(&pasta.to_string_lossy());
    let sql = format!(
        "SELECT d.id, d.caminho, d.modificado_em, {}, c.paginas
           FROM documento d LEFT JOIN conteudo c ON c.hash = d.hash
          WHERE d.ausente_desde IS NULL AND substr(d.caminho, 1, ?1) = ?2",
        conteudo::expressao_leitura()
    );
    let mut st = conn.prepare(&sql)?;
    let linhas = st.query_map(params![prefixo.chars().count() as i64, prefixo], |l| {
        Ok((
            l.get::<_, i64>(0)?,
            l.get::<_, String>(1)?,
            l.get::<_, i64>(2)?,
            l.get::<_, String>(3)?,
            l.get::<_, Option<i64>>(4)?,
        ))
    })?;
    let mut diretos = Vec::new();
    for l in linhas {
        let (id, caminho, modificado, leitura, paginas) = l?;
        let resto = &caminho[prefixo.len()..];
        if !resto.contains(['\\', '/']) {
            diretos.push((id, resto.to_string(), modificado, leitura, paginas));
        }
    }
    diretos.sort_by_cached_key(|d| normalizar(&d.1));
    let ids: Vec<i64> = diretos.iter().map(|d| d.0).collect();
    let documentos = catalogo::documentos_por_id(conn, &ids)?;
    Ok(documentos
        .into_iter()
        .zip(diretos)
        .map(|(documento, (_, nome, modificado, leitura, paginas))| Arquivo {
            na_nuvem: esta_na_nuvem(&documento.caminho),
            documento,
            nome,
            modificado_em: modificado / 1_000_000,
            leitura,
            paginas,
            pagina: None,
        })
        .collect())
}

/// Documentos pelo número, na ordem pedida (para a lista de uma visão). Cada um vem com a
/// página achada no conteúdo, se houver. Os que não estão mais no catálogo são pulados.
pub fn arquivos_por_id(conn: &Connection, itens: &[(i64, Option<i64>)]) -> rusqlite::Result<Vec<Arquivo>> {
    let sql = format!(
        "SELECT d.modificado_em, {}, c.paginas
           FROM documento d LEFT JOIN conteudo c ON c.hash = d.hash
          WHERE d.id = ?1",
        conteudo::expressao_leitura()
    );
    let mut st = conn.prepare(&sql)?;
    let ids: Vec<i64> = itens.iter().map(|i| i.0).collect();
    let documentos = catalogo::documentos_por_id(conn, &ids)?;
    let mut lista = Vec::with_capacity(documentos.len());
    for documento in documentos {
        let Some((modificado, leitura, paginas)) = st
            .query_row([documento.id], |l| Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?, l.get::<_, Option<i64>>(2)?)))
            .optional()?
        else {
            continue;
        };
        let pagina = itens.iter().find(|i| i.0 == documento.id).and_then(|i| i.1);
        let nome = Path::new(&documento.caminho)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let na_nuvem = esta_na_nuvem(&documento.caminho);
        lista.push(Arquivo { documento, nome, modificado_em: modificado / 1_000_000, leitura, paginas, pagina, na_nuvem });
    }
    Ok(lista)
}

/// A pasta está dentro de uma das pastas vigiadas? (A tela só navega por elas.)
pub fn dentro_das_vigiadas(pasta: &Path, vigiadas: &[String]) -> bool {
    let p = pasta.to_string_lossy();
    vigiadas.iter().any(|v| *p == **v || p.starts_with(&prefixo_da_pasta(v)))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::gabinete::{self, Esquemas, criar_esquema};
    use crate::esquema::MODELOS;
    use crate::varredura;
    use std::fs;

    #[test]
    fn gavetas_pastas_e_arquivos() {
        let dir = tempfile::tempdir().unwrap();
        let raiz_pj = std::path::absolute(dir.path()).unwrap().join("PESSOA JURIDICA");
        let cli = raiz_pj.join("0123 - EMPRESA EXEMPLO");
        let mes = cli.join("20_FISCAL").join("2026").join("2026-11");
        fs::create_dir_all(&mes).unwrap();
        fs::create_dir_all(cli.join("00_PERMANENTE").join("01_CADASTRO")).unwrap(); // vazia
        fs::create_dir_all(raiz_pj.join("##00_MODELOS")).unwrap();
        fs::create_dir_all(raiz_pj.join("Avulsos")).unwrap();
        fs::create_dir_all(raiz_pj.join("0002 - ÁGUA BOA")).unwrap();
        fs::write(mes.join("2026-11_0123_DAS_GUIA.pdf"), "das").unwrap();
        fs::write(mes.join("b.pdf"), "b").unwrap();
        fs::write(mes.join("!fcinfo.ini"), "fc").unwrap();
        fs::write(cli.join("20_FISCAL").join("solto.pdf"), "s").unwrap();
        fs::write(raiz_pj.join("na raiz.pdf"), "r").unwrap();
        criar_esquema(&raiz_pj, MODELOS[0].2).unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut conn, &raiz_pj, |_| {}).unwrap();
        let estado = Esquemas::default().recarregar(&raiz_pj);
        gabinete::atualizar_fichas(&mut conn, &raiz_pj, &estado, None).unwrap();
        let gabinete::EstadoEsquema::Carregado(esq) = estado else { panic!() };

        let r = raiz(&conn, &raiz_pj, Some(&esq)).unwrap();
        assert_eq!(r.nome_gaveta.as_deref(), Some("Cliente"));
        assert_eq!((r.documentos, r.documentos_na_raiz), (4, 1));
        let nomes: Vec<(&str, &str, i64)> =
            r.gavetas.iter().map(|e| (e.nome.as_str(), e.tipo, e.documentos)).collect();
        assert_eq!(
            nomes,
            vec![
                ("0002 - ÁGUA BOA", "gaveta", 0),
                ("0123 - EMPRESA EXEMPLO", "gaveta", 3),
                ("##00_MODELOS", "especial", 0),
                ("Avulsos", "outra", 0),
            ]
        );

        let p = subpastas(&conn, &cli, |_| "pasta").unwrap();
        let nomes: Vec<(&str, i64, bool)> =
            p.iter().map(|e| (e.nome.as_str(), e.documentos, e.tem_subpastas)).collect();
        assert_eq!(nomes, vec![("00_PERMANENTE", 0, true), ("20_FISCAL", 3, true)]);

        let a = arquivos(&conn, &mes).unwrap();
        let nomes: Vec<&str> = a.iter().map(|x| x.nome.as_str()).collect();
        assert_eq!(nomes, vec!["2026-11_0123_DAS_GUIA.pdf", "b.pdf"], "direto na pasta, sem o !fcinfo.ini");
        assert_eq!(a[0].leitura, "pendente");
        assert!(a[0].documento.ficha.iter().any(|v| v.detalhe == "tipo_arquivo" && v.valor == "DAS"));
        assert_eq!(arquivos(&conn, &cli.join("20_FISCAL")).unwrap().len(), 1);
        assert!(a.iter().all(|x| !x.na_nuvem));

        // Arquivo que ficou só na nuvem: a lista avisa (pelos atributos, sem baixar nada).
        varredura::nuvem_de_teste::marcar(&mes.join("b.pdf"));
        let a = arquivos(&conn, &mes).unwrap();
        let nuvem: Vec<(&str, bool)> = a.iter().map(|x| (x.nome.as_str(), x.na_nuvem)).collect();
        assert_eq!(nuvem, vec![("2026-11_0123_DAS_GUIA.pdf", false), ("b.pdf", true)]);
        varredura::nuvem_de_teste::desmarcar(&mes.join("b.pdf"));

        let vigiadas = vec![raiz_pj.to_string_lossy().into_owned()];

        // Uma visão: os filtros salvos, buscados de novo, viram a lista de arquivos.
        let mut f = crate::busca::Filtros::default();
        f.detalhes.insert("tipo_arquivo".into(), vec!["DAS".into()]);
        let id = crate::visao::salvar(&conn, None, "Guias do DAS", &f).unwrap();
        let v = crate::visao::obter(&conn, id).unwrap().unwrap();
        let r = crate::busca::buscar(&conn, &v.filtros, &vigiadas, 0).unwrap();
        assert_eq!((r.total, r.documentos.len()), (1, 0), "limite 0: só a contagem");
        let r = crate::busca::buscar(&conn, &v.filtros, &vigiadas, 10).unwrap();
        let itens: Vec<(i64, Option<i64>)> = r.documentos.iter().map(|d| (d.documento.id, Some(3))).collect();
        let a = arquivos_por_id(&conn, &itens).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].nome.as_str(), a[0].pagina), ("2026-11_0123_DAS_GUIA.pdf", Some(3)));

        assert!(dentro_das_vigiadas(&mes, &vigiadas));
        assert!(dentro_das_vigiadas(&raiz_pj, &vigiadas));
        assert!(!dentro_das_vigiadas(dir.path(), &vigiadas));
    }
}
