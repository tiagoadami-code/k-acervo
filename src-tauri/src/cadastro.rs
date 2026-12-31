//! Cadastro do esquema: lê os detalhes e os tipos de arquivo para a tela e grava as
//! alterações de volta no arquivo `k-acervo.esquema.toml`.
//!
//! A gravação edita o arquivo no lugar (biblioteca `toml_edit`): comentários, ordem e formato
//! do que não mudou ficam como estavam. Antes de gravar:
//! - confere se o arquivo não foi alterado fora do app desde a leitura (versão = hash do texto);
//! - valida o esquema resultante (se tiver erro, nada é gravado);
//! - guarda uma cópia do arquivo anterior na pasta de dados do app (para desfazer).
//!
//! Nenhum documento é movido ou renomeado: só a classificação (ficha e situação) muda.

use crate::esquema::{MODELOS, ARQUIVO_ESQUEMA, Esquema, EsquemaCompilado, TipoDetalhe, normalizar};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value};

/// Sufixo da cópia guardada antes de um "desfazer" (não entra na lista de desfazer).
const SUFIXO_ANTES_DE_DESFAZER: &str = ".antes-de-desfazer.toml";
/// Sufixo de uma cópia que já foi restaurada.
const SUFIXO_RESTAURADA: &str = ".restaurada";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetalheCadastro {
    pub codigo: String,
    pub nome: String,
    pub tipo: TipoDetalhe,
    #[serde(default)]
    pub valores: Vec<String>,
    #[serde(default)]
    pub multipla: bool,
    #[serde(default)]
    pub novos_valores: bool,
    #[serde(default)]
    pub manter_ordem: bool,
    #[serde(default)]
    pub descricao: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestinoCadastro {
    pub pasta: String,
    /// Condição do destino, só para mostrar (ex.: "Documento = GUIA"). Vazio = sempre.
    #[serde(default)]
    pub condicao: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipoCadastro {
    pub codigo: String,
    pub nome: String,
    #[serde(default)]
    pub descricao: String,
    pub destinos: Vec<DestinoCadastro>,
    /// Detalhe que recebe a data do nome. Vazio = padrão (competência).
    #[serde(default)]
    pub data_que_vale: String,
    /// "mensal", "anual" ou vazio (vale o que o nome tiver).
    #[serde(default)]
    pub periodicidade: String,
    #[serde(default)]
    pub validade: String,
}

/// Uma abreviação da busca (sigla = significado).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbreviacaoCadastro {
    pub sigla: String,
    pub significado: String,
}

/// As abreviações que vêm nos modelos de esquema (sugeridas na tela), sem repetir.
fn abreviacoes_sugeridas() -> Vec<AbreviacaoCadastro> {
    let mut mapa = BTreeMap::new();
    for (_, _, texto) in crate::esquema::MODELOS {
        if let Ok(e) = EsquemaCompilado::de_texto(texto) {
            mapa.extend(e.esquema.abreviacoes.clone());
        }
    }
    mapa.into_iter().map(|(sigla, significado)| AbreviacaoCadastro { sigla, significado }).collect()
}

/// O que a tela recebe.
#[derive(Debug, Clone, Serialize)]
pub struct Cadastro {
    pub gabinete: String,
    /// Hash do texto lido: a gravação só acontece se o arquivo ainda estiver assim.
    pub versao: String,
    pub detalhes: Vec<DetalheCadastro>,
    pub tipos: Vec<TipoCadastro>,
    pub abreviacoes: Vec<AbreviacaoCadastro>,
    /// Abreviações dos modelos, para incluir com um clique.
    pub sugeridas: Vec<AbreviacaoCadastro>,
    /// Documentos por detalhe e valor (detalhe → valor → quantidade).
    pub uso: BTreeMap<String, BTreeMap<String, i64>>,
    /// Quantas cópias anteriores há para desfazer.
    pub copias_anteriores: usize,
}

/// O que a tela envia para gravar.
#[derive(Debug, Clone, Deserialize)]
pub struct CadastroEditado {
    pub detalhes: Vec<DetalheCadastro>,
    pub tipos: Vec<TipoCadastro>,
    #[serde(default)]
    pub abreviacoes: Vec<AbreviacaoCadastro>,
}

type Lido = (String, Vec<DetalheCadastro>, Vec<TipoCadastro>, Vec<AbreviacaoCadastro>);

pub fn versao_do_texto(texto: &str) -> String {
    let h = Sha256::digest(texto.as_bytes());
    h.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn ler_arquivo(raiz: &Path) -> Result<String, String> {
    let arquivo = raiz.join(ARQUIVO_ESQUEMA);
    std::fs::read_to_string(&arquivo).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "Esta pasta não tem esquema.".to_string(),
        _ => format!("Não foi possível ler {ARQUIVO_ESQUEMA}: {e}"),
    })
}

/// Detalhes e tipos de arquivo do texto do esquema, como a tela os mostra.
pub fn ler(texto: &str) -> Result<Lido, String> {
    let compilado = EsquemaCompilado::de_texto(texto)?;
    let e: &Esquema = &compilado.esquema;
    let nome_detalhe = |c: &str| {
        e.detalhes.iter().find(|f| f.codigo == c).map(|f| f.nome.clone()).unwrap_or(c.to_string())
    };
    let detalhes = e
        .detalhes
        .iter()
        .map(|f| DetalheCadastro {
            codigo: f.codigo.clone(),
            nome: f.nome.clone(),
            tipo: f.tipo,
            valores: f.valores.clone(),
            multipla: f.multipla,
            novos_valores: f.novos_valores,
            manter_ordem: f.manter_ordem,
            descricao: f.descricao.clone(),
        })
        .collect();
    let tipos = e
        .tipos
        .iter()
        .map(|t| {
            let mut destinos: Vec<DestinoCadastro> = t
                .pasta
                .iter()
                .map(|p| DestinoCadastro { pasta: p.clone(), condicao: String::new() })
                .collect();
            destinos.extend(t.destino.iter().map(|d| DestinoCadastro {
                pasta: d.pasta.clone(),
                condicao: d
                    .quando
                    .iter()
                    .map(|(f, v)| format!("{} = {v}", nome_detalhe(f)))
                    .collect::<Vec<_>>()
                    .join(" e "),
            }));
            TipoCadastro {
                codigo: t.codigo.clone(),
                nome: t.nome.clone(),
                descricao: t.descricao.clone(),
                destinos,
                data_que_vale: t.data_que_vale.clone().unwrap_or_default(),
                periodicidade: t.periodicidade.map(|p| p.codigo().to_string()).unwrap_or_default(),
                validade: t.validade.clone(),
            }
        })
        .collect();
    let abreviacoes = e
        .abreviacoes
        .iter()
        .map(|(sigla, significado)| AbreviacaoCadastro { sigla: sigla.clone(), significado: significado.clone() })
        .collect();
    Ok((e.gabinete.nome.clone(), detalhes, tipos, abreviacoes))
}

