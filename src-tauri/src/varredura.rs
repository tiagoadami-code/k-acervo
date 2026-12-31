//! Varredura: percorre uma pasta, calcula o hash de cada arquivo e atualiza o catálogo.
//!
//! A varredura **só lê** os arquivos: nada é movido, renomeado, alterado ou apagado.
//!
//! Reconciliação pelo hash (CLAUDE.md, seção 3):
//! - caminho já catalogado, mesmo tamanho e data → inalterado (não recalcula o hash);
//! - caminho já catalogado, conteúdo diferente → editado: atualiza o hash e mantém o documento;
//! - caminho novo cujo hash é igual ao de um documento que sumiu → movido: atualiza o caminho
//!   e mantém o documento (e, no futuro, a ficha);
//! - caminho novo sem correspondência → novo documento;
//! - documento catalogado que não foi encontrado → marcado como ausente (nunca é apagado);
//! - arquivo só na nuvem já catalogado → continua presente, sem ser lido (ler o baixaria);
//! - mesmo hash em caminhos diferentes → duplicado, listado para a pessoa decidir.
//!
//! A pessoa pode parar a varredura no meio ([`Parada`]): o que já foi lido fica no catálogo, e
//! nada é marcado como ausente, porque o que não foi visto pode só não ter sido alcançado.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

/// Arquivos que nunca entram no catálogo (comparação sem diferenciar maiúsculas).
const NOMES_IGNORADOS: &[&str] = &[
    "!fcinfo.ini", // controle do FileCenter: ignorar e nunca alterar
    "desktop.ini",
    "thumbs.db",
    ".ds_store",
];

/// Pedido para parar as varreduras em andamento, compartilhado entre a tela e o núcleo.
/// É um contador: cada varredura guarda o valor de quando foi pedida e para se ele mudar.
/// Assim, o pedido vale também para as que ainda esperam a vez, e não para as seguintes.
#[derive(Clone, Default)]
pub struct Parada(Arc<AtomicU64>);

