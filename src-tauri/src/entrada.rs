//! Caixa de entrada: arquivos que chegaram e ainda não foram arquivados.
//!
//! A caixa é uma pasta do gabinete, indicada no esquema (`[caixa_entrada]`). A pessoa escolhe a
//! gaveta, o tipo de arquivo e os detalhes que formam o nome; o app mostra o nome e a pasta, e só
//! move depois da confirmação, pelo mesmo caminho de "Renomear e mover" (ver `operacao`).

use crate::cadastro;
use crate::esquema::{ARQUIVO_ESQUEMA, DETALHE_TIPO, EsquemaCompilado, MODELOS, normalizar};
use crate::ficha::{self, Alteracao};
use crate::gabinete::{self, EstadoEsquema};
use crate::navegacao::{self, Arquivo};
use crate::operacao::{self, PropostaArquivo};
use crate::varredura::{deve_ignorar, prefixo_da_pasta};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct Caixa {
    pub raiz: String,
    pub gabinete: String,
    /// Pasta da caixa de entrada, como está no esquema. `None` = ainda não definida.
    pub pasta: Option<String>,
    /// Nome para sugerir quando não está definida.
    pub sugestao: String,
    pub pasta_existe: bool,
    /// Nome da gaveta no esquema (ex.: "Cliente"); `None` = gabinete sem gavetas.
    pub nome_gaveta: Option<String>,
    pub gavetas: Vec<String>,
    pub arquivos: Vec<ArquivoEntrada>,
    /// O que muda se o esquema for atualizado pelo modelo do app. Vazio = está em dia.
    pub atualizacao: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArquivoEntrada {
    #[serde(flatten)]
    pub arquivo: Arquivo,
    /// Pasta dentro da caixa de entrada (vazio = direto nela).
    pub subpasta: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Adicao {
    pub copiados: usize,
    pub falhas: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Aberto {
    pub ficha: ficha::Ficha,
    /// Gaveta e valores que o nome do arquivo já diz, ou que a ficha já tem.
    pub gaveta: Option<String>,
    pub valores: BTreeMap<String, String>,
    /// Detalhe que dá nome às pastas do primeiro nível (ex.: tema) e as pastas que já existem.
    pub pastas: BTreeMap<String, Vec<String>>,
    /// Outro documento presente com o mesmo conteúdo.
    pub copia_de: Option<String>,
}

/// O que a pessoa escolheu na tela. Um valor vazio quer dizer "sem valor".
#[derive(Debug, Clone, Deserialize)]
pub struct Escolha {
    pub gaveta: Option<String>,
    pub valores: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Campo {
    pub codigo: String,
    pub obrigatorio: bool,
    /// Formato exigido para a data ("AAAA" ou "AAAA-MM"), se o tipo tem periodicidade.
    pub formato: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Conferencia {
    /// Detalhes a preencher para o tipo escolhido.
    pub campos: Vec<Campo>,
    pub proposta: Option<PropostaArquivo>,
    /// Por que ainda não há proposta (ex.: o que falta preencher).
    pub falta: Option<String>,
}

fn erro_bd(e: rusqlite::Error) -> String {
    format!("Erro no catálogo: {e}")
}

/// Pasta do esquema ("A\B") a partir da raiz, com a barra do sistema.
pub fn juntar(raiz: &Path, pasta: &str) -> PathBuf {
    pasta.split(['\\', '/']).fold(raiz.to_path_buf(), |p, parte| p.join(parte))
}

/// A caixa de entrada não pode ficar dentro de uma gaveta: os arquivos dela seriam de um só
/// sujeito, e o app os trataria como já arquivados.
pub fn conferir_local(esquema: &EsquemaCompilado, pasta: &str) -> Result<(), String> {
    let primeira = pasta.split(['\\', '/']).next().unwrap_or_default();
    if esquema.tipo_pasta_gaveta(primeira) == "gaveta" {
        return Err(format!("\"{primeira}\" é uma gaveta. Escolha uma pasta fora das gavetas."));
    }
    Ok(())
}

fn pastas_da_raiz(raiz: &Path) -> Vec<String> {
    let mut nomes: Vec<String> = std::fs::read_dir(raiz)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !deve_ignorar(n))
        .collect();
    nomes.sort_by_cached_key(|n| normalizar(n));
    nomes
}

/// A caixa de entrada do gabinete e os arquivos dela (também os das subpastas).
pub fn caixa(conn: &Connection, raiz: &Path, esquema: &EsquemaCompilado) -> Result<Caixa, String> {
    let e = &esquema.esquema;
    let pastas = pastas_da_raiz(raiz);
    let pasta = e.caixa_entrada.as_ref().map(|c| c.pasta.clone());
    let sugestao = pastas
        .iter()
        .find(|n| normalizar(n).contains("entrada") && esquema.tipo_pasta_gaveta(n) != "gaveta")
        .cloned()
        .or_else(|| {
            let (_, _, texto) = MODELOS.iter().find(|(c, _, _)| *c == e.gabinete.codigo)?;
            let modelo = EsquemaCompilado::de_texto(texto).ok()?;
            modelo.esquema.caixa_entrada.map(|c| c.pasta)
        })
        .unwrap_or("Entrada".into());
    let completa = pasta.as_deref().map(|p| juntar(raiz, p));
    let arquivos = match &completa {
        Some(p) => arquivos_da_caixa(conn, p)?,
        None => Vec::new(),
    };
    Ok(Caixa {
        raiz: raiz.to_string_lossy().into_owned(),
        gabinete: esquema.nome().to_string(),
        pasta_existe: completa.is_some_and(|p| p.is_dir()),
        pasta,
        sugestao,
        nome_gaveta: esquema.nome_gaveta().map(str::to_string),
        gavetas: match e.gaveta {
            Some(_) => pastas.into_iter().filter(|n| esquema.tipo_pasta_gaveta(n) == "gaveta").collect(),
            None => Vec::new(),
        },
        arquivos,
        // Um problema aqui não impede de usar a caixa: só não oferece a atualização.
        atualizacao: std::fs::read_to_string(raiz.join(ARQUIVO_ESQUEMA))
            .ok()
            .and_then(|t| cadastro::atualizacao_do_modelo(&t).ok().flatten())
            .map(|(_, mudancas)| mudancas)
            .unwrap_or_default(),
    })
}

/// Copia arquivos de fora para a caixa de entrada. O original fica onde está, e nada é
/// substituído: um nome que já existe ganha um número. Devolve quantos foram copiados e as falhas.
pub fn adicionar(raiz: &Path, esquema: &EsquemaCompilado, arquivos: &[String]) -> Result<Adicao, String> {
    let caixa = esquema.esquema.caixa_entrada.as_ref().ok_or("Defina antes a caixa de entrada.")?;
    let pasta = juntar(raiz, &caixa.pasta);
    if !pasta.is_dir() {
        return Err(format!("A pasta da caixa de entrada não existe: {}", pasta.display()));
    }
    let mut r = Adicao { copiados: 0, falhas: Vec::new() };
    for a in arquivos {
        match copiar(Path::new(a), &pasta) {
            Ok(()) => r.copiados += 1,
            Err(e) => r.falhas.push(format!("{a}: {e}")),
        }
    }
    Ok(r)
}

fn copiar(origem: &Path, pasta: &Path) -> Result<(), String> {
    let nome = origem.file_name().and_then(|n| n.to_str()).ok_or("nome de arquivo inválido")?;
    if deve_ignorar(nome) {
        return Err("este arquivo não entra no catálogo".into());
    }
    if origem.starts_with(pasta) {
        return Err("já está na caixa de entrada".into());
    }
    let texto = |e: std::io::Error| e.to_string();
    let mut de = std::fs::File::open(origem).map_err(texto)?;
    let meta = de.metadata().map_err(texto)?;
    if !meta.is_file() {
        return Err("não é um arquivo".into());
    }
    let (destino, mut para) = criar_sem_substituir(pasta, nome).map_err(texto)?;
    let copia = std::io::copy(&mut de, &mut para).and_then(|_| para.sync_all());
    if let Err(e) = copia {
        // Só a cópia incompleta, criada agora por este app, é retirada.
        drop(para);
        let _ = std::fs::remove_file(&destino);
        return Err(texto(e));
    }
    // A data de modificação acompanha a cópia; sem ela, a cópia continua válida.
    if let Ok(data) = meta.modified() {
        let _ = para.set_modified(data);
    }
    Ok(())
}

/// Cria "nome.pdf" ou, se já existir, "nome (2).pdf", "nome (3).pdf"…
fn criar_sem_substituir(pasta: &Path, nome: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    let p = Path::new(nome);
    let base = p.file_stem().unwrap_or_default().to_string_lossy();
    let extensao = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    loop {
        let destino = match n {
            1 => pasta.join(nome),
            _ => pasta.join(format!("{base} ({n}){extensao}")),
        };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&destino) {
            Ok(f) => return Ok((destino, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn arquivos_da_caixa(conn: &Connection, pasta: &Path) -> Result<Vec<ArquivoEntrada>, String> {
    let prefixo = prefixo_da_pasta(&pasta.to_string_lossy());
    let mut encontrados: Vec<(i64, String)> = {
        let mut st = conn
            .prepare(
                "SELECT id, caminho FROM documento
                  WHERE ausente_desde IS NULL AND substr(caminho, 1, ?1) = ?2",
            )
            .map_err(erro_bd)?;
        let linhas = st
            .query_map(params![prefixo.chars().count() as i64, prefixo], |l| Ok((l.get(0)?, l.get(1)?)))
            .map_err(erro_bd)?;
        linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)?
    };
    encontrados.sort_by_cached_key(|(_, c)| normalizar(c));
    let itens: Vec<(i64, Option<i64>)> = encontrados.iter().map(|(id, _)| (*id, None)).collect();
    let arquivos = navegacao::arquivos_por_id(conn, &itens).map_err(erro_bd)?;
    Ok(arquivos
        .into_iter()
        .map(|arquivo| ArquivoEntrada {
            subpasta: Path::new(&arquivo.documento.caminho[prefixo.len()..])
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            arquivo,
        })
        .collect())
}

/// O documento está na caixa de entrada deste gabinete? Devolve o caminho dele.
fn conferir_na_caixa(
    conn: &Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
) -> Result<PathBuf, String> {
    let caminho: String = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [id], |l| l.get(0))
        .map_err(|_| "Documento não encontrado no catálogo.".to_string())?;
    let caminho = PathBuf::from(caminho);
    match &esquema.esquema.caixa_entrada {
        Some(c) if caminho.starts_with(juntar(raiz, &c.pasta)) => Ok(caminho),
        _ => Err("O documento não está mais na caixa de entrada.".into()),
    }
}

pub fn abrir(
    conn: &Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
) -> Result<Aberto, String> {
    let caminho = conferir_na_caixa(conn, id, raiz, esquema)?;
    let ficha = ficha::montar(conn, id, esquema)?;
    let nome = caminho.file_name().unwrap_or_default().to_string_lossy();
    let (codigo, lidos) = esquema.ler_nome(&nome).unwrap_or_default();
    let mut valores: BTreeMap<String, String> = lidos.into_iter().collect();
    // O que a pessoa já preencheu na ficha vale mais do que o nome.
    for d in ficha.detalhes.iter().filter(|d| d.editavel) {
        if let Some(v) = d.manuais.first() {
            valores.insert(d.codigo.clone(), v.clone());
        }
    }
    // Só se uma única gaveta tiver o código.
    let gaveta = codigo.and_then(|c| {
        let mut com_codigo = pastas_da_raiz(raiz)
            .into_iter()
            .filter(|p| esquema.codigo_gaveta(p).is_some_and(|x| x == c));
        let primeira = com_codigo.next()?;
        com_codigo.next().is_none().then_some(primeira)
    });
    let copia_de = conn
        .query_row(
            "SELECT o.caminho FROM documento d JOIN documento o ON o.hash = d.hash AND o.id <> d.id
              WHERE d.id = ?1 AND o.ausente_desde IS NULL ORDER BY o.caminho LIMIT 1",
            [id],
            |l| l.get(0),
        )
        .optional()
        .map_err(erro_bd)?;
    let pastas = esquema
        .detalhe_da_pasta()
        .map(|d| {
            let nomes = pastas_da_raiz(raiz)
                .into_iter()
                .filter(|n| !esquema.na_caixa(std::slice::from_ref(n)))
                // Pastas ocultas e as de controle do GoodSync não são temas.
                .filter(|n| !n.starts_with('.') && !n.eq_ignore_ascii_case("_gsdata_"))
                .collect();
            (d.codigo.clone(), nomes)
        })
        .into_iter()
        .collect();
    Ok(Aberto { ficha, gaveta, valores, pastas, copia_de })
}

/// Confere os valores e devolve-os na forma do esquema (vazio = sem valor).
fn validar(esquema: &EsquemaCompilado, escolha: &Escolha) -> Result<Vec<(String, String)>, String> {
    let mut saida = Vec::new();
    for (detalhe, valor) in &escolha.valores {
        let valor = valor.trim();
        let v = match valor {
            "" => String::new(),
            v => ficha::validar(esquema, detalhe, &[v.to_string()])?.remove(0),
        };
        saida.push((detalhe.clone(), v));
    }
    Ok(saida)
}

pub fn conferir(
    conn: &Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
    escolha: &Escolha,
) -> Result<Conferencia, String> {
    conferir_na_caixa(conn, id, raiz, esquema)?;
    let tipo = escolha.valores.get(DETALHE_TIPO).map(String::as_str).unwrap_or_default();
    let data = esquema.formato_da_data(tipo);
    let campos = esquema
        .campos_do_tipo(tipo)
        .into_iter()
        .map(|(codigo, obrigatorio)| Campo {
            formato: data.filter(|(d, _)| *d == codigo).map(|(_, f)| f),
            codigo,
            obrigatorio,
        })
        .collect();
    let proposta = propor(conn, id, raiz, esquema, escolha);
    let (proposta, falta) = match proposta {
        Ok(p) => (Some(p), None),
        Err(e) => (None, Some(e)),
    };
    Ok(Conferencia { campos, proposta, falta })
}

fn propor(
    conn: &Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
    escolha: &Escolha,
) -> Result<PropostaArquivo, String> {
    let gaveta = escolha.gaveta.as_deref().filter(|g| !g.is_empty());
    if let (Some(nome), None) = (esquema.nome_gaveta(), gaveta) {
        return Err(format!("Escolha: {nome}."));
    }
    if escolha.valores.get(DETALHE_TIPO).is_none_or(|t| t.trim().is_empty()) {
        return Err("Escolha o Tipo de arquivo.".into());
    }
    operacao::propor(conn, id, raiz, esquema, gaveta, &validar(esquema, escolha)?)
}

/// Salva a ficha, renomeia e move o documento para o destino confirmado.
pub fn arquivar(
    conn: &mut Connection,
    id: i64,
    raiz: &Path,
    estado: &EstadoEsquema,
    escolha: &Escolha,
    caminho_antes: &str,
    destino: &str,
) -> Result<(), String> {
    let EstadoEsquema::Carregado(esquema) = estado else {
        return Err("O gabinete não tem esquema válido.".into());
    };
    conferir_na_caixa(conn, id, raiz, esquema)?;
    // Confere tudo antes de gravar a ficha.
    let p = propor(conn, id, raiz, esquema, escolha)?;
    let opcao = p.opcoes.iter().find(|o| o.caminho == destino);
    match opcao {
        Some(o) if p.caminho_antes == caminho_antes => {
            if let Some(i) = &o.impedimento {
                return Err(i.clone());
            }
        }
        _ => return Err("O documento mudou depois da confirmação. Confira a proposta de novo.".into()),
    }
    let alteracoes: Vec<Alteracao> = validar(esquema, escolha)?
        .into_iter()
        .map(|(detalhe, v)| Alteracao { detalhe, valores: (!v.is_empty()).then(|| vec![v]) })
        .collect();
    ficha::salvar(conn, id, raiz, estado, &alteracoes)?;
    let gaveta = escolha.gaveta.as_deref().filter(|g| !g.is_empty());
    operacao::executar(conn, id, raiz, esquema, gaveta, caminho_antes, destino)?;
    // O arquivo já mudou: uma falha aqui não pode parecer que nada foi feito.
    let _ = gabinete::atualizar_fichas(conn, raiz, estado, Some(&[id]));
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::gabinete::{Esquemas, criar_esquema};
    use crate::{catalogo, varredura};
    use std::fs;
    use std::sync::Arc;

    const G: &str = "0123 - EMPRESA";
    const ENTRADA: &str = "##01_ENTRADA_GERAL";

    fn preparar(modelo: usize, arquivos: &[&str]) -> (tempfile::TempDir, PathBuf, Connection, EstadoEsquema) {
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap();
        for a in arquivos {
            let c = juntar(&raiz, a);
            fs::create_dir_all(c.parent().unwrap()).unwrap();
            fs::write(&c, format!("conteudo de {}", c.file_name().unwrap().to_string_lossy())).unwrap();
        }
        criar_esquema(&raiz, MODELOS[modelo].2).unwrap();
        let mut conn = catalogo::abrir_em_memoria().unwrap();
        varredura::varrer(&mut conn, &raiz, |_| {}).unwrap();
        let estado = Esquemas::default().recarregar(&raiz);
        gabinete::atualizar_fichas(&mut conn, &raiz, &estado, None).unwrap();
        (dir, raiz, conn, estado)
    }

    fn esquema(e: &EstadoEsquema) -> Arc<EsquemaCompilado> {
        let EstadoEsquema::Carregado(e) = e else { panic!() };
        e.clone()
    }

    fn escolha(gaveta: Option<&str>, valores: &[(&str, &str)]) -> Escolha {
        Escolha {
            gaveta: gaveta.map(str::to_string),
            valores: valores.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        }
    }

    const DAS: &[(&str, &str)] =
        &[("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026-11"), ("versao", "")];

    #[test]
    fn lista_arquiva_e_desfaz() {
        let (_d, raiz, mut conn, estado) = preparar(
            0,
            &[
                "##01_ENTRADA_GERAL/guia.pdf",
                "##01_ENTRADA_GERAL/scanner/Ação.pdf",
                "0123 - EMPRESA/80_ATENDIMENTO/a.pdf",
                "##00_MODELOS/m.pdf",
            ],
        );
        let e = esquema(&estado);
        let c = caixa(&conn, &raiz, &e).unwrap();
        assert_eq!((c.pasta.as_deref(), c.pasta_existe), (Some(ENTRADA), true));
        assert_eq!(c.gavetas, [G]);
        let lista: Vec<(&str, &str)> =
            c.arquivos.iter().map(|a| (a.arquivo.nome.as_str(), a.subpasta.as_str())).collect();
        assert_eq!(lista, [("guia.pdf", ""), ("Ação.pdf", "scanner")]);

        let id = c.arquivos[0].arquivo.documento.id;
        let falta = |v: &Escolha| conferir(&conn, id, &raiz, &e, v).unwrap().falta.unwrap();
        assert!(falta(&escolha(None, DAS)).contains("Cliente"));
        assert!(falta(&escolha(Some(G), &[])).contains("Tipo de arquivo"));
        assert!(falta(&escolha(Some(G), &[("tipo_arquivo", "DAS")])).contains("Competência"));
        assert!(falta(&escolha(Some(G), &[("tipo_arquivo", "DAS"), ("competencia", "2026-1")])).contains("não é um período"));
        assert!(falta(&escolha(Some("0999 - NAO EXISTE"), DAS)).contains("não existe"));
        assert!(falta(&escolha(Some("##00_MODELOS"), DAS)).contains("não é uma gaveta"));

        let ok = escolha(Some(G), DAS);
        let r = conferir(&conn, id, &raiz, &e, &ok).unwrap();
        assert_eq!(r.campos.len(), 4);
        let p = r.proposta.unwrap();
        assert_eq!(p.nome_depois, "2026-11_0123_DAS_GUIA.pdf");
        let manuais = |c: &Connection| -> i64 {
            c.query_row("SELECT count(*) FROM ficha WHERE origem = 'manual'", [], |l| l.get(0)).unwrap()
        };
        assert_eq!(manuais(&conn), 0, "conferir não grava nada");
        // Destino diferente do confirmado: nada muda, nem a ficha.
        assert!(arquivar(&mut conn, id, &raiz, &estado, &ok, &p.caminho_antes, "outro").is_err());
        assert_eq!(manuais(&conn), 0);

        arquivar(&mut conn, id, &raiz, &estado, &ok, &p.caminho_antes, &p.opcoes[0].caminho).unwrap();
        assert!(Path::new(&p.opcoes[0].caminho).is_file() && !Path::new(&p.caminho_antes).exists());
        assert_eq!(caixa(&conn, &raiz, &e).unwrap().arquivos.len(), 1);
        let (situacao, gaveta): (String, String) = conn
            .query_row(
                "SELECT d.situacao, f.valor FROM documento d JOIN ficha f ON f.documento_id = d.id
                  WHERE d.id = ?1 AND f.detalhe = 'gaveta'",
                [id],
                |l| Ok((l.get(0)?, l.get(1)?)),
            )
            .unwrap();
        assert_eq!((situacao.as_str(), gaveta.as_str()), ("no_padrao", G));
        assert!(conferir(&conn, id, &raiz, &e, &ok).is_err(), "já saiu da caixa");

        let op = operacao::listar(&conn, 1).unwrap()[0].id;
        operacao::desfazer(&mut conn, op).unwrap();
        assert_eq!(caixa(&conn, &raiz, &e).unwrap().arquivos.len(), 2);
    }

    #[test]
    fn aproveita_o_nome_certo_e_avisa_copia() {
        let (_d, raiz, conn, estado) = preparar(
            0,
            &[
                "##01_ENTRADA_GERAL/2026-11_0123_DAS_GUIA.pdf",
                "0123 - EMPRESA/20_FISCAL/2026/2026-11/2026-11_0123_DAS_GUIA.pdf",
            ],
        );
        let e = esquema(&estado);
        let id = caixa(&conn, &raiz, &e).unwrap().arquivos[0].arquivo.documento.id;
        let a = abrir(&conn, id, &raiz, &e).unwrap();
        assert_eq!(a.gaveta.as_deref(), Some(G));
        assert_eq!(a.valores["competencia"], "2026-11");
        assert!(a.copia_de.unwrap().contains("20_FISCAL"));
        let r = conferir(&conn, id, &raiz, &e, &Escolha { gaveta: a.gaveta, valores: a.valores }).unwrap();
        assert!(r.proposta.unwrap().opcoes[0].impedimento.is_some(), "nunca substitui");
    }

    #[test]
    fn definir_a_caixa_no_esquema() {
        let (d, raiz, conn, estado) = preparar(1, &["Entrada/lc214.pdf", "Reforma/x.pdf"]);
        let c = caixa(&conn, &raiz, &esquema(&estado)).unwrap();
        assert_eq!((c.pasta, c.sugestao.as_str(), c.nome_gaveta), (None, "Entrada", None));
        let copias = tempfile::tempdir().unwrap();
        cadastro::salvar_caixa_entrada(&raiz, copias.path(), "Entrada").unwrap();
        let texto = fs::read_to_string(raiz.join(crate::esquema::ARQUIVO_ESQUEMA)).unwrap();
        assert!(texto.contains("[caixa_entrada]\npasta = \"Entrada\"") && texto.contains("# Esquema do gabinete"));
        assert!(cadastro::salvar_caixa_entrada(&raiz, copias.path(), r"..\X").is_err());

        let estado = Esquemas::default().recarregar(&raiz);
        let e = esquema(&estado);
        let c = caixa(&conn, &raiz, &e).unwrap();
        // Gabinete sem gavetas: basta o tipo e os detalhes.
        let norma = escolha(
            None,
            &[("tipo_arquivo", "NORMA"), ("especie", "LC"), ("numero", "214"), ("ano", "2025"), ("titulo", "Reforma"), ("tema", "Reforma")],
        );
        let p = conferir(&conn, c.arquivos[0].arquivo.documento.id, &raiz, &e, &norma).unwrap().proposta.unwrap();
        assert_eq!(p.nome_depois, "LC-214-2025 - Reforma.pdf");
        assert_eq!(p.opcoes[0].pasta.replace('\\', "/"), "Reforma/Legislação");

        cadastro::desfazer(&raiz, copias.path()).unwrap();
        assert!(!fs::read_to_string(raiz.join(crate::esquema::ARQUIVO_ESQUEMA)).unwrap().contains("[caixa_entrada]"));
        assert!(conferir_local(&esquema(&Esquemas::default().recarregar(&raiz)), "Entrada").is_ok());
        let pj = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
        assert!(conferir_local(&pj, "0123 - EMPRESA/x").is_err());
        drop(d);
    }

    #[test]
    fn na_biblioteca_o_tema_e_o_tipo_dao_a_pasta() {
        let (_d, raiz, mut conn, _) = preparar(
            1,
            &["Entrada/manual.pdf", "Entrada/n.pdf", "Reforma/Guias/x.pdf", "Reforma/Legislação/Projetos de Lei/y.pdf",
              "Holding/y.pdf", "_gsdata_/z.txt"],
        );
        let copias = tempfile::tempdir().unwrap();
        cadastro::salvar_caixa_entrada(&raiz, copias.path(), "Entrada").unwrap();
        let estado = Esquemas::default().recarregar(&raiz);
        let e = esquema(&estado);
        let ids: Vec<i64> =
            caixa(&conn, &raiz, &e).unwrap().arquivos.iter().map(|a| a.arquivo.documento.id).collect();
        let a = abrir(&conn, ids[0], &raiz, &e).unwrap();
        assert_eq!(a.pastas["tema"], ["Holding", "Reforma"], "só o primeiro nível, sem a caixa");
        let manual = |tema| escolha(None, &[("tipo_arquivo", "MANUAL"), ("fonte", "RFB"), ("titulo", "CBS"), ("tema", tema)]);
        let ver = |id, v: &Escolha| {
            let mut p = conferir(&conn, id, &raiz, &e, v).unwrap().proposta.unwrap();
            assert_eq!(p.opcoes.len(), 1);
            let o = p.opcoes.remove(0);
            (o.pasta.replace('\\', "/"), o.pasta_nova, o.caminho, p.caminho_antes)
        };
        assert_eq!(ver(ids[0], &manual("Simples Nacional")).0, "Simples Nacional/Guias");
        assert!(ver(ids[0], &manual("Holding")).1, "Holding ainda não tem Guias");
        let norma = |especie| {
            escolha(None, &[("tipo_arquivo", "NORMA"), ("especie", especie), ("numero", "68"), ("ano", "2024"),
                            ("titulo", "CBS"), ("tema", "Reforma")])
        };
        assert_eq!(ver(ids[1], &norma("PL")).0, "Reforma/Legislação/Projetos de Lei");
        assert_eq!(ver(ids[1], &norma("Decreto")).0, "Reforma/Legislação", "sem a subpasta, não cria");

        let v = manual("reforma");
        let (pasta, nova, destino, antes) = ver(ids[0], &v);
        assert_eq!((pasta.as_str(), nova), ("Reforma/Guias", false));
        arquivar(&mut conn, ids[0], &raiz, &estado, &v, &antes, &destino).unwrap();
        assert!(raiz.join("Reforma").join("Guias").join("RFB - CBS.pdf").is_file());
        let situacao: String =
            conn.query_row("SELECT situacao FROM documento WHERE id = ?1", [ids[0]], |l| l.get(0)).unwrap();
        assert_eq!(situacao, "no_padrao");
        assert!(operacao::propor(&conn, ids[0], &raiz, &e, None, &[]).unwrap().sem_mudanca);
    }

    #[test]
    fn adicionar_copia_sem_substituir() {
        let (_d, raiz, _c, estado) = preparar(0, &["##01_ENTRADA_GERAL/nota.pdf"]);
        let e = esquema(&estado);
        let fora = tempfile::tempdir().unwrap();
        let nota = fora.path().join("nota.pdf");
        fs::write(&nota, "outra nota").unwrap();
        let texto = |p: &Path| p.to_string_lossy().into_owned();
        let na_caixa = raiz.join(ENTRADA).join("nota.pdf");
        let r = adicionar(&raiz, &e, &[texto(&nota), texto(&na_caixa), texto(&fora.path().join("nao existe.pdf"))])
            .unwrap();
        assert_eq!((r.copiados, r.falhas.len()), (1, 2));
        assert_eq!(fs::read_to_string(&na_caixa).unwrap(), "conteudo de nota.pdf");
        assert_eq!(fs::read_to_string(raiz.join(ENTRADA).join("nota (2).pdf")).unwrap(), "outra nota");
        assert!(nota.is_file(), "o original fica onde está");
    }

    #[test]
    fn esquema_antigo_recebe_a_caixa() {
        let (_d, raiz, _c, _e) = preparar(0, &["##01_ENTRADA_GERAL/a.pdf"]);
        let arquivo = raiz.join(crate::esquema::ARQUIVO_ESQUEMA);
        fs::write(&arquivo, include_str!("../testes/clientes_pj_nomes_antigos.toml")).unwrap();
        let copias = tempfile::tempdir().unwrap();
        cadastro::salvar_caixa_entrada(&raiz, copias.path(), ENTRADA).unwrap();
        let e = EsquemaCompilado::da_pasta(&raiz).unwrap().unwrap();
        assert_eq!(e.esquema.caixa_entrada.unwrap().pasta, ENTRADA);
    }
}
