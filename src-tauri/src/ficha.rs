//! Ficha do documento: leitura para a tela e edição manual.
//!
//! Regras:
//! - um valor manual de uma faceta toma o lugar dos valores automáticos dessa faceta;
//! - valores manuais nunca são sobrescritos pela classificação automática;
//! - "voltar ao automático" apaga os valores manuais da faceta e refaz a parte automática;
//! - a edição fica só no catálogo: nenhum arquivo é alterado.

use crate::acervo::{self, EstadoEsquema};
use crate::esquema::{EsquemaCompilado, FACETA_DOSSIE, FACETA_TIPO, TipoFaceta, normalizar, ordenar_para_lista};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct Opcao {
    pub valor: String,
    /// Texto para mostrar (ex.: nome do tipo de documento). Vazio = o próprio valor.
    pub rotulo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FacetaFicha {
    pub codigo: String,
    pub nome: String,
    /// "lista", "hierarquica", "cadastro", "data", "periodo", "texto", "numero",
    /// ou "tipo_documento" / "dossie" para as facetas do motor.
    pub tipo: String,
    pub multipla: bool,
    pub aceita_novos: bool,
    pub opcoes: Vec<Opcao>,
    pub automaticos: Vec<String>,
    pub manuais: Vec<String>,
    /// O dossiê vem da pasta e não se edita na ficha.
    pub editavel: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ficha {
    pub documento_id: i64,
    pub caminho: String,
    pub acervo: String,
    pub facetas: Vec<FacetaFicha>,
}

/// Uma alteração enviada pela tela. `valores = None`: voltar ao automático.
#[derive(Debug, Clone, Deserialize)]
pub struct Alteracao {
    pub faceta: String,
    pub valores: Option<Vec<String>>,
}

fn erro_bd(e: rusqlite::Error) -> String {
    format!("Erro no catálogo: {e}")
}

fn valores_do_documento(
    conn: &Connection,
    id: i64,
) -> Result<Vec<(String, String, String)>, String> {
    let mut st = conn
        .prepare("SELECT faceta, valor, origem FROM ficha WHERE documento_id = ?1 ORDER BY rowid")
        .map_err(erro_bd)?;
    let linhas = st
        .query_map([id], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)))
        .map_err(erro_bd)?;
    linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)
}

/// Monta a ficha do documento com todas as facetas do esquema (preenchidas ou não).
pub fn montar(conn: &Connection, id: i64, esquema: &EsquemaCompilado) -> Result<Ficha, String> {
    let caminho: String = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [id], |l| l.get(0))
        .map_err(|_| "Documento não encontrado no catálogo.".to_string())?;
    let valores = valores_do_documento(conn, id)?;
    let de = |faceta: &str, origem: &str| -> Vec<String> {
        valores
            .iter()
            .filter(|(f, _, o)| f == faceta && o == origem)
            .map(|(_, v, _)| v.clone())
            .collect()
    };
    let e = &esquema.esquema;
    let mut facetas = Vec::new();
    if let Some(d) = &e.dossie {
        facetas.push(FacetaFicha {
            codigo: FACETA_DOSSIE.into(),
            nome: d.nome.clone(),
            tipo: FACETA_DOSSIE.into(),
            multipla: false,
            aceita_novos: false,
            opcoes: Vec::new(),
            automaticos: de(FACETA_DOSSIE, "automatica"),
            manuais: de(FACETA_DOSSIE, "manual"),
            editavel: false,
        });
    }
    facetas.push(FacetaFicha {
        codigo: FACETA_TIPO.into(),
        nome: "Tipo de documento".into(),
        tipo: FACETA_TIPO.into(),
        multipla: false,
        aceita_novos: false,
        opcoes: {
            let mut o: Vec<Opcao> = e
                .tipos
                .iter()
                .map(|t| Opcao { valor: t.codigo.clone(), rotulo: t.nome.clone() })
                .collect();
            ordenar_para_lista(&mut o, |x| &x.valor);
            o
        },
        automaticos: de(FACETA_TIPO, "automatica"),
        manuais: de(FACETA_TIPO, "manual"),
        editavel: true,
    });
    for f in &e.facetas {
        facetas.push(FacetaFicha {
            codigo: f.codigo.clone(),
            nome: f.nome.clone(),
            tipo: nome_tipo(f.tipo).into(),
            multipla: f.multipla,
            aceita_novos: f.novos_valores || f.valores.is_empty(),
            opcoes: {
                let mut o: Vec<Opcao> = f
                    .valores
                    .iter()
                    .map(|v| Opcao { valor: v.clone(), rotulo: String::new() })
                    .collect();
                if !f.manter_ordem {
                    ordenar_para_lista(&mut o, |x| &x.valor);
                }
                o
            },
            automaticos: de(&f.codigo, "automatica"),
            manuais: de(&f.codigo, "manual"),
            editavel: true,
        });
    }
    Ok(Ficha { documento_id: id, caminho, acervo: e.acervo.nome.clone(), facetas })
}