impl Parada {
    /// Para as varreduras em andamento e as que esperam a vez.
    pub fn pedir(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// Pergunta "devo parar?" para uma varredura pedida agora.
    pub fn acompanhar(&self) -> impl Fn() -> bool + Send + 'static {
        let contador = self.0.clone();
        let inicio = contador.load(Ordering::Relaxed);
        move || contador.load(Ordering::Relaxed) != inicio
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Progresso {
    pub analisados: u64,
    pub caminho_atual: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErroArquivo {
    pub caminho: String,
    pub mensagem: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GrupoDuplicado {
    pub hash: String,
    pub caminhos: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Resumo {
    pub pasta: String,
    /// A pessoa parou a varredura antes do fim.
    pub interrompida: bool,
    pub novos: u64,
    /// Dos novos, quantos têm o mesmo conteúdo de um documento já catalogado (cópias).
    pub copias: u64,
    pub movidos: u64,
    pub editados: u64,
    pub inalterados: u64,
    pub ausentes: u64,
    pub ignorados: u64,
    pub somente_nuvem: u64,
    pub erros: Vec<ErroArquivo>,
    pub duplicados: Vec<GrupoDuplicado>,
    /// Documentos que entraram ou mudaram de caminho (a ficha deles precisa ser refeita).
    #[serde(skip)]
    pub alterados: Vec<i64>,
}

/// Arquivo encontrado num caminho que ainda não está no catálogo.
struct Candidato {
    caminho: String,
    hash: String,
    tamanho: i64,
    modificado_em: i64,
}

/// Uma pasta vigiada dentro de uma varredura (que pode abranger várias de uma vez).
struct Trabalho {
    prefixo: String,
    escopos: Vec<PathBuf>,
    id_varredura: i64,
    resumo: Resumo,
    candidatos: Vec<Candidato>,
    sumidos: Vec<i64>,
}

/// Varre `pasta` (e subpastas) e atualiza o catálogo. `progresso` é chamado a cada arquivo.
#[cfg(test)]
pub fn varrer(
    conn: &mut Connection,
    pasta: &Path,
    progresso: impl FnMut(&Progresso),
) -> Result<Resumo, String> {
    varrer_partes(conn, pasta, &[], progresso)
}

/// Como [`varrer`], mas só percorre as subpastas `partes` de `pasta` (usado pelo vigia de
/// pastas, que sabe onde houve mudança). Lista vazia = a pasta inteira. Uma parte que não
/// existe mais (subpasta apagada ou renomeada) não é percorrida, mas os documentos dela são
/// marcados como ausentes ou reencontrados em outro lugar pelo hash.
#[cfg(test)]
pub fn varrer_partes(
    conn: &mut Connection,
    pasta: &Path,
    partes: &[PathBuf],
    progresso: impl FnMut(&Progresso),
) -> Result<Resumo, String> {
    let mut resumos =
        varrer_varias(conn, &[(pasta.to_path_buf(), partes.to_vec())], progresso, &|| false)?;
    Ok(resumos.remove(0))
}

/// Varre várias pastas vigiadas **de uma só vez**: primeiro percorre todas, depois reconcilia.
/// Assim, um arquivo movido de uma pasta vigiada para outra é reconhecido como movido,
/// qualquer que seja a ordem das pastas. Devolve um resumo por pasta, na mesma ordem.
/// Se `parar` responder sim no meio, grava o que já foi lido e devolve os resumos com
/// `interrompida`; a próxima varredura não relê esses arquivos.
pub fn varrer_varias(
    conn: &mut Connection,
    pedidos: &[(PathBuf, Vec<PathBuf>)],
    mut progresso: impl FnMut(&Progresso),
    parar: &dyn Fn() -> bool,
) -> Result<Vec<Resumo>, String> {
    let tx = conn.transaction().map_err(erro_bd)?;
    let mut trabalhos: Vec<Trabalho> = Vec::new();
    for (pasta, partes) in pedidos {
        let raiz = std::path::absolute(pasta).map_err(|e| format!("Pasta inválida: {e}"))?;
        if !raiz.is_dir() {
            return Err(format!("A pasta não existe: {}", raiz.display()));
        }
        let raiz_txt = raiz
            .to_str()
            .ok_or("O nome da pasta tem caracteres que o Windows não consegue representar.")?
            .to_string();
        tx.execute("INSERT INTO varredura (pasta) VALUES (?1)", [&raiz_txt]).map_err(erro_bd)?;
        trabalhos.push(Trabalho {
            prefixo: prefixo_da_pasta(&raiz_txt),
            escopos: reduzir_escopos(&raiz, partes),
            id_varredura: tx.last_insert_rowid(),
            resumo: Resumo { pasta: raiz_txt, ..Default::default() },
            candidatos: Vec::new(),
            sumidos: Vec::new(),
        });
    }

    // 1. Percorrer todas as pastas: atualiza o que já está no catálogo e separa os caminhos novos.
    let mut analisados = 0u64;
    let mut interrompida = false;
    {
        let mut buscar = tx
            .prepare("SELECT id, hash, tamanho, modificado_em FROM documento WHERE caminho = ?1")
            .map_err(erro_bd)?;
        let mut marcar_visto = tx
            .prepare(
                "UPDATE documento SET ultima_varredura = ?2, ausente_desde = NULL,
                        hash = ?3, tamanho = ?4, modificado_em = ?5
                  WHERE id = ?1",
            )
            .map_err(erro_bd)?;

        'percurso: for t in trabalhos.iter_mut() {
            let resumo = &mut t.resumo;
            for entrada in t
                .escopos
                .iter()
                .filter(|e| e.is_dir())
                .flat_map(|e| walkdir::WalkDir::new(e).follow_links(false))
            {
                if parar() {
                    interrompida = true;
                    break 'percurso;
                }
                let entrada = match entrada {
                    Ok(e) => e,
                    Err(e) => {
                        resumo.erros.push(ErroArquivo {
                            caminho: e.path().map(|p| p.display().to_string()).unwrap_or_default(),
                            mensagem: format!("Não foi possível ler: {e}"),
                        });
                        continue;
                    }
                };
                if !entrada.file_type().is_file() {
                    continue; // pastas e atalhos simbólicos
                }
                let caminho_buf: PathBuf = entrada.path().to_path_buf();
                let Some(caminho) = caminho_buf.to_str().map(str::to_string) else {
                    resumo.erros.push(ErroArquivo {
                        caminho: caminho_buf.display().to_string(),
                        mensagem: "Nome com caracteres que o Windows não consegue representar"
                            .into(),
                    });
                    continue;
                };

                analisados += 1;
                progresso(&Progresso { analisados, caminho_atual: caminho.clone() });

                if deve_ignorar(entrada.file_name().to_str().unwrap_or_default()) {
                    resumo.ignorados += 1;
                    continue;
                }
                let meta = match std::fs::symlink_metadata(&caminho_buf) {
                    Ok(m) => m,
                    Err(e) => {
                        resumo.erros.push(ErroArquivo { caminho, mensagem: e.to_string() });
                        continue;
                    }
                };
                let existente: Option<(i64, String, i64, i64)> = buscar
                    .query_row([&caminho], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?)))
                    .optional()
                    .map_err(erro_bd)?;

                if somente_na_nuvem(&caminho_buf, &meta) {
                    // Ler o arquivo faria o OneDrive/Google Drive baixá-lo inteiro. Se o caminho
                    // já está no catálogo, o documento continua presente, com o hash, o tamanho
                    // e a data guardados: assim ele não vira "ausente", uma cópia não leva a
                    // ficha dele, e, quando voltar ao disco, a data diferente faz o hash ser
                    // conferido. Caminho novo só na nuvem fica para quando for baixado.
                    resumo.somente_nuvem += 1;
                    if let Some((id, hash, tam, m)) = existente {
                        marcar_visto
                            .execute(params![id, t.id_varredura, hash, tam, m])
                            .map_err(erro_bd)?;
                    }
                    continue;
                }
                let tamanho = meta.len() as i64;
                let modificado_em = data_modificacao(&meta);

                match existente {
                    Some((id, hash, tam, m)) if tam == tamanho && m == modificado_em => {
                        marcar_visto
                            .execute(params![id, t.id_varredura, hash, tamanho, modificado_em])
                            .map_err(erro_bd)?;
                        resumo.inalterados += 1;
                    }
                    Some((id, hash_antigo, _, _)) => match hash_ou_parar(&caminho_buf, parar) {
                        Ok(None) => {
                            interrompida = true;
                            break 'percurso;
                        }
                        Ok(Some(hash)) => {
                            if hash == hash_antigo {
                                resumo.inalterados += 1;
                            } else {
                                resumo.editados += 1;
                            }
                            marcar_visto
                                .execute(params![id, t.id_varredura, hash, tamanho, modificado_em])
                                .map_err(erro_bd)?;
                        }
                        Err(e) => resumo.erros.push(ErroArquivo { caminho, mensagem: e }),
                    },
                    None => match hash_ou_parar(&caminho_buf, parar) {
                        Ok(None) => {
                            interrompida = true;
                            break 'percurso;
                        }
                        Ok(Some(hash)) => t.candidatos.push(Candidato {
                            caminho,
                            hash,
                            tamanho,
                            modificado_em,
                        }),
                        Err(e) => resumo.erros.push(ErroArquivo { caminho, mensagem: e }),
                    },
                }
            }
        }
    }

    // 2. Documentos que sumiram: os das partes percorridas que não foram vistos agora,
    //    mais os já marcados como ausentes (em qualquer pasta). Numa varredura interrompida, o
    //    que não foi visto pode só não ter sido alcançado: valem só os já ausentes, e o passo 3
    //    ainda reconhece um movido quando o arquivo não existe mais no caminho antigo.
    let mut sumidos_por_hash: HashMap<String, Vec<i64>> = HashMap::new();
    let mut ja_vistos: HashSet<i64> = HashSet::new();
    for t in trabalhos.iter_mut() {
        for escopo in &t.escopos {
            let prefixo_escopo = prefixo_da_pasta(&escopo.to_string_lossy());
            let mut st = tx
                .prepare(
                    "SELECT id, hash, ausente_desde IS NULL FROM documento
                      WHERE ultima_varredura IS NOT ?1
                        AND (ausente_desde IS NOT NULL
                             OR (NOT ?4 AND substr(caminho, 1, ?2) = ?3))
                      ORDER BY id",
                )
                .map_err(erro_bd)?;
            let linhas = st
                .query_map(
                    params![
                        t.id_varredura,
                        prefixo_escopo.chars().count() as i64,
                        prefixo_escopo,
                        interrompida
                    ],
                    |l| Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?, l.get::<_, bool>(2)?)),
                )
                .map_err(erro_bd)?;
            for linha in linhas {
                let (id, hash, presente_ate_agora) = linha.map_err(erro_bd)?;
                if !ja_vistos.insert(id) {
                    continue;
                }
                if presente_ate_agora {
                    t.sumidos.push(id);
                }
                sumidos_por_hash.entry(hash).or_default().push(id);
            }
        }
    }

