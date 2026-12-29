//! Visões: buscas salvas (texto e filtros) que funcionam como pastas virtuais.
//! Ficam só no catálogo; os arquivos não são tocados.

use crate::busca::Filtros;
use rusqlite::{Connection, ErrorCode, params};
use serde::Serialize;

/// Tamanho máximo do nome de uma visão.
const NOME_MAXIMO: usize = 80;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Visao {
    pub id: i64,
    pub nome: String,
    pub filtros: Filtros,
}

fn agora() -> String {
    // Segundos desde 1970: basta para ordenar e não depende do fuso.
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

/// Todas as visões, por nome (sem diferença de maiúsculas e acentos).
pub fn listar(conn: &Connection) -> rusqlite::Result<Vec<Visao>> {
    let mut st = conn.prepare("SELECT id, nome, filtros FROM visao")?;
    let mut lista: Vec<Visao> = st
        .query_map([], |l| {
            let filtros: String = l.get(2)?;
            Ok(Visao { id: l.get(0)?, nome: l.get(1)?, filtros: serde_json::from_str(&filtros).unwrap_or_default() })
        })?
        .collect::<rusqlite::Result<_>>()?;
    lista.sort_by_cached_key(|v| crate::esquema::normalizar(&v.nome));
    Ok(lista)
}

pub fn obter(conn: &Connection, id: i64) -> rusqlite::Result<Option<Visao>> {
    Ok(listar(conn)?.into_iter().find(|v| v.id == id))
}

/// Cria (sem `id`) ou altera uma visão. Devolve o número dela.
pub fn salvar(conn: &Connection, id: Option<i64>, nome: &str, filtros: &Filtros) -> Result<i64, String> {
    let nome = nome.split_whitespace().collect::<Vec<_>>().join(" ");
    if nome.is_empty() {
        return Err("Dê um nome à visão.".into());
    }
    if nome.chars().count() > NOME_MAXIMO {
        return Err(format!("O nome da visão pode ter no máximo {NOME_MAXIMO} letras."));
    }
    let json = serde_json::to_string(filtros).map_err(|e| e.to_string())?;
    let resultado = match id {
        None => conn
            .execute(
                "INSERT INTO visao (nome, filtros, criada_em, alterada_em) VALUES (?1, ?2, ?3, ?3)",
                params![nome, json, agora()],
            )
            .map(|_| conn.last_insert_rowid()),
        Some(id) => conn
            .execute(
                "UPDATE visao SET nome = ?1, filtros = ?2, alterada_em = ?3 WHERE id = ?4",
                params![nome, json, agora(), id],
            )
            .and_then(|n| if n == 0 { Err(rusqlite::Error::QueryReturnedNoRows) } else { Ok(id) }),
    };
    resultado.map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::ConstraintViolation => {
            format!("Já existe uma visão chamada \"{nome}\".")
        }
        rusqlite::Error::QueryReturnedNoRows => "A visão não existe mais.".into(),
        e => format!("Erro no catálogo: {e}"),
    })
}

/// Exclui a visão (só a busca salva; nenhum documento é afetado).
pub fn excluir(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM visao WHERE id = ?1", [id])? > 0)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::catalogo;

    #[test]
    fn salva_altera_e_exclui() {
        let conn = catalogo::abrir_em_memoria().unwrap();
        let mut f = Filtros { texto: "das".into(), ..Default::default() };
        f.detalhes.insert("competencia".into(), vec!["2026-05".into()]);
        let id = salvar(&conn, None, "  DAS   de maio – Ação ", &f).unwrap();
        let v = obter(&conn, id).unwrap().unwrap();
        assert_eq!(v.nome, "DAS de maio – Ação");
        assert_eq!(v.filtros, f);

        // Nome repetido (sem diferença de maiúsculas) e nome vazio.
        assert!(salvar(&conn, None, "das DE MAIO – Ação", &f).unwrap_err().contains("Já existe"));
        assert!(salvar(&conn, None, "   ", &f).is_err());

        let id2 = salvar(&conn, None, "Alvarás", &Filtros::default()).unwrap();
        let nomes: Vec<String> = listar(&conn).unwrap().into_iter().map(|v| v.nome).collect();
        assert_eq!(nomes, ["Alvarás", "DAS de maio – Ação"]);

        // Alterar o nome e os filtros mantém o número.
        f.texto = "guia".into();
        assert_eq!(salvar(&conn, Some(id), "Guias de maio", &f).unwrap(), id);
        assert_eq!(obter(&conn, id).unwrap().unwrap().filtros.texto, "guia");
        assert!(salvar(&conn, Some(id), "Alvarás", &f).is_err());

        assert!(excluir(&conn, id2).unwrap());
        assert!(!excluir(&conn, id2).unwrap());
        assert!(salvar(&conn, Some(id2), "X", &f).unwrap_err().contains("não existe"));
        assert_eq!(listar(&conn).unwrap().len(), 1);
    }
}