/// Lê o cadastro da pasta do gabinete (sem a contagem de uso, que vem do catálogo).
pub fn ler_da_pasta(raiz: &Path, copias: &Path) -> Result<Cadastro, String> {
    let texto = ler_arquivo(raiz)?;
    let (gabinete, detalhes, tipos, abreviacoes) = ler(&texto)?;
    Ok(Cadastro {
        gabinete,
        versao: versao_do_texto(&texto),
        detalhes,
        tipos,
        abreviacoes,
        sugeridas: abreviacoes_sugeridas(),
        uso: BTreeMap::new(),
        copias_anteriores: copias_da_pasta(raiz, copias).len(),
    })
}

// ------------------------------------------------------------------------------------------
// Aplicar as alterações ao texto
// ------------------------------------------------------------------------------------------

/// Aplica o cadastro editado ao texto do esquema. Devolve o texto novo e a lista de mudanças
/// (vazia se nada mudou). O texto novo já foi validado.
pub fn aplicar(texto: &str, novo: &CadastroEditado) -> Result<(String, Vec<String>), String> {
    let (_, detalhes_antes, tipos_antes, abreviacoes_antes) = ler(texto)?;
    let atualizado = crate::nomes_antigos::atualizar(texto)?;
    let mut doc: DocumentMut =
        atualizado.parse().map_err(|e| format!("Erro no arquivo de esquema: {e}"))?;
    let mut mudancas: Vec<String> = Vec::new();
    let mut erros: Vec<String> = Vec::new();

    conferir_detalhes(&novo.detalhes, &mut erros);
    conferir_tipos(&novo.tipos, &mut erros);
    conferir_abreviacoes(&novo.abreviacoes, &mut erros);
    if !erros.is_empty() {
        return Err(format!("Corrija antes de salvar:\n- {}", erros.join("\n- ")));
    }

    // ---- Detalhes ----
    for antes in &detalhes_antes {
        if !novo.detalhes.iter().any(|f| f.codigo == antes.codigo) {
            remover_tabela(&mut doc, "detalhe", &antes.codigo);
            mudancas.push(format!("Detalhe excluído: {}", antes.nome));
        }
    }
    for f in &novo.detalhes {
        match detalhes_antes.iter().find(|a| a.codigo == f.codigo) {
            None => {
                adicionar_tabela(&mut doc, "detalhe", tabela_detalhe(f));
                mudancas.push(format!("Detalhe novo: {}", f.nome));
            }
            Some(antes) if antes != f => {
                if antes.tipo != f.tipo {
                    return Err(format!(
                        "Detalhe {}: o tipo de um detalhe existente não pode ser trocado aqui",
                        antes.nome
                    ));
                }
                let t = tabela_mut(&mut doc, "detalhe", &f.codigo)?;
                let rotulo = &antes.nome;
                if antes.nome != f.nome {
                    definir(t, "nome", Some(f.nome.as_str().into()));
                    mudancas.push(format!("Detalhe {rotulo}: nome → \"{}\"", f.nome));
                }
                if antes.descricao != f.descricao {
                    definir(t, "descricao", texto_opcional(&f.descricao));
                    mudancas.push(format!("Detalhe {rotulo}: descrição alterada"));
                }
                if antes.valores != f.valores {
                    let lista = (!f.valores.is_empty()).then(|| lista_formatada(&f.valores));
                    definir(t, "valores", lista);
                    mudancas.push(format!(
                        "Detalhe {rotulo}: {}",
                        descrever_valores(&antes.valores, &f.valores)
                    ));
                }
                if antes.multipla != f.multipla {
                    definir(t, "multipla", f.multipla.then(|| true.into()));
                    mudancas.push(format!(
                        "Detalhe {rotulo}: {}",
                        if f.multipla { "aceita vários valores" } else { "aceita um só valor" }
                    ));
                }
                if antes.novos_valores != f.novos_valores {
                    definir(t, "novos_valores", f.novos_valores.then(|| true.into()));
                    mudancas.push(format!(
                        "Detalhe {rotulo}: {}",
                        if f.novos_valores {
                            "aceita valores fora da lista"
                        } else {
                            "só aceita valores da lista"
                        }
                    ));
                }
                if antes.manter_ordem != f.manter_ordem {
                    definir(t, "manter_ordem", f.manter_ordem.then(|| true.into()));
                    mudancas.push(format!(
                        "Detalhe {rotulo}: {}",
                        if f.manter_ordem {
                            "valores na ordem da lista"
                        } else {
                            "valores em ordem alfabética"
                        }
                    ));
                }
            }
            Some(_) => {}
        }
    }

    // ---- Tipos de arquivo ----
    for antes in &tipos_antes {
        if !novo.tipos.iter().any(|t| t.codigo == antes.codigo) {
            remover_tabela(&mut doc, "tipo_arquivo", &antes.codigo);
            mudancas.push(format!("Tipo de arquivo excluído: {} ({})", antes.codigo, antes.nome));
        }
    }
    for t in &novo.tipos {
        match tipos_antes.iter().find(|a| a.codigo == t.codigo) {
            None => {
                adicionar_tabela(&mut doc, "tipo_arquivo", tabela_tipo(t));
                mudancas.push(format!("Tipo de arquivo novo: {} ({})", t.codigo, t.nome));
            }
            Some(antes) if antes != t => {
                let tabela = tabela_mut(&mut doc, "tipo_arquivo", &t.codigo)?;
                let rotulo = &t.codigo;
                if antes.nome != t.nome {
                    definir(tabela, "nome", Some(t.nome.as_str().into()));
                    mudancas.push(format!("Tipo {rotulo}: nome → \"{}\"", t.nome));
                }
                if antes.descricao != t.descricao {
                    definir(tabela, "descricao", texto_opcional(&t.descricao));
                    mudancas.push(format!("Tipo {rotulo}: descrição alterada"));
                }
                if antes.data_que_vale != t.data_que_vale {
                    definir(tabela, "data_que_vale", texto_opcional(&t.data_que_vale));
                    mudancas.push(format!(
                        "Tipo {rotulo}: data que vale → {}",
                        if t.data_que_vale.is_empty() { "padrão" } else { &t.data_que_vale }
                    ));
                }
                if antes.periodicidade != t.periodicidade {
                    definir(tabela, "periodicidade", texto_opcional(&t.periodicidade));
                    mudancas.push(format!(
                        "Tipo {rotulo}: periodicidade → {}",
                        if t.periodicidade.is_empty() { "não definida" } else { &t.periodicidade }
                    ));
                }
                if antes.validade != t.validade {
                    // A chave existe nos modelos (vazia = em aberto); mantém-se presente.
                    definir(tabela, "validade", Some(t.validade.as_str().into()));
                    mudancas.push(format!(
                        "Tipo {rotulo}: validade → {}",
                        if t.validade.is_empty() { "em aberto" } else { &t.validade }
                    ));
                }
                if antes.destinos.len() != t.destinos.len() {
                    return Err(format!(
                        "Tipo {rotulo}: a quantidade de pastas de destino não pode mudar aqui"
                    ));
                }
                for (i, (a, d)) in antes.destinos.iter().zip(&t.destinos).enumerate() {
                    if a.pasta != d.pasta {
                        definir_pasta_destino(tabela, i, &d.pasta)?;
                        mudancas.push(format!(
                            "Tipo {rotulo}: pasta de destino \"{}\" → \"{}\"",
                            a.pasta, d.pasta
                        ));
                    }
                }
            }
            Some(_) => {}
        }
    }

    // ---- Abreviações ----
    let mut nova_lista: Vec<AbreviacaoCadastro> = novo
        .abreviacoes
        .iter()
        .map(|a| AbreviacaoCadastro { sigla: a.sigla.trim().into(), significado: a.significado.trim().into() })
        .collect();
    nova_lista.sort_by(|a, b| a.sigla.cmp(&b.sigla));
    if nova_lista != abreviacoes_antes {
        for a in &abreviacoes_antes {
            match nova_lista.iter().find(|n| n.sigla == a.sigla) {
                None => mudancas.push(format!("Abreviação excluída: {}", a.sigla)),
                Some(n) if n.significado != a.significado => {
                    mudancas.push(format!("Abreviação {}: \"{}\" → \"{}\"", a.sigla, a.significado, n.significado))
                }
                Some(_) => {}
            }
        }
        for n in &nova_lista {
            if !abreviacoes_antes.iter().any(|a| a.sigla == n.sigla) {
                mudancas.push(format!("Abreviação nova: {} = {}", n.sigla, n.significado));
            }
        }
        let existe = doc.get("abreviacoes").is_some_and(Item::is_table);
        if !existe {
            let mut t = Table::new();
            t.decor_mut().set_prefix(
                "\n# ---------- Abreviações da busca ----------\n\
                 # Digitar um lado também procura o outro: \"LC 214\" acha \"Lei Complementar 214\".\n",
            );
            doc.insert("abreviacoes", Item::Table(t));
        }
        let t = doc["abreviacoes"].as_table_mut().expect("tabela de abreviações");
        t.clear();
        for n in &nova_lista {
            t.insert(&n.sigla, toml_edit::value(n.significado.as_str()));
        }
    }

    // Mantém as quebras de linha do arquivo (o Bloco de Notas do Windows usa CRLF).
    let mut novo_texto = doc.to_string().replace("\r\n", "\n");
    if texto.contains("\r\n") {
        novo_texto = novo_texto.replace('\n', "\r\n");
    }
    if mudancas.is_empty() {
        novo_texto = texto.to_string();
    } else {
        if atualizado != texto {
            mudancas.push("Arquivo de esquema: nomes das chaves atualizados (ex.: faceta → detalhe)".into());
        }
        EsquemaCompilado::de_texto(&novo_texto)
            .map_err(|e| format!("As alterações deixariam o esquema com erro.\n{e}"))?;
    }
    Ok((novo_texto, mudancas))
}

