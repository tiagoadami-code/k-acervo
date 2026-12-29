//! Gabinetes: cada pasta vigiada com o seu esquema, e a ficha automática dos documentos.

use crate::esquema::{ARQUIVO_ESQUEMA, EsquemaCompilado, DETALHE_TIPO};
use crate::varredura::prefixo_da_pasta;
use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Situação do esquema de uma pasta vigiada.
#[derive(Clone)]
pub enum EstadoEsquema {
    /// A pasta não tem arquivo de esquema.
    Sem,
    Carregado(Arc<EsquemaCompilado>),
    /// O arquivo existe, mas tem erro. As fichas ficam como estavam até ser corrigido.
    ComErro(String),
}

/// Esquemas carregados, por pasta raiz do gabinete.
#[derive(Default)]
pub struct Esquemas {
    mapa: Mutex<HashMap<PathBuf, EstadoEsquema>>,
}

impl Esquemas {
    /// Esquema da pasta (lido do disco na primeira vez).
    pub fn obter(&self, raiz: &Path) -> EstadoEsquema {
        if let Some(e) = self.mapa.lock().ok().and_then(|m| m.get(raiz).cloned()) {
            return e;
        }
        self.recarregar(raiz)
    }

    /// Lê de novo o arquivo de esquema da pasta.
    pub fn recarregar(&self, raiz: &Path) -> EstadoEsquema {
        let estado = match EsquemaCompilado::da_pasta(raiz) {
            None => EstadoEsquema::Sem,
            Some(Ok(e)) => EstadoEsquema::Carregado(Arc::new(e)),
            Some(Err(e)) => EstadoEsquema::ComErro(e),
        };
        if let Ok(mut m) = self.mapa.lock() {
            m.insert(raiz.to_path_buf(), estado.clone());
        }
        estado
    }

    pub fn esquecer(&self, raiz: &Path) {
        if let Ok(mut m) = self.mapa.lock() {
            m.remove(raiz);
        }
    }
}

/// Cria o arquivo de esquema na pasta a partir de um modelo. Nunca substitui um que já exista.
pub fn criar_esquema(raiz: &Path, texto: &str) -> Result<(), String> {
    use std::io::Write;
    let arquivo = raiz.join(ARQUIVO_ESQUEMA);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&arquivo)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                format!("A pasta já tem um esquema ({ARQUIVO_ESQUEMA}).")
            }
            _ => format!("Não foi possível criar {}: {e}", arquivo.display()),
        })?;
    f.write_all(texto.as_bytes()).map_err(|e| e.to_string())
}

/// O que aconteceu com o arquivo de esquema ao trocar a gaveta pela pasta acima.
#[derive(Debug, PartialEq, Eq)]
pub enum EsquemaLevado {
    /// O arquivo foi movido da gaveta para a pasta acima.
    Movido,
    /// A pasta acima já tinha esquema: o da gaveta ficou onde estava (é ignorado lá).
    PastaAcimaJaTinha,
    /// A gaveta não tinha arquivo de esquema.
    SemEsquema,
}

/// Leva o arquivo de esquema da pasta para a pasta acima. Nunca substitui um que já exista.
pub fn levar_esquema_para_cima(raiz: &Path) -> Result<(PathBuf, EsquemaLevado), String> {
    let acima = raiz.parent().ok_or("A pasta não tem pasta acima.")?.to_path_buf();
    let origem = raiz.join(ARQUIVO_ESQUEMA);
    let destino = acima.join(ARQUIVO_ESQUEMA);
    if !origem.is_file() {
        return Ok((acima, EsquemaLevado::SemEsquema));
    }
    if destino.exists() {
        return Ok((acima, EsquemaLevado::PastaAcimaJaTinha));
    }
    std::fs::rename(&origem, &destino)
        .map_err(|e| format!("Não foi possível mover o arquivo de esquema: {e}"))?;
    Ok((acima, EsquemaLevado::Movido))
}