fn nome_tipo(t: TipoFaceta) -> &'static str {
    match t {
        TipoFaceta::Lista => "lista",
        TipoFaceta::Hierarquica => "hierarquica",
        TipoFaceta::Data => "data",
        TipoFaceta::Periodo => "periodo",
        TipoFaceta::Texto => "texto",
        TipoFaceta::Numero => "numero",
        TipoFaceta::Cadastro => "cadastro",
    }
}

fn data_valida(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    let num = |x: &str, n: usize| x.len() == n && x.chars().all(|c| c.is_ascii_digit());
    if p.len() != 3 || !num(p[0], 4) || !num(p[1], 2) || !num(p[2], 2) {
        return false;
    }
    let (a, m, d): (u32, u32, u32) = (p[0].parse().unwrap(), p[1].parse().unwrap(), p[2].parse().unwrap());
    let bissexto = (a % 4 == 0 && a % 100 != 0) || a % 400 == 0;
    let dias = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto => 29,
        2 => 28,
        _ => return false,
    };
    (1..=dias).contains(&d)
}

fn periodo_valido(s: &str) -> bool {
    let num = |x: &str, n: usize| x.len() == n && x.chars().all(|c| c.is_ascii_digit());
    match s.split_once('-') {
        None => num(s, 4),
        Some((a, m)) => num(a, 4) && num(m, 2) && (1..=12).contains(&m.parse::<u32>().unwrap_or(0)),
    }
}

/// Confere os valores de uma faceta e devolve-os na forma do esquema (maiúsculas e acentos).
pub fn validar(esquema: &EsquemaCompilado, faceta: &str, valores: &[String]) -> Result<Vec<String>, String> {
    let e = &esquema.esquema;
    let valores: Vec<String> =
        valores.iter().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect();
    if valores.is_empty() {
        return Err("Informe ao menos um valor, ou use \"Voltar ao automático\".".into());
    }
    let mut saida: Vec<String> = Vec::new();
    let mut acrescentar = |v: String| {
        if !saida.iter().any(|x| normalizar(x) == normalizar(&v)) {
            saida.push(v);
        }
    };
    if faceta == FACETA_DOSSIE {
        return Err("O dossiê vem da pasta do documento e não se edita na ficha.".into());
    }
    if faceta == FACETA_TIPO {
        if valores.len() > 1 {
            return Err("O documento tem um só tipo de documento.".into());
        }
        let t = e
            .tipos
            .iter()
            .find(|t| normalizar(&t.codigo) == normalizar(&valores[0]))
            .ok_or_else(|| format!("Tipo de documento desconhecido: {}", valores[0]))?;
        return Ok(vec![t.codigo.clone()]);
    }
    let f = e
        .facetas
        .iter()
        .find(|f| f.codigo == faceta)
        .ok_or_else(|| format!("Faceta desconhecida: {faceta}"))?;
    if valores.len() > 1 && !f.multipla {
        return Err(format!("A faceta {} aceita um só valor.", f.nome));
    }
    for v in valores {
        match f.tipo {
            TipoFaceta::Data if !data_valida(&v) => {
                return Err(format!("{}: \"{v}\" não é uma data válida (AAAA-MM-DD).", f.nome));
            }
            TipoFaceta::Periodo if !periodo_valido(&v) => {
                return Err(format!("{}: \"{v}\" não é um período válido (AAAA-MM ou AAAA).", f.nome));
            }
            TipoFaceta::Numero
                if !v.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) =>
            {
                return Err(format!("{}: \"{v}\" não é um número.", f.nome));
            }
            TipoFaceta::Lista | TipoFaceta::Hierarquica | TipoFaceta::Cadastro => {
                match f.valores.iter().find(|x| normalizar(x) == normalizar(&v)) {
                    Some(c) => acrescentar(c.clone()),
                    None if f.novos_valores || f.valores.is_empty() => acrescentar(v),
                    None => {
                        return Err(format!(
                            "{}: \"{v}\" não está na lista. Inclua o valor na tela de cadastro.",
                            f.nome
                        ));
                    }
                }
            }
            _ => acrescentar(v),
        }
    }
    Ok(saida)
}