fn conferir_detalhes(detalhes: &[DetalheCadastro], erros: &mut Vec<String>) {
    let mut vistos: Vec<&str> = Vec::new();
    for f in detalhes {
        let codigo_ok = !f.codigo.is_empty()
            && f.codigo.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && f.codigo.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !codigo_ok {
            erros.push(format!(
                "Código de detalhe inválido \"{}\": use letras minúsculas sem acento, números e _",
                f.codigo
            ));
        }
        if vistos.contains(&f.codigo.as_str()) {
            erros.push(format!("Detalhe repetido: {}", f.codigo));
        }
        vistos.push(&f.codigo);
        if f.nome.trim().is_empty() {
            erros.push(format!("O detalhe {} está sem nome", f.codigo));
        }
        let mut valores: Vec<String> = Vec::new();
        for v in &f.valores {
            if v.trim().is_empty() {
                erros.push(format!("Detalhe {}: há um valor em branco", f.nome));
            } else if v.trim() != v {
                erros.push(format!("Detalhe {}: o valor \"{v}\" tem espaços nas pontas", f.nome));
            } else if valores.contains(&normalizar(v)) {
                erros.push(format!("Detalhe {}: valor repetido \"{v}\"", f.nome));
            }
            valores.push(normalizar(v));
        }
    }
}

fn conferir_tipos(tipos: &[TipoCadastro], erros: &mut Vec<String>) {
    let mut vistos: Vec<&str> = Vec::new();
    for t in tipos {
        // Sem "_": é o separador das partes do nome do arquivo.
        let codigo_ok = !t.codigo.is_empty()
            && t.codigo.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
            && !t.codigo.starts_with('-');
        if !codigo_ok {
            erros.push(format!(
                "Código de tipo inválido \"{}\": use letras maiúsculas sem acento, números e -",
                t.codigo
            ));
        }
        if vistos.contains(&t.codigo.as_str()) {
            erros.push(format!("Tipo de arquivo repetido: {}", t.codigo));
        }
        vistos.push(&t.codigo);
        if t.nome.trim().is_empty() {
            erros.push(format!("O tipo {} está sem nome", t.codigo));
        }
        if t.destinos.is_empty() || t.destinos.iter().any(|d| d.pasta.trim().is_empty()) {
            erros.push(format!("O tipo {} está sem pasta de destino", t.codigo));
        }
        for d in &t.destinos {
            if d.pasta.contains('/') {
                erros.push(format!(
                    "Tipo {}: use \\ (barra invertida) na pasta \"{}\"",
                    t.codigo, d.pasta
                ));
            }
        }
    }
}

