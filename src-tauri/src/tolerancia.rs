//! Tolerância da busca: abreviações cadastradas nos esquemas e erros leves de digitação.
//!
//! - Abreviação: digitar um lado também procura o outro ("LC" ↔ "Lei Complementar").
//! - Erro de digitação: uma palavra que não existe em nenhum índice (nome, ficha ou conteúdo)
//!   é procurada também pelas palavras parecidas que existem ("refroma" → "reforma").
//!   Palavras que existem nunca são trocadas: a tolerância só entra quando nada seria achado.
//!
//! Acentos e maiúsculas já são ignorados pelos índices (FTS5 com `remove_diacritics`).

use crate::esquema::normalizar;
use rusqlite::Connection;
use std::collections::HashSet;

/// Palavras menores que isso não são corrigidas (muitas parecidas, pouca certeza).
const MINIMO_PARA_CORRIGIR: usize = 4;
/// Quantas palavras parecidas entram no lugar de uma palavra com erro.
const MAXIMO_PARECIDAS: usize = 5;

/// Uma abreviação: as palavras de cada lado, já sem acento e em minúsculas.
#[derive(Debug, Clone)]
struct Par {
    sigla: Vec<String>,
    significado: Vec<String>,
    /// Como aparece para a pessoa: "LC = Lei Complementar".
    rotulo: String,
}

#[derive(Debug, Clone, Default)]
pub struct Tolerancia {
    pares: Vec<Par>,
}

impl Tolerancia {
    /// Junta as abreviações (sigla, significado) de todos os gabinetes, sem repetir.
    pub fn nova<'a>(abreviacoes: impl IntoIterator<Item = (&'a str, &'a str)>) -> Tolerancia {
        let mut vistos = HashSet::new();
        let mut pares = Vec::new();
        for (sigla, significado) in abreviacoes {
            let (s, m) = (palavras(sigla), palavras(significado));
            if s.is_empty() || m.is_empty() || s == m || !vistos.insert((s.clone(), m.clone())) {
                continue;
            }
            pares.push(Par { sigla: s, significado: m, rotulo: format!("{} = {}", sigla.trim(), significado.trim()) });
        }
        Tolerancia { pares }
    }
}

fn palavras(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(normalizar).collect()
}

/// Um pedaço da consulta: o texto para o índice e, se for uma palavra simples, ela normalizada.
struct Item {
    fts: String,
    palavra: Option<String>,
}

/// A consulta pronta para o índice e o que a tolerância acrescentou (para mostrar na tela).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Consulta {
    pub fts: String,
    pub avisos: Vec<String>,
}

/// Transforma o que a pessoa digitou numa consulta do índice: cada palavra entre aspas
/// (para não ser lida como comando) e com * (começo de palavra).
///
/// Números de documento (CNPJ, CPF) aparecem de dois jeitos nos arquivos: formatados nos PDFs
/// ("60.206.015/0001-40") e só com dígitos nos XML ("60206015000140"). Digitado de um jeito,
/// o número também é procurado do outro.
///
/// Com `conn`, as palavras que não existem em nenhum índice são procuradas também pelas
/// parecidas.
pub fn montar(texto: &str, tolerancia: &Tolerancia, conn: Option<&Connection>) -> Option<Consulta> {
    let mut itens = itens(texto);
    if itens.is_empty() {
        return None;
    }
    let mut avisos = Vec::new();
    abreviar(&mut itens, tolerancia, &mut avisos);
    if let Some(conn) = conn {
        corrigir(&mut itens, conn, &mut avisos);
    }
    // AND explícito: o FTS5 não aceita um grupo entre parênteses seguido de outra palavra.
    let fts = itens.iter().map(|i| i.fts.as_str()).collect::<Vec<_>>().join(" AND ");
    Some(Consulta { fts, avisos })
}

fn itens(texto: &str) -> Vec<Item> {
    static PARTES: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let partes = PARTES.get_or_init(|| {
        regex::Regex::new(r"[0-9]+(?:[./\-][0-9]+)+|[\p{L}\p{N}]+").expect("expressão fixa")
    });
    let mut itens = Vec::new();
    for m in partes.find_iter(texto) {
        let t = m.as_str();
        if t.contains(['.', '/', '-']) {
            let grupos: Vec<&str> = t.split(['.', '/', '-']).collect();
            let juntos: String = grupos.concat();
            if juntos.len() >= 8 {
                itens.push(Item { fts: format!("(\"{juntos}\"* OR \"{}\"*)", grupos.join(" ")), palavra: None });
            } else {
                itens.extend(grupos.iter().map(|g| Item { fts: format!("\"{g}\"*"), palavra: Some(normalizar(g)) }));
            }
        } else if t.len() == 14 && t.bytes().all(|b| b.is_ascii_digit()) {
            // CNPJ: 00.000.000/0000-00
            let f = format!("{} {} {} {} {}", &t[..2], &t[2..5], &t[5..8], &t[8..12], &t[12..]);
            itens.push(Item { fts: format!("(\"{t}\"* OR \"{f}\")"), palavra: None });
        } else if t.len() == 11 && t.bytes().all(|b| b.is_ascii_digit()) {
            // CPF: 000.000.000-00
            let f = format!("{} {} {} {}", &t[..3], &t[3..6], &t[6..9], &t[9..]);
            itens.push(Item { fts: format!("(\"{t}\"* OR \"{f}\")"), palavra: None });
        } else {
            itens.push(Item { fts: format!("\"{t}\"*"), palavra: Some(normalizar(t)) });
        }
    }
    itens
}