    // 3. Caminhos novos: movido (mesmo hash de um documento que sumiu, em qualquer das pastas)
    //    ou documento novo. Um novo com o mesmo hash de um documento presente é uma cópia.
    let mut reaproveitados: HashSet<i64> = HashSet::new();
    for t in trabalhos.iter_mut() {
        for c in &t.candidatos {
            let mut id_movido = sumidos_por_hash
                .get_mut(&c.hash)
                .and_then(|ids| if ids.is_empty() { None } else { Some(ids.remove(0)) });
            if id_movido.is_none() {
                // Documento de uma pasta que não é mais vigiada (ou de fora das partes
                // percorridas) cujo arquivo não existe mais: foi movido para cá.
                let mut st = tx
                    .prepare_cached(
                        "SELECT id, caminho FROM documento
                          WHERE hash = ?1 AND ausente_desde IS NULL ORDER BY id",
                    )
                    .map_err(erro_bd)?;
                let mesmos: Vec<(i64, String)> = st
                    .query_map([&c.hash], |l| Ok((l.get(0)?, l.get(1)?)))
                    .map_err(erro_bd)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(erro_bd)?;
                id_movido = mesmos
                    .into_iter()
                    .find(|(id, caminho)| {
                        !reaproveitados.contains(id)
                            && caminho != &c.caminho
                            && !Path::new(caminho).exists()
                    })
                    .map(|(id, _)| id);
            }
            match id_movido {
                Some(id) => {
                    tx.execute(
                        "UPDATE documento SET caminho = ?2, tamanho = ?3, modificado_em = ?4,
                                ultima_varredura = ?5, ausente_desde = NULL
                          WHERE id = ?1",
                        params![id, c.caminho, c.tamanho, c.modificado_em, t.id_varredura],
                    )
                    .map_err(erro_bd)?;
                    reaproveitados.insert(id);
                    t.resumo.movidos += 1;
                    t.resumo.alterados.push(id);
                }
                None => {
                    let ja_existe: bool = tx
                        .query_row(
                            "SELECT EXISTS (SELECT 1 FROM documento
                                             WHERE hash = ?1 AND ausente_desde IS NULL)",
                            [&c.hash],
                            |l| l.get(0),
                        )
                        .map_err(erro_bd)?;
                    tx.execute(
                        "INSERT INTO documento
                                (caminho, hash, tamanho, modificado_em, ultima_varredura)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![c.caminho, c.hash, c.tamanho, c.modificado_em, t.id_varredura],
                    )
                    .map_err(erro_bd)?;
                    t.resumo.novos += 1;
                    t.resumo.alterados.push(tx.last_insert_rowid());
                    if ja_existe {
                        t.resumo.copias += 1;
                    }
                }
            }
        }
    }

    // 4. O que sumiu e não reapareceu em outro lugar fica marcado como ausente.
    for t in trabalhos.iter_mut() {
        for id in t.sumidos.iter().filter(|id| !reaproveitados.contains(id)) {
            tx.execute("UPDATE documento SET ausente_desde = datetime('now') WHERE id = ?1", [id])
                .map_err(erro_bd)?;
            t.resumo.ausentes += 1;
        }
    }

    // 5. Duplicados e registro de cada varredura no histórico (sem data de conclusão se a
    //    pessoa parou no meio).
    let mut resumos = Vec::new();
    for mut t in trabalhos {
        t.resumo.interrompida = interrompida;
        t.resumo.duplicados = duplicados(&tx, &t.prefixo).map_err(erro_bd)?;
        let r = &t.resumo;
        tx.execute(
            "UPDATE varredura SET concluida_em = iif(?10, NULL, datetime('now')), novos = ?2, movidos = ?3,
                    editados = ?4, inalterados = ?5, ausentes = ?6, ignorados = ?7,
                    somente_nuvem = ?8, erros = ?9
              WHERE id = ?1",
            params![
                t.id_varredura,
                r.novos as i64,
                r.movidos as i64,
                r.editados as i64,
                r.inalterados as i64,
                r.ausentes as i64,
                r.ignorados as i64,
                r.somente_nuvem as i64,
                r.erros.len() as i64,
                interrompida
            ],
        )
        .map_err(erro_bd)?;
        resumos.push(t.resumo);
    }
    tx.commit().map_err(erro_bd)?;
    Ok(resumos)
}