fn conferir_abreviacoes(lista: &[AbreviacaoCadastro], erros: &mut Vec<String>) {
    let mut vistas: Vec<String> = Vec::new();
    for a in lista {
        let sigla = a.sigla.trim();
        if !sigla.chars().any(char::is_alphanumeric) {
            erros.push(format!("Abreviação sem sigla (significado \"{}\")", a.significado));
            continue;
        }
        if !a.significado.chars().any(char::is_alphanumeric) {
            erros.push(format!("A abreviação {sigla} está sem significado"));
        }
        let chave = normalizar(sigla);
        if vistas.contains(&chave) {
            erros.push(format!("Abreviação repetida: {sigla}"));
        }
        vistas.push(chave);
    }
}

fn descrever_valores(antes: &[String], depois: &[String]) -> String {
    let incluidos: Vec<&str> =
        depois.iter().filter(|v| !antes.contains(v)).map(String::as_str).collect();
    let excluidos: Vec<&str> =
        antes.iter().filter(|v| !depois.contains(v)).map(String::as_str).collect();
    let mut partes = Vec::new();
    if !incluidos.is_empty() {
        partes.push(format!("valores incluídos: {}", incluidos.join(", ")));
    }
    if !excluidos.is_empty() {
        partes.push(format!("valores excluídos: {}", excluidos.join(", ")));
    }
    if partes.is_empty() {
        partes.push("ordem dos valores alterada".into());
    }
    partes.join("; ")
}

fn texto_opcional(s: &str) -> Option<Value> {
    (!s.is_empty()).then(|| s.into())
}

/// Lista de valores: numa linha só se for curta; senão, um valor por linha.
fn lista_formatada(valores: &[String]) -> Value {
    let mut arr: Array = valores.iter().map(String::as_str).collect();
    let tamanho: usize = valores.iter().map(|v| v.chars().count() + 4).sum();
    if tamanho > 70 {
        for v in arr.iter_mut() {
            v.decor_mut().set_prefix("\n  ");
        }
        arr.set_trailing_comma(true);
        arr.set_trailing("\n");
    }
    Value::Array(arr)
}

/// Troca o valor de uma chave mantendo o comentário ao lado; `None` remove a chave.
fn definir(t: &mut Table, chave: &str, novo: Option<Value>) {
    match novo {
        None => {
            t.remove(chave);
        }
        Some(mut novo) => match t.get_mut(chave).and_then(Item::as_value_mut) {
            Some(atual) => {
                let decor = atual.decor().clone();
                *novo.decor_mut() = decor;
                *atual = novo;
            }
            None => {
                t.insert(chave, Item::Value(novo));
            }
        },
    }
}

/// O i-ésimo destino, na ordem da tela: primeiro o atalho `pasta`, depois cada `[[destino]]`.
fn definir_pasta_destino(t: &mut Table, i: usize, pasta: &str) -> Result<(), String> {
    let tem_atalho = t.contains_key("pasta");
    if tem_atalho && i == 0 {
        definir(t, "pasta", Some(pasta.into()));
        return Ok(());
    }
    let indice = if tem_atalho { i - 1 } else { i };
    let destino = t
        .get_mut("destino")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|a| a.get_mut(indice))
        .ok_or("Destino não encontrado no arquivo de esquema")?;
    definir(destino, "pasta", Some(pasta.into()));
    Ok(())
}

fn tabelas_mut<'a>(doc: &'a mut DocumentMut, nome: &str) -> Option<&'a mut ArrayOfTables> {
    doc.get_mut(nome).and_then(Item::as_array_of_tables_mut)
}

fn codigo_da_tabela(t: &Table) -> Option<&str> {
    t.get("codigo").and_then(Item::as_str)
}

fn tabela_mut<'a>(doc: &'a mut DocumentMut, nome: &str, codigo: &str) -> Result<&'a mut Table, String> {
    tabelas_mut(doc, nome)
        .and_then(|a| a.iter_mut().find(|t| codigo_da_tabela(t).is_some_and(|c| c == codigo)))
        .ok_or_else(|| format!("{codigo} não encontrado no arquivo de esquema"))
}

fn remover_tabela(doc: &mut DocumentMut, nome: &str, codigo: &str) {
    if let Some(a) = tabelas_mut(doc, nome) {
        let indice = a.iter().position(|t| codigo_da_tabela(t).is_some_and(|c| c == codigo));
        if let Some(i) = indice {
            a.remove(i);
        }
    }
}

/// Acrescenta a tabela logo depois da última do mesmo tipo (e não no fim do arquivo).
fn adicionar_tabela(doc: &mut DocumentMut, nome: &str, mut t: Table) {
    match tabelas_mut(doc, nome) {
        Some(a) => {
            let ultima = a.iter().filter_map(Table::position).max();
            t.set_position(ultima);
            a.push(t);
        }
        None => {
            let mut a = ArrayOfTables::new();
            a.push(t);
            doc.insert(nome, Item::ArrayOfTables(a));
        }
    }
}

fn tabela_detalhe(f: &DetalheCadastro) -> Table {
    let mut t = Table::new();
    t.insert("codigo", f.codigo.as_str().into());
    t.insert("nome", f.nome.as_str().into());
    let tipo = serde_json::to_value(f.tipo).ok().and_then(|v| v.as_str().map(String::from));
    t.insert("tipo", tipo.unwrap_or_default().into());
    if !f.valores.is_empty() {
        t.insert("valores", Item::Value(lista_formatada(&f.valores)));
    }
    if f.multipla {
        t.insert("multipla", true.into());
    }
    if f.novos_valores {
        t.insert("novos_valores", true.into());
    }
    if f.manter_ordem {
        t.insert("manter_ordem", true.into());
    }
    if !f.descricao.is_empty() {
        t.insert("descricao", f.descricao.as_str().into());
    }
    t
}

fn tabela_tipo(tp: &TipoCadastro) -> Table {
    let mut t = Table::new();
    t.insert("codigo", tp.codigo.as_str().into());
    t.insert("nome", tp.nome.as_str().into());
    if !tp.descricao.is_empty() {
        t.insert("descricao", tp.descricao.as_str().into());
    }
    // Um tipo novo tem uma só pasta (sem condições).
    if let Some(d) = tp.destinos.first() {
        t.insert("pasta", d.pasta.as_str().into());
    }
    if !tp.data_que_vale.is_empty() {
        t.insert("data_que_vale", tp.data_que_vale.as_str().into());
    }
    if !tp.periodicidade.is_empty() {
        t.insert("periodicidade", tp.periodicidade.as_str().into());
    }
    t.insert("validade", tp.validade.as_str().into());
    t
}