/// Onde as palavras digitadas formam um lado de uma abreviação, procura também o outro.
fn abreviar(itens: &mut Vec<Item>, tolerancia: &Tolerancia, avisos: &mut Vec<String>) {
    let mut i = 0;
    while i < itens.len() {
        // O lado mais comprido que casa a partir daqui (ex.: "lei complementar" antes de "lei").
        let mut melhor: Option<(usize, &Par, &Vec<String>)> = None;
        for par in &tolerancia.pares {
            for (lado, outro) in [(&par.sigla, &par.significado), (&par.significado, &par.sigla)] {
                let k = lado.len();
                let casa = i + k <= itens.len()
                    && itens[i..i + k].iter().zip(lado).all(|(it, p)| it.palavra.as_deref() == Some(p.as_str()));
                if casa && melhor.is_none_or(|m| k > m.0) {
                    melhor = Some((k, par, outro));
                }
            }
        }
        match melhor {
            Some((k, par, outro)) => {
                let digitado: Vec<&str> = itens[i..i + k].iter().map(|it| it.fts.as_str()).collect();
                let fts = format!("({} OR \"{}\")", digitado.join(" AND "), outro.join(" "));
                itens.splice(i..i + k, [Item { fts, palavra: None }]);
                if !avisos.contains(&par.rotulo) {
                    avisos.push(par.rotulo.clone());
                }
                i += 1;
            }
            None => i += 1,
        }
    }
}

/// Tabelas de vocabulário dos índices (as palavras que existem neles), só nesta conexão.
const VOCABULARIOS: [&str; 2] = ["vocab_busca", "vocab_conteudo"];

fn preparar_vocabulario(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS temp.vocab_busca USING fts5vocab(main, busca, row);
         CREATE VIRTUAL TABLE IF NOT EXISTS temp.vocab_conteudo USING fts5vocab(main, conteudo_texto, row);",
    )
}