/// Refaz a parte automática da ficha (e a situação) dos documentos presentes da pasta.
/// `ids` = só esses documentos; `None` = todos. Valores manuais nunca são tocados, e uma
/// detalhe com valor manual não recebe valor automático.
/// Com esquema com erro, nada muda.
pub fn atualizar_fichas(
    conn: &mut Connection,
    raiz: &Path,
    estado: &EstadoEsquema,
    ids: Option<&[i64]>,
) -> Result<usize, String> {
    let esquema = match estado {
        EstadoEsquema::ComErro(_) => return Ok(0),
        EstadoEsquema::Sem => None,
        EstadoEsquema::Carregado(e) => Some(e.as_ref()),
    };
    let erro_bd = |e: rusqlite::Error| format!("Erro no catálogo: {e}");
    let prefixo = prefixo_da_pasta(&raiz.to_string_lossy());
    let n = prefixo.chars().count() as i64;
    let tx = conn.transaction().map_err(erro_bd)?;

    let documentos: Vec<(i64, String)> = {
        let mut st = tx
            .prepare(
                "SELECT id, caminho FROM documento
                  WHERE ausente_desde IS NULL AND substr(caminho, 1, ?1) = ?2",
            )
            .map_err(erro_bd)?;
        let linhas = st
            .query_map(params![n, prefixo], |l| Ok((l.get(0)?, l.get(1)?)))
            .map_err(erro_bd)?;
        let todos: Vec<(i64, String)> = linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)?;
        match ids {
            None => todos,
            Some(ids) => todos.into_iter().filter(|(id, _)| ids.contains(id)).collect(),
        }
    };

    for (id, caminho) in &documentos {
        tx.execute("DELETE FROM ficha WHERE documento_id = ?1 AND origem = 'automatica'", [id])
            .map_err(erro_bd)?;
        let relativo = &caminho[prefixo.len()..];
        let Some(esquema) = esquema else {
            tx.execute("UPDATE documento SET situacao = NULL, motivo = NULL WHERE id = ?1", [id])
                .map_err(erro_bd)?;
            indexar_documento(&tx, *id, relativo, None).map_err(erro_bd)?;
            continue;
        };
        let c = esquema.classificar(Path::new(relativo));
        // Detalhes com valor manual: o automático não entra (o manual vence).
        let manuais: Vec<String> = {
            let mut st = tx
                .prepare_cached(
                    "SELECT DISTINCT detalhe FROM ficha WHERE documento_id = ?1 AND origem = 'manual'",
                )
                .map_err(erro_bd)?;
            let linhas = st.query_map([id], |l| l.get(0)).map_err(erro_bd)?;
            linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)?
        };
        for (detalhe, valor) in c.valores.iter().filter(|(f, _)| !manuais.contains(f)) {
            tx.execute(
                "INSERT OR IGNORE INTO ficha (documento_id, detalhe, valor, origem)
                 VALUES (?1, ?2, ?3, 'automatica')",
                params![id, detalhe, valor],
            )
            .map_err(erro_bd)?;
        }
        tx.execute(
            "UPDATE documento SET situacao = ?2, motivo = ?3 WHERE id = ?1",
            params![id, c.situacao.codigo(), c.motivo],
        )
        .map_err(erro_bd)?;
        indexar_documento(&tx, *id, relativo, Some(esquema)).map_err(erro_bd)?;
    }
    tx.commit().map_err(erro_bd)?;
    Ok(documentos.len())
}