// ------------------------------------------------------------------------------------------
// Gravar, com cópia do anterior, e desfazer
// ------------------------------------------------------------------------------------------

/// Começo do nome das cópias de um gabinete (a pasta raiz vira um código curto).
fn prefixo_copias(raiz: &Path) -> String {
    let h = Sha256::digest(raiz.to_string_lossy().as_bytes());
    h.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

fn agora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Cópias anteriores do esquema da pasta que podem ser restauradas, da mais nova à mais antiga.
fn copias_da_pasta(raiz: &Path, copias: &Path) -> Vec<PathBuf> {
    let prefixo = format!("{}-", prefixo_copias(raiz));
    let mut lista: Vec<PathBuf> = std::fs::read_dir(copias)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let nome = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            nome.starts_with(&prefixo)
                && nome.ends_with(".toml")
                && !nome.ends_with(SUFIXO_ANTES_DE_DESFAZER)
        })
        .collect();
    lista.sort();
    lista.reverse();
    lista
}

pub fn guardar_copia(raiz: &Path, copias: &Path, texto: &str, sufixo: &str) -> Result<(), String> {
    std::fs::create_dir_all(copias)
        .map_err(|e| format!("Não foi possível criar a pasta de cópias: {e}"))?;
    let arquivo = copias.join(format!("{}-{:015}{sufixo}", prefixo_copias(raiz), agora()));
    std::fs::write(&arquivo, texto)
        .map_err(|e| format!("Não foi possível guardar a cópia do esquema: {e}"))
}

/// Grava o cadastro editado. Com `so_previa`, só devolve a lista de mudanças, sem gravar.
pub fn salvar(
    raiz: &Path,
    copias: &Path,
    versao: &str,
    novo: &CadastroEditado,
    so_previa: bool,
) -> Result<Vec<String>, String> {
    let texto = ler_arquivo(raiz)?;
    if versao_do_texto(&texto) != versao {
        return Err("O arquivo de esquema foi alterado fora desta tela desde que ela foi aberta. \
                    Feche e abra o cadastro de novo para ver a versão atual."
            .into());
    }
    let (novo_texto, mudancas) = aplicar(&texto, novo)?;
    if so_previa || mudancas.is_empty() {
        return Ok(mudancas);
    }
    guardar_copia(raiz, copias, &texto, ".toml")?;
    std::fs::write(raiz.join(ARQUIVO_ESQUEMA), novo_texto)
        .map_err(|e| format!("Não foi possível gravar {ARQUIVO_ESQUEMA}: {e}"))?;
    Ok(mudancas)
}

/// Escreve no esquema a pasta da caixa de entrada, guardando a versão anterior para desfazer.
pub fn salvar_caixa_entrada(raiz: &Path, copias: &Path, pasta: &str) -> Result<(), String> {
    crate::esquema::conferir_pasta_entrada(pasta)?;
    let texto = ler_arquivo(raiz)?;
    let novo = com_caixa_entrada(&texto, pasta)?;
    if novo == texto {
        return Ok(());
    }
    guardar_copia(raiz, copias, &texto, ".toml")?;
    std::fs::write(raiz.join(ARQUIVO_ESQUEMA), novo)
        .map_err(|e| format!("Não foi possível gravar {ARQUIVO_ESQUEMA}: {e}"))
}

fn com_caixa_entrada(texto: &str, pasta: &str) -> Result<String, String> {
    let atualizado = crate::nomes_antigos::atualizar(texto)?;
    let mut doc: DocumentMut =
        atualizado.parse().map_err(|e| format!("Erro no arquivo de esquema: {e}"))?;
    match doc.get_mut("caixa_entrada").and_then(Item::as_table_mut) {
        Some(t) => definir(t, "pasta", Some(pasta.into())),
        None => {
            let mut t = Table::new();
            t.insert("pasta", toml_edit::value(pasta));
            t.decor_mut().set_prefix("\n# Caixa de entrada: onde chegam os arquivos ainda não arquivados.\n");
            doc.insert("caixa_entrada", Item::Table(t));
        }
    }
    let novo = doc.to_string();
    EsquemaCompilado::de_texto(&novo)?;
    Ok(novo)
}

/// Modelos em que a versão nova trocou as pastas de destino e incluiu tipos.
const MODELOS_COM_PASTAS_NOVAS: &[&str] = &["biblioteca"];