/// Grava as alterações manuais da ficha e refaz a parte automática do documento.
pub fn salvar(
    conn: &mut Connection,
    id: i64,
    raiz: &Path,
    estado: &EstadoEsquema,
    alteracoes: &[Alteracao],
) -> Result<(), String> {
    let EstadoEsquema::Carregado(esquema) = estado else {
        return Err("O acervo não tem esquema válido: a ficha não pode ser editada.".into());
    };
    // Valida tudo antes de gravar qualquer coisa.
    let mut validas: Vec<(&str, Option<Vec<String>>)> = Vec::new();
    for a in alteracoes {
        let v = match &a.valores {
            None => None,
            Some(v) => Some(validar(esquema, &a.faceta, v)?),
        };
        validas.push((&a.faceta, v));
    }
    let tx = conn.transaction().map_err(erro_bd)?;
    for (faceta, valores) in &validas {
        match valores {
            None => {
                tx.execute(
                    "DELETE FROM ficha WHERE documento_id = ?1 AND faceta = ?2 AND origem = 'manual'",
                    params![id, faceta],
                )
                .map_err(erro_bd)?;
            }
            Some(valores) => {
                tx.execute(
                    "DELETE FROM ficha WHERE documento_id = ?1 AND faceta = ?2",
                    params![id, faceta],
                )
                .map_err(erro_bd)?;
                for v in valores {
                    tx.execute(
                        "INSERT INTO ficha (documento_id, faceta, valor, origem)
                         VALUES (?1, ?2, ?3, 'manual')",
                        params![id, faceta, v],
                    )
                    .map_err(erro_bd)?;
                }
            }
        }
    }
    tx.commit().map_err(erro_bd)?;
    acervo::atualizar_fichas(conn, raiz, estado, Some(&[id]))?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::acervo::{Esquemas, criar_esquema};
    use crate::{catalogo, esquema::MODELOS, varredura};
    use std::fs;

    fn alt(faceta: &str, valores: Option<&[&str]>) -> Alteracao {
        Alteracao {
            faceta: faceta.into(),
            valores: valores.map(|v| v.iter().map(|s| s.to_string()).collect()),
        }
    }

    #[test]
    fn manual_vence_o_automatico_e_sobrevive_a_reclassificacao() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap();
        let mes = raiz.join("0123 - EMPRESA").join("20_FISCAL").join("2026").join("2026-11");
        fs::create_dir_all(&mes).unwrap();
        fs::write(mes.join("2026-11_0123_DAS_GUIA.pdf"), "das").unwrap();
        criar_esquema(&raiz, MODELOS[0].2).unwrap();

        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        let estado = Esquemas::default().recarregar(&raiz);
        acervo::atualizar_fichas(&mut conn, &raiz, &estado, None).unwrap();
        let EstadoEsquema::Carregado(esquema) = &estado else { panic!() };
        let id: i64 = conn.query_row("SELECT id FROM documento", [], |l| l.get(0)).unwrap();

        let ficha = montar(&conn, id, esquema).unwrap();
        let comp = ficha.facetas.iter().find(|f| f.codigo == "competencia").unwrap();
        assert_eq!(comp.automaticos, vec!["2026-11"]);

        // Corrige a competência, inclui espécie (aceita novos) e grava "guia" → "GUIA".
        salvar(
            &mut conn,
            id,
            &raiz,
            &estado,
            &[
                alt("competencia", Some(&["2026-10"])),
                alt("especie", Some(&["Federal"])),
                alt("tipo_arquivo", Some(&["guia"])),
            ],
        )
        .unwrap();
        // Reclassificar tudo não mexe nos valores manuais.
        acervo::atualizar_fichas(&mut conn, &raiz, &estado, None).unwrap();
        let ficha = montar(&conn, id, esquema).unwrap();
        let f = |c: &str| ficha.facetas.iter().find(|f| f.codigo == c).unwrap().clone();
        assert_eq!(f("competencia").manuais, vec!["2026-10"]);
        assert!(f("competencia").automaticos.is_empty(), "o manual toma o lugar do automático");
        assert_eq!(f("especie").manuais, vec!["Federal"]);
        assert_eq!(f("tipo_arquivo").manuais, vec!["GUIA"]);
        assert_eq!(f("tipo_documento").automaticos, vec!["DAS"], "o resto continua automático");

        // Voltar ao automático.
        salvar(&mut conn, id, &raiz, &estado, &[alt("competencia", None)]).unwrap();
        let ficha = montar(&conn, id, esquema).unwrap();
        let comp = ficha.facetas.iter().find(|f| f.codigo == "competencia").unwrap();
        assert!(comp.manuais.is_empty());
        assert_eq!(comp.automaticos, vec!["2026-11"]);

        // O arquivo não muda: o catálogo continua com o mesmo documento.
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 1);
    }

    #[test]
    fn valida_os_valores() {
        let esquema = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(validar(&esquema, "competencia", &s(&["2026-13"])).is_err());
        assert!(validar(&esquema, "competencia", &s(&["2026"])).is_ok());
        assert!(validar(&esquema, "data", &s(&["2026-02-30"])).is_err());
        assert!(validar(&esquema, "data", &s(&["2024-02-29"])).is_ok());
        assert!(validar(&esquema, "versao", &s(&["2a"])).is_err());
        assert!(validar(&esquema, "tipo_arquivo", &s(&["BOLETO"])).unwrap_err().contains("cadastro"));
        assert_eq!(validar(&esquema, "natureza", &s(&["periodico"])).unwrap(), vec!["Periódico"]);
        assert!(validar(&esquema, "natureza", &s(&["Permanente", "Periódico"])).is_err());
        assert_eq!(validar(&esquema, "tipo_documento", &s(&["das"])).unwrap(), vec!["DAS"]);
        assert!(validar(&esquema, "dossie", &s(&["0999"])).is_err());
        assert!(validar(&esquema, "detalhe", &s(&["  "])).is_err());

        let biblioteca = EsquemaCompilado::de_texto(MODELOS[1].2).unwrap();
        let temas = validar(&biblioteca, "tema", &s(&["Tributário > Consumo", "Societário"])).unwrap();
        assert_eq!(temas.len(), 2, "tema é múltipla");
    }
}