/// Alguma palavra dos índices começa assim?
fn existe(conn: &Connection, inicio: &str) -> rusqlite::Result<bool> {
    let fim = format!("{inicio}\u{10FFFF}");
    for v in VOCABULARIOS {
        let achou = conn
            .prepare_cached(&format!("SELECT 1 FROM temp.{v} WHERE term >= ?1 AND term < ?2 LIMIT 1"))?
            .exists([inicio, fim.as_str()])?;
        if achou {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Quantas letras podem estar erradas numa palavra desse tamanho.
fn erros_aceitos(letras: usize) -> usize {
    if letras >= 8 { 2 } else { 1 }
}

/// Troca as palavras que não existem por "a palavra OU as parecidas que existem".
fn corrigir(itens: &mut [Item], conn: &Connection, avisos: &mut Vec<String>) {
    if preparar_vocabulario(conn).is_err() {
        return;
    }
    for item in itens.iter_mut() {
        let Some(palavra) = item.palavra.clone() else { continue };
        let letras = palavra.chars().count();
        if letras < MINIMO_PARA_CORRIGIR || palavra.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if existe(conn, &palavra).unwrap_or(true) {
            continue;
        }
        let parecidas = parecidas(conn, &palavra).unwrap_or_default();
        if parecidas.is_empty() {
            continue;
        }
        let mut fts = vec![item.fts.clone()];
        fts.extend(parecidas.iter().map(|(p, inteira)| if *inteira { format!("\"{p}\"") } else { format!("\"{p}\"*") }));
        item.fts = format!("({})", fts.join(" OR "));
        let nomes: Vec<&str> = parecidas.iter().map(|(p, _)| p.as_str()).collect();
        avisos.push(format!("{palavra} → {}", nomes.join(", ")));
    }
}

/// Palavras dos índices parecidas com a digitada: (palavra, se é a palavra inteira).
/// Compara com a palavra inteira e com o começo dela (a pessoa pode estar no meio da digitação).
/// Para ser rápida, só olha as palavras que começam pela 1ª ou pela 2ª letra digitada
/// (cobre as duas primeiras letras invertidas); erro na primeira letra não é corrigido.
fn parecidas(conn: &Connection, palavra: &str) -> rusqlite::Result<Vec<(String, bool)>> {
    let alvo: Vec<char> = palavra.chars().collect();
    let maximo = erros_aceitos(alvo.len());
    let mut iniciais: Vec<char> = alvo.iter().take(2).copied().collect();
    iniciais.dedup();
    // (distância, inteira primeiro, mais documentos primeiro, palavra)
    let mut achadas: Vec<(usize, bool, i64, String)> = Vec::new();
    let mut t: Vec<char> = Vec::new();
    for v in VOCABULARIOS {
        let mut st = conn.prepare_cached(&format!("SELECT term, doc FROM temp.{v} WHERE term >= ?1 AND term < ?2"))?;
        for inicial in &iniciais {
            let Some(seguinte) = char::from_u32(*inicial as u32 + 1) else { continue };
            let mut linhas = st.query([inicial.to_string(), seguinte.to_string()])?;
            while let Some(l) = linhas.next()? {
                let termo: String = l.get(0)?;
                t.clear();
                t.extend(termo.chars());
                if t.len() + maximo < alvo.len() {
                    continue;
                }
                if t.len() <= alvo.len() + maximo && distancia(&alvo, &t) <= maximo {
                    let docs: i64 = l.get(1)?;
                    achadas.push((distancia(&alvo, &t), true, docs, termo));
                    continue;
                }
                // Começo da palavra, do tamanho do que foi digitado.
                if alvo.len() >= 5 && t.len() > alvo.len() {
                    let inicio = &t[..alvo.len()];
                    let d = distancia(&alvo, inicio);
                    if d <= maximo {
                        let docs: i64 = l.get(1)?;
                        achadas.push((d, false, docs, inicio.iter().collect()));
                    }
                }
            }
        }
    }
    achadas.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)).then(a.3.cmp(&b.3)));
    let mut vistas = HashSet::new();
    let mut lista = Vec::new();
    for (_, inteira, _, p) in achadas {
        if vistas.insert(p.clone()) {
            lista.push((p, inteira));
            if lista.len() == MAXIMO_PARECIDAS {
                break;
            }
        }
    }
    Ok(lista)
}

/// Quantas letras trocar, tirar, pôr ou inverter de lugar para ir de uma palavra à outra.
fn distancia(a: &[char], b: &[char]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, linha) in d.iter_mut().enumerate() {
        linha[0] = i;
    }
    for (j, c) in d[0].iter_mut().enumerate() {
        *c = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let custo = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + custo);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

#[cfg(test)]
mod testes {
    use super::*;

    fn c(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn distancia_entre_palavras() {
        assert_eq!(distancia(&c("reforma"), &c("reforma")), 0);
        assert_eq!(distancia(&c("refroma"), &c("reforma")), 1, "letras invertidas contam 1");
        assert_eq!(distancia(&c("tributaria"), &c("tribtaria")), 1);
        assert_eq!(distancia(&c("certidao"), &c("certdiao")), 1);
        assert_eq!(distancia(&c("abc"), &c("xyz")), 3);
    }

    #[test]
    fn abreviacoes_nos_dois_sentidos() {
        let t = Tolerancia::nova([("LC", "Lei Complementar"), ("IBS/CBS", "Reforma Tributária do Consumo"), ("LC", "Lei Complementar")]);
        assert_eq!(t.pares.len(), 2, "repetidas entram uma vez");
        let q = montar("lc 214", &t, None).unwrap();
        assert_eq!(q.fts, "(\"lc\"* OR \"lei complementar\") AND \"214\"*");
        assert_eq!(q.avisos, ["LC = Lei Complementar"]);
        let q = montar("Lei Complementar 214", &t, None).unwrap();
        assert_eq!(q.fts, "(\"Lei\"* AND \"Complementar\"* OR \"lc\") AND \"214\"*");
        let q = montar("reforma tributaria do consumo", &t, None).unwrap();
        assert_eq!(q.fts, "(\"reforma\"* AND \"tributaria\"* AND \"do\"* AND \"consumo\"* OR \"ibs cbs\")");
        // Só a palavra inteira: "lcp" não é "lc".
        assert_eq!(montar("lcp", &t, None).unwrap().fts, "\"lcp\"*");
        // Sem abreviações, como antes.
        assert_eq!(montar("lc 214", &Tolerancia::default(), None).unwrap().fts, "\"lc\"* AND \"214\"*");
    }
}