/// O modelo que vem com o app é mais novo que este esquema? Devolve o texto atualizado e o que
/// muda: a pasta de cada tipo do modelo e os tipos que faltam. O resto fica como está.
pub fn atualizacao_do_modelo(texto: &str) -> Result<Option<(String, Vec<String>)>, String> {
    let atual = EsquemaCompilado::de_texto(texto)?.esquema;
    let Some((_, _, modelo)) = MODELOS.iter().find(|(c, _, _)| *c == atual.gabinete.codigo) else {
        return Ok(None);
    };
    let versao = EsquemaCompilado::de_texto(modelo)?.esquema.gabinete.versao_esquema;
    if atual.gabinete.versao_esquema >= versao {
        return Ok(None);
    }
    // Só nos modelos cujas pastas mudaram: nos outros, uma pasta diferente é escolha do dono.
    let pastas_novas = MODELOS_COM_PASTAS_NOVAS.contains(&atual.gabinete.codigo.as_str());
    let (_, detalhes, tipos_modelo, _) = ler(modelo)?;
    let (_, _, tipos, _) = ler(texto)?;
    let mostrar = |pasta: &str| {
        let mut p = pasta.trim_end_matches(r"\**").to_string();
        for d in &detalhes {
            p = p
                .replace(&format!("[{{{}}}]", d.codigo), &format!("({}, se a pasta existir)", d.nome))
                .replace(&format!("{{{}}}", d.codigo), &format!("({})", d.nome));
        }
        p
    };
    let atualizado = crate::nomes_antigos::atualizar(texto)?;
    let mut doc: DocumentMut =
        atualizado.parse().map_err(|e| format!("Erro no arquivo de esquema: {e}"))?;
    let mut mudancas = Vec::new();
    for t in &tipos_modelo {
        if let (Some(x), false) = (tipos.iter().find(|x| x.codigo == t.codigo), t.periodicidade.is_empty()) {
            if x.periodicidade.is_empty() {
                let tabela = tabela_mut(&mut doc, "tipo_arquivo", &t.codigo)?;
                definir(tabela, "periodicidade", Some(t.periodicidade.as_str().into()));
                mudancas.push(format!("{}: tipo {} (a data do nome segue isso)", x.nome, t.periodicidade));
            }
        }
        if !pastas_novas {
            continue;
        }
        // Os tipos com várias pastas dependem de condições: não se atualizam por aqui.
        let [novo] = t.destinos.as_slice() else { continue };
        match tipos.iter().find(|x| x.codigo == t.codigo) {
            Some(x) => {
                let [antes] = x.destinos.as_slice() else { continue };
                if antes.pasta != novo.pasta {
                    definir_pasta_destino(tabela_mut(&mut doc, "tipo_arquivo", &t.codigo)?, 0, &novo.pasta)?;
                    mudancas.push(format!("{}: {} → {}", x.nome, mostrar(&antes.pasta), mostrar(&novo.pasta)));
                }
            }
            None => {
                adicionar_tabela(&mut doc, "tipo_arquivo", tabela_tipo(t));
                mudancas.push(format!("{} (tipo novo): {}", t.nome, mostrar(&novo.pasta)));
            }
        }
    }
    let modelo = EsquemaCompilado::de_texto(modelo)?.esquema;
    if let (Some(g), Some(id)) = (&atual.gaveta, modelo.gaveta.as_ref().and_then(|g| g.identificador)) {
        if g.identificador.is_none() {
            let codigo = serde_json::to_value(id).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            if let Some(t) = doc.get_mut("gaveta").and_then(Item::as_table_mut) {
                definir(t, "identificador", Some(codigo.as_str().into()));
                mudancas.push(format!("{}: reconhecido pelo {} no texto do documento", g.nome, codigo.to_uppercase()));
            }
        }
    }
    let pastas = modelo.modelo_pastas.pastas;
    if !pastas_novas {
        // As pastas do dono ficam como estão.
    } else if let Some(t) = doc.get_mut("modelo_pastas").and_then(Item::as_table_mut) {
        definir(t, "pastas", Some(lista_formatada(&pastas)));
    }
    if let Some(t) = doc.get_mut("gabinete").and_then(Item::as_table_mut) {
        definir(t, "versao_esquema", Some(i64::from(versao).into()));
    }
    let novo = doc.to_string();
    EsquemaCompilado::de_texto(&novo)?;
    Ok(Some((novo, mudancas)))
}

/// Grava a atualização, guardando a versão anterior. `confirmadas` são as mudanças que a pessoa
/// viu; se o arquivo mudou desde então, nada é gravado.
pub fn atualizar_pelo_modelo(raiz: &Path, copias: &Path, confirmadas: &[String]) -> Result<(), String> {
    let texto = ler_arquivo(raiz)?;
    match atualizacao_do_modelo(&texto)? {
        Some((novo, mudancas)) if mudancas == confirmadas => {
            guardar_copia(raiz, copias, &texto, ".toml")?;
            std::fs::write(raiz.join(ARQUIVO_ESQUEMA), novo)
                .map_err(|e| format!("Não foi possível gravar {ARQUIVO_ESQUEMA}: {e}"))
        }
        _ => Err("O esquema mudou depois da confirmação. Confira de novo.".into()),
    }
}