/// Texto que todo caminho dentro da pasta começa com (a pasta + separador).
pub fn prefixo_da_pasta(pasta: &str) -> String {
    if pasta.ends_with(MAIN_SEPARATOR) {
        pasta.to_string()
    } else {
        format!("{pasta}{MAIN_SEPARATOR}")
    }
}

/// Grupos de documentos presentes com o mesmo hash, com pelo menos um caminho na pasta.
fn duplicados(conn: &Connection, prefixo: &str) -> rusqlite::Result<Vec<GrupoDuplicado>> {
    let mut st = conn.prepare(
        "SELECT hash, caminho FROM documento
          WHERE ausente_desde IS NULL
            AND hash IN (SELECT hash FROM documento
                          WHERE ausente_desde IS NULL
                          GROUP BY hash HAVING count(*) > 1)
            AND hash IN (SELECT hash FROM documento WHERE substr(caminho, 1, ?1) = ?2)
          ORDER BY hash, caminho",
    )?;
    let mut grupos: Vec<GrupoDuplicado> = Vec::new();
    let linhas = st.query_map(params![prefixo.chars().count() as i64, prefixo], |l| {
        Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?))
    })?;
    for linha in linhas {
        let (hash, caminho) = linha?;
        match grupos.last_mut() {
            Some(g) if g.hash == hash => g.caminhos.push(caminho),
            _ => grupos.push(GrupoDuplicado { hash, caminhos: vec![caminho] }),
        }
    }
    Ok(grupos)
}

/// Normaliza as partes a varrer: só as que estão dentro de `raiz`, sem repetir uma parte que
/// já está dentro de outra. Sem partes válidas, devolve a própria raiz.
fn reduzir_escopos(raiz: &Path, partes: &[PathBuf]) -> Vec<PathBuf> {
    let mut lista: Vec<PathBuf> = partes
        .iter()
        .filter_map(|p| std::path::absolute(p).ok())
        .filter(|p| p.starts_with(raiz))
        .collect();
    lista.sort();
    lista.dedup();
    // Após ordenar, uma subpasta vem logo depois da pasta que a contém.
    let mut reduzida: Vec<PathBuf> = Vec::new();
    for p in lista {
        if !reduzida.iter().any(|r| p.starts_with(r)) {
            reduzida.push(p);
        }
    }
    if reduzida.is_empty() || reduzida.iter().any(|p| p == raiz) {
        vec![raiz.to_path_buf()]
    } else {
        reduzida
    }
}