/// Regrava o documento no índice de busca: nome, pastas e a ficha atual (manual e automática),
/// com o nome completo dos tipos de arquivo.
fn indexar_documento(
    conn: &Connection,
    id: i64,
    relativo: &str,
    esquema: Option<&EsquemaCompilado>,
) -> rusqlite::Result<()> {
    let valores: Vec<(String, String)> = {
        let mut st = conn.prepare_cached("SELECT detalhe, valor FROM ficha WHERE documento_id = ?1")?;
        let linhas = st.query_map([id], |l| Ok((l.get(0)?, l.get(1)?)))?;
        linhas.collect::<rusqlite::Result<_>>()?
    };
    let mut texto: Vec<String> = Vec::new();
    for (detalhe, valor) in valores {
        if detalhe == DETALHE_TIPO {
            if let Some(t) = esquema.and_then(|e| e.esquema.tipos.iter().find(|t| t.codigo == valor)) {
                texto.push(t.nome.clone());
            }
        }
        texto.push(valor);
    }
    crate::busca::indexar(conn, id, relativo, &texto.join(" · "))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{catalogo, esquema::MODELOS, varredura};
    use std::fs;

    #[test]
    fn esquema_sobe_para_a_pasta_acima_sem_substituir() {
        let dir = tempfile::tempdir().unwrap();
        let gaveta = dir.path().join("PESSOA JURIDICA").join("0002 - CLIENTE");
        fs::create_dir_all(&gaveta).unwrap();
        assert_eq!(levar_esquema_para_cima(&gaveta).unwrap().1, EsquemaLevado::SemEsquema);
        fs::write(gaveta.join(ARQUIVO_ESQUEMA), "meu").unwrap();
        let (acima, r) = levar_esquema_para_cima(&gaveta).unwrap();
        assert_eq!(r, EsquemaLevado::Movido);
        assert_eq!(fs::read_to_string(acima.join(ARQUIVO_ESQUEMA)).unwrap(), "meu");
        assert!(!gaveta.join(ARQUIVO_ESQUEMA).exists());
        fs::write(gaveta.join(ARQUIVO_ESQUEMA), "outro").unwrap();
        assert_eq!(levar_esquema_para_cima(&gaveta).unwrap().1, EsquemaLevado::PastaAcimaJaTinha);
        assert_eq!(fs::read_to_string(acima.join(ARQUIVO_ESQUEMA)).unwrap(), "meu", "não substitui");
    }

    #[test]
    fn ficha_automatica_segue_o_esquema() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap();
        let mes = raiz.join("0123 - EMPRESA EXEMPLO").join("20_FISCAL").join("2026").join("2026-11");
        fs::create_dir_all(&mes).unwrap();
        fs::write(mes.join("2026-11_0123_DAS_GUIA.pdf"), "das").unwrap();
        fs::write(mes.join("guia qualquer.pdf"), "x").unwrap();

        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        let esquemas = Esquemas::default();
        assert!(matches!(esquemas.obter(&raiz), EstadoEsquema::Sem));

        criar_esquema(&raiz, MODELOS[0].2).unwrap();
        assert!(criar_esquema(&raiz, "outro").is_err(), "nunca substitui");
        let estado = esquemas.recarregar(&raiz);
        assert_eq!(atualizar_fichas(&mut conn, &raiz, &estado, None).unwrap(), 2);

        let prefixo = prefixo_da_pasta(&raiz.to_string_lossy());
        let docs = catalogo::listar_documentos(&conn, &prefixo, None, 10).unwrap();
        let das = docs.iter().find(|d| d.caminho.ends_with("DAS_GUIA.pdf")).unwrap();
        assert_eq!(das.situacao.as_deref(), Some("no_padrao"));
        assert!(das.ficha.iter().any(|v| v.detalhe == "competencia" && v.valor == "2026-11"));
        let outro = docs.iter().find(|d| d.caminho.ends_with("qualquer.pdf")).unwrap();
        assert_eq!(outro.situacao.as_deref(), Some("fora_do_padrao"));

        // O arquivo de esquema não vira documento.
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 2);

        // Sem esquema, a parte automática some.
        atualizar_fichas(&mut conn, &raiz, &EstadoEsquema::Sem, None).unwrap();
        let docs = catalogo::listar_documentos(&conn, &prefixo, None, 10).unwrap();
        assert!(docs.iter().all(|d| d.situacao.is_none() && d.ficha.is_empty()));
    }
}