/// Volta o esquema para a cópia anterior mais recente. O texto atual também é guardado.
pub fn desfazer(raiz: &Path, copias: &Path) -> Result<(), String> {
    let Some(copia) = copias_da_pasta(raiz, copias).into_iter().next() else {
        return Err("Não há alteração anterior para desfazer.".into());
    };
    let anterior = std::fs::read_to_string(&copia)
        .map_err(|e| format!("Não foi possível ler a cópia anterior: {e}"))?;
    EsquemaCompilado::de_texto(&anterior)?;
    let atual = ler_arquivo(raiz)?;
    guardar_copia(raiz, copias, &atual, SUFIXO_ANTES_DE_DESFAZER)?;
    std::fs::write(raiz.join(ARQUIVO_ESQUEMA), anterior)
        .map_err(|e| format!("Não foi possível gravar {ARQUIVO_ESQUEMA}: {e}"))?;
    // Marca a cópia como usada, para o próximo "desfazer" ir uma alteração mais para trás.
    let mut usada = copia.clone().into_os_string();
    usada.push(SUFIXO_RESTAURADA);
    std::fs::rename(&copia, usada).map_err(|e| format!("Não foi possível marcar a cópia: {e}"))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os modelos com quebras de linha "\n" (no Windows o Git pode trazê-los com CRLF).
    fn lf(texto: &str) -> String {
        texto.replace("\r\n", "\n")
    }

    fn editado(texto: &str) -> CadastroEditado {
        let texto = &texto.replace("\r\n", "\n");
        let (_, detalhes, tipos, abreviacoes) = ler(texto).unwrap();
        CadastroEditado { detalhes, tipos, abreviacoes }
    }

    #[test]
    fn atualiza_a_biblioteca_pelo_modelo() {
        let v1 = lf(include_str!("../testes/biblioteca_v1.toml")) + "\n[caixa_entrada]\npasta = \"Entrada\"\n";
        let (novo, mudancas) = atualizacao_do_modelo(&v1).unwrap().unwrap();
        assert_eq!(mudancas.len(), 9);
        assert!(mudancas.contains(&r"Manual/Guia: Manuais e guias → (Tema)\Guias".to_string()), "{mudancas:?}");
        assert_eq!(mudancas[0], r"Norma: Normas → (Tema)\Legislação\(Espécie normativa, se a pasta existir)");
        assert!(novo.contains("# sem lista inicial") || novo.contains("sem lista inicial"), "comentários ficam");
        let e = EsquemaCompilado::de_texto(&novo).unwrap();
        assert_eq!(e.esquema.caixa_entrada.as_ref().unwrap().pasta, "Entrada");
        let c = e.classificar(&Path::new("Holding").join("Cursos e Eventos").join("CRC - Aula.pdf"));
        assert!(c.valores.contains(&("tipo_arquivo".into(), "CURSO".into())), "{c:?}");
        assert!(atualizacao_do_modelo(&novo).unwrap().is_none(), "só uma vez");
        assert!(atualizacao_do_modelo(MODELOS[0].2).unwrap().is_none());

        // Clientes PJ: só a periodicidade e o identificador; as pastas do dono não mudam.
        let pj = lf(include_str!("../testes/clientes_pj_nomes_antigos.toml")).replace(r"20_FISCAL\{AAAA}'", r"21_FISCAL\{AAAA}'");
        let (novo_pj, m) = atualizacao_do_modelo(&pj).unwrap().unwrap();
        assert_eq!(m.len(), 5, "{m:?}");
        assert_eq!(m[4], "Cliente: reconhecido pelo CNPJ no texto do documento");
        assert!(novo_pj.contains(r"21_FISCAL\{AAAA}'"));
        assert_eq!(EsquemaCompilado::de_texto(&novo_pj).unwrap().formato_da_data("DEFIS").unwrap().1, "AAAA");
        assert!(atualizacao_do_modelo(&novo_pj).unwrap().is_none());

        let raiz = tempfile::tempdir().unwrap();
        let copias = tempfile::tempdir().unwrap();
        let arquivo = raiz.path().join(ARQUIVO_ESQUEMA);
        std::fs::write(&arquivo, &v1).unwrap();
        assert!(atualizar_pelo_modelo(raiz.path(), copias.path(), &[]).is_err());
        assert_eq!(std::fs::read_to_string(&arquivo).unwrap(), v1);
        atualizar_pelo_modelo(raiz.path(), copias.path(), &mudancas).unwrap();
        assert_eq!(std::fs::read_to_string(&arquivo).unwrap(), novo);
        desfazer(raiz.path(), copias.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&arquivo).unwrap(), v1);
    }

    #[test]
    fn edita_abreviacoes() {
        let texto = &lf(MODELOS[1].2);
        let mut e = editado(texto);
        assert!(e.abreviacoes.iter().any(|a| a.sigla == "LC" && a.significado == "Lei Complementar"));
        e.abreviacoes.retain(|a| a.sigla != "PL");
        e.abreviacoes.iter_mut().find(|a| a.sigla == "RFB").unwrap().significado = "Receita Federal do Brasil".into();
        e.abreviacoes.push(AbreviacaoCadastro { sigla: " DCTFWeb ".into(), significado: "Declaração de Débitos e Créditos".into() });
        let (novo, mudancas) = aplicar(texto, &e).unwrap();
        assert_eq!(mudancas.len(), 3, "{mudancas:?}");
        assert!(mudancas.contains(&"Abreviação nova: DCTFWeb = Declaração de Débitos e Créditos".to_string()));
        assert!(novo.contains("DCTFWeb = \"Declaração de Débitos e Créditos\""));
        assert!(novo.contains("\"IBS/CBS\" = "), "sigla com / fica entre aspas");
        assert!(!novo.contains("PL = "));
        // O comentário antes da seção continua lá.
        assert!(novo.contains("# ---------- Abreviações da busca ----------"));
        let c = EsquemaCompilado::de_texto(&novo).unwrap();
        assert_eq!(c.esquema.abreviacoes["RFB"], "Receita Federal do Brasil");

        // Repetida (sem diferença de maiúsculas) ou vazia: não grava.
        e.abreviacoes.push(AbreviacaoCadastro { sigla: "lc".into(), significado: "x".into() });
        assert!(aplicar(texto, &e).unwrap_err().contains("repetida"));

        // Esquema sem a seção: ela é criada no fim.
        let sem = texto[..texto.find("\n# ---------- Abreviações").unwrap()].to_string() + "\n";
        let mut e = editado(&sem);
        assert!(e.abreviacoes.is_empty());
        e.abreviacoes.push(AbreviacaoCadastro { sigla: "CND".into(), significado: "Certidão Negativa".into() });
        let (novo, _) = aplicar(&sem, &e).unwrap();
        assert!(novo.trim_end().ends_with("[abreviacoes]\nCND = \"Certidão Negativa\""), "{novo}");
    }

    #[test]
    fn marca_manter_ordem() {
        let texto = &lf(MODELOS[1].2);
        let mut e = editado(texto);
        let f = e.detalhes.iter_mut().find(|f| f.codigo == "situacao").unwrap();
        assert!(!f.manter_ordem);
        f.manter_ordem = true;
        let (novo, mudancas) = aplicar(texto, &e).unwrap();
        assert_eq!(mudancas, ["Detalhe Situação: valores na ordem da lista"]);
        let c = EsquemaCompilado::de_texto(&novo).unwrap();
        assert!(c.esquema.detalhes.iter().find(|f| f.codigo == "situacao").unwrap().manter_ordem);
        // Desmarcar tira a chave do arquivo.
        let mut e = editado(&novo);
        e.detalhes.iter_mut().find(|f| f.codigo == "situacao").unwrap().manter_ordem = false;
        let (de_volta, _) = aplicar(&novo, &e).unwrap();
        assert_eq!(&de_volta, texto);
    }

    #[test]
    fn sem_mudanca_o_texto_fica_igual() {
        for (_, _, texto) in MODELOS {
            let (novo, mudancas) = aplicar(texto, &editado(texto)).unwrap();
            assert!(mudancas.is_empty());
            assert_eq!(&novo, texto);
        }
    }

    #[test]
    fn mantem_quebras_de_linha_do_windows() {
        let texto = MODELOS[1].2.replace("\r\n", "\n").replace('\n', "\r\n");
        let mut e = editado(&texto);
        e.detalhes[0].valores = vec!["Tributário".into(), "Societário".into()];
        let (novo, mudancas) = aplicar(&texto, &e).unwrap();
        assert_eq!(mudancas.len(), 1);
        assert!(!novo.replace("\r\n", "").contains('\n'), "só CRLF");
        assert_eq!(novo.matches("\r\n").count(), texto.matches("\r\n").count() + 1);
    }

    #[test]
    fn edita_valores_e_nomes_mantendo_comentarios() {
        let texto = &lf(MODELOS[0].2);
        let mut e = editado(texto);
        let especie = e.detalhes.iter_mut().find(|f| f.codigo == "especie").unwrap();
        especie.valores = vec!["Federal".into(), "Estadual".into(), "Municipal".into()];
        let documento = e.detalhes.iter_mut().find(|f| f.codigo == "documento").unwrap();
        documento.nome = "Tipo".into();
        let cnpj = e.tipos.iter_mut().find(|t| t.codigo == "CNPJ").unwrap();
        cnpj.validade = "90 dias".into();

        let (novo, mudancas) = aplicar(texto, &e).unwrap();
        assert_eq!(mudancas.len(), 3, "{mudancas:?}");
        assert!(novo.contains(r#"valores = ["Federal", "Estadual", "Municipal"]"#));
        assert!(novo.contains("# A definir na tela de cadastro"), "comentário mantido");
        assert!(novo.contains("padrao_pasta = \"{codigo} - {nome}\"   # ex.: 0123"));
        let (_, detalhes, tipos, _) = ler(&novo).unwrap();
        assert_eq!(detalhes.iter().find(|f| f.codigo == "documento").unwrap().nome, "Tipo");
        assert_eq!(tipos.iter().find(|t| t.codigo == "CNPJ").unwrap().validade, "90 dias");
        // O resto do arquivo não muda.
        // O resto do arquivo não muda: 2 linhas trocadas e 1 incluída (a lista de valores).
        let antigas: Vec<&str> = texto.lines().collect();
        let novas: Vec<&str> = novo.lines().filter(|l| !antigas.contains(l)).collect();
        assert_eq!(novas.len(), 3, "{novas:?}");
        assert_eq!(novo.lines().count(), texto.lines().count() + 1);
    }

    #[test]
    fn troca_pasta_de_destino_e_inclui_tipo() {
        let texto = &lf(MODELOS[1].2);
        let mut e = editado(texto);
        e.tipos.iter_mut().find(|t| t.codigo == "NORMA").unwrap().destinos[0].pasta =
            r"01 - Normas\**".into();
        e.tipos.push(TipoCadastro {
            codigo: "PODCAST".into(),
            nome: "Podcast".into(),
            descricao: String::new(),
            destinos: vec![DestinoCadastro { pasta: r"Podcasts\**".into(), condicao: String::new() }],
            data_que_vale: String::new(),
            periodicidade: String::new(),
            validade: String::new(),
        });
        let (novo, mudancas) = aplicar(texto, &e).unwrap();
        assert_eq!(mudancas.len(), 2, "{mudancas:?}");
        assert!(novo.contains(r"pasta = '01 - Normas\**'"));
        // O tipo novo entra depois do último tipo (antes das abreviações, no fim do arquivo).
        let podcast = novo.find("pasta = 'Podcasts\\**'\nvalidade = \"\"").expect("tipo novo");
        assert!(podcast > novo.find("codigo = \"NOTICIA\"").unwrap() && podcast < novo.find("[abreviacoes]").unwrap());

        let c = EsquemaCompilado::de_texto(&novo).unwrap();
        let r = c.classificar(Path::new("01 - Normas/LC-214-2025 - Reforma.pdf"));
        assert_eq!(r.situacao.codigo(), "no_padrao");
    }

    #[test]
    fn destino_com_condicao() {
        let texto = &lf(MODELOS[0].2);
        let mut e = editado(texto);
        let esocial = e.tipos.iter_mut().find(|t| t.codigo == "ESOCIAL").unwrap();
        assert_eq!(esocial.destinos.len(), 2);
        esocial.destinos[1].pasta = r"30_DP_FOLHA\{AAAA}".into();
        let (novo, _) = aplicar(texto, &e).unwrap();
        assert!(novo.contains(r"  pasta = '30_DP_FOLHA\{AAAA}'"));
        let parcel = ler(texto).unwrap().2.into_iter().find(|t| t.codigo.starts_with("PARCEL")).unwrap();
        assert!(parcel.destinos.iter().any(|d| d.condicao.contains("Documento = GUIA")));
    }

    #[test]
    fn recusa_o_que_deixaria_o_esquema_com_erro() {
        let texto = &lf(MODELOS[0].2);
        // Excluir um detalhe usado na regra de nome.
        let mut e = editado(texto);
        e.detalhes.retain(|f| f.codigo != "documento");
        assert!(aplicar(texto, &e).unwrap_err().contains("esquema com erro"));
        // Excluir um tipo usado numa regra própria.
        let mut e = editado(texto);
        e.tipos.retain(|t| t.codigo != "CERTIFICADO-A1");
        assert!(aplicar(texto, &e).is_err());
        // Código com "_" (separador do nome do arquivo) e valor repetido.
        let mut e = editado(texto);
        e.tipos[0].codigo = "NOVO_TIPO".into();
        e.detalhes.iter_mut().find(|f| f.codigo == "grupo").unwrap().valores =
            vec!["Fiscal".into(), "fiscal".into()];
        let erro = aplicar(texto, &e).unwrap_err();
        assert!(erro.contains("NOVO_TIPO") && erro.contains("repetido"), "{erro}");
    }

    #[test]
    fn salvar_guarda_copia_confere_versao_e_desfaz() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("gabinete");
        let copias = dir.path().join("copias");
        std::fs::create_dir_all(&raiz).unwrap();
        let original = MODELOS[1].2;
        std::fs::write(raiz.join(ARQUIVO_ESQUEMA), original).unwrap();

        let c = ler_da_pasta(&raiz, &copias).unwrap();
        assert_eq!(c.copias_anteriores, 0);
        let mut e = CadastroEditado { detalhes: c.detalhes.clone(), tipos: c.tipos.clone(), abreviacoes: c.abreviacoes.clone() };
        e.detalhes.iter_mut().find(|f| f.codigo == "tema").unwrap().valores =
            vec!["Tributário".into()];

        // Prévia não grava.
        let previa = salvar(&raiz, &copias, &c.versao, &e, true).unwrap();
        assert_eq!(previa.len(), 1);
        assert_eq!(std::fs::read_to_string(raiz.join(ARQUIVO_ESQUEMA)).unwrap(), original);

        salvar(&raiz, &copias, &c.versao, &e, false).unwrap();
        let gravado = std::fs::read_to_string(raiz.join(ARQUIVO_ESQUEMA)).unwrap();
        assert!(gravado.contains("Tributário"));
        // Versão antiga: recusa (o arquivo mudou desde a leitura).
        assert!(salvar(&raiz, &copias, &c.versao, &e, false).is_err());

        let c2 = ler_da_pasta(&raiz, &copias).unwrap();
        assert_eq!(c2.copias_anteriores, 1);
        desfazer(&raiz, &copias).unwrap();
        assert_eq!(std::fs::read_to_string(raiz.join(ARQUIVO_ESQUEMA)).unwrap(), original);
        assert_eq!(ler_da_pasta(&raiz, &copias).unwrap().copias_anteriores, 0);
        assert!(desfazer(&raiz, &copias).is_err());
    }
}