pub fn deve_ignorar(nome: &str) -> bool {
    let minusculo = nome.to_lowercase();
    NOMES_IGNORADOS.contains(&minusculo.as_str())
        || minusculo == crate::esquema::ARQUIVO_ESQUEMA // configuração do gabinete, não documento
        || minusculo == crate::gavetas::ARQUIVO_GAVETAS
        || minusculo.starts_with("~$") // arquivo temporário do Office aberto
}

/// SHA-256 do conteúdo, lendo o arquivo em blocos (serve para arquivos grandes).
#[cfg(test)]
pub fn calcular_hash(caminho: &Path) -> Result<String, String> {
    hash_ou_parar(caminho, &|| false).map(|h| h.expect("sem pedido de parada"))
}

/// O mesmo hash, conferindo `parar` a cada bloco: um arquivo grande não segura a parada.
/// `None` = parou no meio.
fn hash_ou_parar(caminho: &Path, parar: &dyn Fn() -> bool) -> Result<Option<String>, String> {
    let mut arquivo = File::open(caminho).map_err(|e| format!("Não foi possível abrir: {e}"))?;
    let mut hasher = Sha256::new();
    let mut bloco = vec![0u8; 1024 * 1024];
    loop {
        if parar() {
            return Ok(None);
        }
        let n = arquivo.read(&mut bloco).map_err(|e| format!("Erro de leitura: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&bloco[..n]);
    }
    Ok(Some(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}

fn data_modificacao(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// Arquivo do OneDrive/Google Drive que está só na nuvem (marcador, sem o conteúdo no disco).
/// Nos testes, também os arquivos marcados com [`nuvem_de_teste::marcar`].
pub(crate) fn somente_na_nuvem(caminho: &Path, meta: &Metadata) -> bool {
    marcado_no_teste(caminho) || atributos_de_nuvem(meta)
}

#[cfg(test)]
fn marcado_no_teste(caminho: &Path) -> bool {
    nuvem_de_teste::contem(caminho)
}

#[cfg(not(test))]
fn marcado_no_teste(_caminho: &Path) -> bool {
    false
}

#[cfg(windows)]
fn atributos_de_nuvem(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
fn atributos_de_nuvem(_meta: &Metadata) -> bool {
    false
}

/// Nos testes, simula arquivos "só na nuvem" (não dá para criá-los de verdade).
#[cfg(test)]
pub(crate) mod nuvem_de_teste {
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    thread_local! {
        static NA_NUVEM: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
    }

    pub fn marcar(caminho: &Path) {
        NA_NUVEM.with(|n| n.borrow_mut().insert(caminho.to_path_buf()));
    }

    pub fn desmarcar(caminho: &Path) {
        NA_NUVEM.with(|n| n.borrow_mut().remove(caminho));
    }

    pub fn contem(caminho: &Path) -> bool {
        NA_NUVEM.with(|n| n.borrow().contains(caminho))
    }
}

fn erro_bd(e: rusqlite::Error) -> String {
    format!("Erro no catálogo: {e}")
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::catalogo;
    use std::fs;

    fn varrer_sem_progresso(conn: &mut Connection, pasta: &Path) -> Resumo {
        varrer(conn, pasta, |_| {}).unwrap()
    }

    fn id_de(conn: &Connection, caminho: &Path) -> i64 {
        conn.query_row(
            "SELECT id FROM documento WHERE caminho = ?1",
            [caminho.to_str().unwrap()],
            |l| l.get(0),
        )
        .unwrap()
    }

    #[test]
    fn hash_conhecido() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.txt");
        fs::write(&arq, "abc").unwrap();
        assert_eq!(
            calcular_hash(&arq).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn primeira_varredura_cataloga_e_ignora_controles() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("0002 - EXEMPLO UM").join("00_PERMANENTE");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("20261215-0002-CNPJ.pdf"), "cartao").unwrap();
        fs::write(sub.join("Certidão nº 1 – Ação.pdf"), "certidao").unwrap();
        fs::write(sub.join("!fcinfo.ini"), "[FileCenter]").unwrap();
        fs::write(sub.join("~$rascunho.docx"), "tmp").unwrap();

        let mut conn = catalogo::abrir_em_memoria().unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!(r.novos, 2);
        assert_eq!(r.ignorados, 2);
        assert!(r.erros.is_empty());
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 2);
        // O arquivo do FileCenter continua intacto.
        assert_eq!(fs::read_to_string(sub.join("!fcinfo.ini")).unwrap(), "[FileCenter]");
    }

    /// Varre e pede para parar ao chegar no arquivo número `n`.
    fn varrer_e_parar_no(conn: &mut Connection, pasta: &Path, n: u64) -> Resumo {
        let parada = Parada::default();
        let parar = parada.acompanhar();
        let pedidos = [(pasta.to_path_buf(), Vec::new())];
        let progresso = |p: &Progresso| {
            if p.analisados == n {
                parada.pedir();
            }
        };
        varrer_varias(conn, &pedidos, progresso, &parar).unwrap().remove(0)
    }

    #[test]
    fn parar_guarda_o_que_ja_foi_lido_e_a_proxima_continua() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            fs::write(dir.path().join(format!("{i}.pdf")), format!("conteudo {i}")).unwrap();
        }
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        let r = varrer_e_parar_no(&mut conn, dir.path(), 3);
        assert!(r.interrompida);
        assert_eq!((r.novos, r.ausentes), (2, 0));
        let concluida: Option<String> = conn
            .query_row("SELECT concluida_em FROM varredura ORDER BY id DESC", [], |l| l.get(0))
            .unwrap();
        assert!(concluida.is_none());

        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert!(!r.interrompida);
        assert_eq!((r.novos, r.inalterados, r.ausentes), (3, 2, 0));
    }

    #[test]
    fn parar_nao_marca_ausentes_nem_confunde_copia_com_movido() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..4 {
            fs::write(dir.path().join(format!("{i}.pdf")), format!("conteudo {i}")).unwrap();
        }
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id_0 = id_de(&conn, &dir.path().join("0.pdf"));

        // Uma cópia em outra pasta vigiada, com a varredura parada antes de ver os originais.
        let outra = tempfile::tempdir().unwrap();
        fs::write(outra.path().join("copia.pdf"), "conteudo 0").unwrap();
        let pedidos =
            [(outra.path().to_path_buf(), Vec::new()), (dir.path().to_path_buf(), Vec::new())];
        let parada = Parada::default();
        let parar = parada.acompanhar();
        let progresso = |p: &Progresso| {
            if p.analisados == 2 {
                parada.pedir();
            }
        };
        let r = varrer_varias(&mut conn, &pedidos, progresso, &parar).unwrap();
        assert_eq!((r[0].copias, r[0].movidos), (1, 0));
        assert_eq!(r[0].ausentes + r[1].ausentes, 0);
        assert_eq!(id_de(&conn, &dir.path().join("0.pdf")), id_0);
        assert!(!ausente(&conn, id_0));
    }

    #[test]
    fn parar_ainda_reconhece_movido() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), "a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &dir.path().join("a.pdf"));
        let destino = tempfile::tempdir().unwrap();
        fs::rename(dir.path().join("a.pdf"), destino.path().join("b.pdf")).unwrap();

        let pedidos = [
            (destino.path().to_path_buf(), Vec::new()),
            (dir.path().to_path_buf(), Vec::new()),
        ];
        // Para depois de ler o arquivo no lugar novo, ao entrar na pasta antiga (a 5ª pergunta:
        // a pasta, o arquivo, os dois blocos da leitura e a pasta antiga).
        let lidos = std::cell::Cell::new(0);
        let parar = || {
            lidos.set(lidos.get() + 1);
            lidos.get() > 4
        };
        let r = varrer_varias(&mut conn, &pedidos, |_| {}, &parar).unwrap();
        assert!(r[0].interrompida);
        assert_eq!((r[0].movidos, r[0].novos), (1, 0));
        assert_eq!(id_de(&conn, &destino.path().join("b.pdf")), id);
    }

    #[test]
    fn pedido_de_parada_vale_para_as_que_esperam_e_nao_para_as_seguintes() {
        let parada = Parada::default();
        let esperando = parada.acompanhar();
        assert!(!esperando());
        parada.pedir();
        assert!(esperando());
        assert!(!parada.acompanhar()());
    }

    #[test]
    fn segunda_varredura_sem_mudancas() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), "a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.novos, r.inalterados, r.ausentes), (0, 1, 0));
    }

    #[test]
    fn arquivo_editado_mantem_documento() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.pdf");
        fs::write(&arq, "versao 1").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &arq);

        fs::write(&arq, "versao 2, maior").unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.editados, r.novos), (1, 0));
        assert_eq!(id_de(&conn, &arq), id);
    }

    #[test]
    fn arquivo_movido_mantem_documento() {
        let dir = tempfile::tempdir().unwrap();
        let antes = dir.path().join("entrada").join("scan001.pdf");
        let depois = dir.path().join("0002 - EXEMPLO UM").join("20261215-0002-CNPJ.pdf");
        fs::create_dir_all(antes.parent().unwrap()).unwrap();
        fs::create_dir_all(depois.parent().unwrap()).unwrap();
        fs::write(&antes, "conteudo do cartao").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &antes);

        fs::rename(&antes, &depois).unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.movidos, r.novos, r.ausentes), (1, 0, 0));
        assert_eq!(id_de(&conn, &depois), id);
    }

    #[test]
    fn arquivo_apagado_fica_ausente_e_volta_ao_reaparecer() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.pdf");
        fs::write(&arq, "a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &arq);

        let copia = fs::read(&arq).unwrap();
        fs::remove_file(&arq).unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!(r.ausentes, 1);
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 0);

        // Reaparece em outro lugar, numa varredura posterior: é o mesmo documento.
        let novo = dir.path().join("outra").join("a.pdf");
        fs::create_dir_all(novo.parent().unwrap()).unwrap();
        fs::write(&novo, copia).unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.movidos, r.novos), (1, 0));
        assert_eq!(id_de(&conn, &novo), id);
    }

    fn ausente(conn: &Connection, id: i64) -> bool {
        conn.query_row("SELECT ausente_desde IS NOT NULL FROM documento WHERE id = ?1", [id], |l| {
            l.get(0)
        })
        .unwrap()
    }

    #[test]
    fn arquivo_que_ficou_so_na_nuvem_continua_presente() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("Certidão – nº 1.pdf");
        fs::write(&arq, "conteúdo").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &arq);

        // "Liberar espaço" do OneDrive: o arquivo continua lá, mas só na nuvem.
        nuvem_de_teste::marcar(&arq);
        let r = varrer_sem_progresso(&mut conn, dir.path());
        nuvem_de_teste::desmarcar(&arq);
        assert_eq!((r.somente_nuvem, r.ausentes, r.editados), (1, 0, 0));
        assert!(!ausente(&conn, id));
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 1);

        // De volta ao disco: o mesmo documento, sem mudança.
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.inalterados, r.novos, r.ausentes), (1, 0, 0));
        assert_eq!(id_de(&conn, &arq), id);
    }

    #[test]
    fn copia_nao_leva_a_ficha_de_arquivo_so_na_nuvem() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("a.pdf");
        fs::write(&original, "mesmo conteúdo").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &original);
        conn.execute(
            "INSERT INTO ficha (documento_id, detalhe, valor, origem) VALUES (?1, 'tema', 'Tributário', 'manual')",
            [id],
        )
        .unwrap();

        // O original fica só na nuvem e aparece uma cópia com o mesmo conteúdo.
        nuvem_de_teste::marcar(&original);
        let copia = dir.path().join("copia").join("a.pdf");
        fs::create_dir_all(copia.parent().unwrap()).unwrap();
        fs::write(&copia, "mesmo conteúdo").unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        nuvem_de_teste::desmarcar(&original);
        assert_eq!((r.movidos, r.novos, r.copias, r.ausentes), (0, 1, 1, 0));
        assert_eq!(id_de(&conn, &original), id, "o original continua com o mesmo documento");
        assert_ne!(id_de(&conn, &copia), id);
        let manual: String = conn
            .query_row("SELECT valor FROM ficha WHERE documento_id = ?1 AND origem = 'manual'", [id], |l| {
                l.get(0)
            })
            .unwrap();
        assert_eq!(manual, "Tributário");
    }

    #[test]
    fn ausente_que_esta_so_na_nuvem_volta_a_ficar_presente() {
        // Catálogo marcado como ausente por uma versão anterior (que pulava esses arquivos).
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.pdf");
        fs::write(&arq, "a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &arq);
        conn.execute("UPDATE documento SET ausente_desde = datetime('now') WHERE id = ?1", [id]).unwrap();

        nuvem_de_teste::marcar(&arq);
        varrer_sem_progresso(&mut conn, dir.path());
        nuvem_de_teste::desmarcar(&arq);
        assert!(!ausente(&conn, id));
    }

    #[test]
    fn arquivo_novo_so_na_nuvem_espera_ser_baixado() {
        let dir = tempfile::tempdir().unwrap();
        let arq = dir.path().join("a.pdf");
        fs::write(&arq, "a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        nuvem_de_teste::marcar(&arq);
        let r = varrer_sem_progresso(&mut conn, dir.path());
        nuvem_de_teste::desmarcar(&arq);
        assert_eq!((r.somente_nuvem, r.novos), (1, 0));
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 0);
    }

    #[test]
    fn duplicados_sao_listados() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), "igual").unwrap();
        fs::write(dir.path().join("b.pdf"), "igual").unwrap();
        fs::write(dir.path().join("c.pdf"), "diferente").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!(r.duplicados.len(), 1);
        assert_eq!(r.duplicados[0].caminhos.len(), 2);
    }

    #[test]
    fn varredura_parcial_reconhece_movimento_entre_subpastas() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("A");
        let b = dir.path().join("B");
        let c = dir.path().join("C");
        for p in [&a, &b, &c] {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(a.join("doc.pdf"), "conteudo").unwrap();
        fs::write(c.join("outro.pdf"), "outro").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        let id = id_de(&conn, &a.join("doc.pdf"));

        fs::rename(a.join("doc.pdf"), b.join("doc.pdf")).unwrap();
        fs::remove_file(c.join("outro.pdf")).unwrap();
        // Só A e B: C não é percorrida, então "outro.pdf" ainda não fica ausente.
        let r = varrer_partes(&mut conn, dir.path(), &[b.clone(), a.clone()], |_| {}).unwrap();
        assert_eq!((r.movidos, r.novos, r.ausentes), (1, 0, 0));
        assert_eq!(id_de(&conn, &b.join("doc.pdf")), id);
    }

    #[test]
    fn subpasta_apagada_marca_documentos_ausentes() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("A");
        fs::create_dir_all(&a).unwrap();
        fs::write(a.join("doc.pdf"), "x").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        fs::remove_dir_all(&a).unwrap();
        let r = varrer_partes(&mut conn, dir.path(), &[a.clone()], |_| {}).unwrap();
        assert_eq!(r.ausentes, 1);
    }

    #[test]
    fn movido_entre_pastas_vigiadas_em_qualquer_ordem() {
        for inverter in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let x = dir.path().join("EXEMPLO UM");
            let s = dir.path().join("EXEMPLO DOIS");
            fs::create_dir_all(&x).unwrap();
            fs::create_dir_all(&s).unwrap();
            fs::write(x.join("README.md"), "padrao de pastas").unwrap();
            let mut conn = catalogo::abrir_em_memoria().unwrap();
            varrer_sem_progresso(&mut conn, &x);
            varrer_sem_progresso(&mut conn, &s);
            let id = id_de(&conn, &x.join("README.md"));

            fs::rename(x.join("README.md"), s.join("README.md")).unwrap();
            let mut pedidos = vec![(x.clone(), vec![]), (s.clone(), vec![])];
            if inverter {
                pedidos.reverse();
            }
            let r = varrer_varias(&mut conn, &pedidos, |_| {}, &|| false).unwrap();
            let total = |f: fn(&Resumo) -> u64| r.iter().map(f).sum::<u64>();
            assert_eq!(total(|r| r.movidos), 1, "ordem invertida: {inverter}");
            assert_eq!(total(|r| r.novos), 0);
            assert_eq!(total(|r| r.ausentes), 0);
            assert_eq!(id_de(&conn, &s.join("README.md")), id);
        }
    }

    #[test]
    fn movido_de_pasta_que_deixou_de_ser_vigiada() {
        // Vigiava a gaveta; parou de vigiar, moveu a pasta para dentro de outra e vigiou esta.
        let dir = tempfile::tempdir().unwrap();
        let base = std::path::absolute(dir.path()).unwrap();
        let antiga = base.join("0002 - CLIENTE");
        fs::create_dir_all(&antiga).unwrap();
        fs::write(antiga.join("a.pdf"), "conteudo a").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, &antiga);
        let id = id_de(&conn, &antiga.join("a.pdf"));

        let nova = base.join("PESSOA JURIDICA");
        fs::create_dir_all(&nova).unwrap();
        fs::rename(&antiga, nova.join("0002 - CLIENTE")).unwrap();
        let r = varrer_sem_progresso(&mut conn, &nova);
        assert_eq!((r.movidos, r.novos, r.copias), (1, 0, 0));
        assert_eq!(id_de(&conn, &nova.join("0002 - CLIENTE").join("a.pdf")), id);
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 1);

        // Uma cópia de verdade (o original continua lá) segue sendo cópia.
        fs::copy(nova.join("0002 - CLIENTE").join("a.pdf"), base.join("fora.pdf")).unwrap();
        let r = varrer_sem_progresso(&mut conn, &base);
        assert_eq!((r.movidos, r.copias), (0, 1));
    }

    #[test]
    fn copia_e_novo_documento_com_mesmo_hash() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.pdf"), "igual").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, dir.path());
        fs::copy(dir.path().join("a.pdf"), dir.path().join("a - Copia.pdf")).unwrap();
        let r = varrer_sem_progresso(&mut conn, dir.path());
        assert_eq!((r.novos, r.copias, r.duplicados.len()), (1, 1, 1));
        assert_eq!(
            calcular_hash(&dir.path().join("a.pdf")).unwrap(),
            calcular_hash(&dir.path().join("a - Copia.pdf")).unwrap()
        );
    }

    #[test]
    fn escopos_reduzidos() {
        let raiz = std::path::absolute("/tmp/raiz").unwrap();
        let r = reduzir_escopos(&raiz, &[raiz.join("a/b"), raiz.join("a"), raiz.join("c")]);
        assert_eq!(r, vec![raiz.join("a"), raiz.join("c")]);
        assert_eq!(reduzir_escopos(&raiz, &[]), vec![raiz.clone()]);
        assert_eq!(reduzir_escopos(&raiz, &[PathBuf::from("/outro")]), vec![raiz.clone()]);
    }

    #[test]
    fn pasta_com_sublinhado_nao_mistura_com_vizinha() {
        // "00_A" não pode ser tratada como prefixo de "00XA" (no LIKE, "_" casa qualquer letra).
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("00_A");
        let p2 = dir.path().join("00XA");
        fs::create_dir_all(&p1).unwrap();
        fs::create_dir_all(&p2).unwrap();
        fs::write(p2.join("x.pdf"), "x").unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varrer_sem_progresso(&mut conn, &p2);
        let r = varrer_sem_progresso(&mut conn, &p1);
        assert_eq!(r.ausentes, 0);
        assert_eq!(catalogo::total_documentos(&conn).unwrap(), 1);
    }
}
