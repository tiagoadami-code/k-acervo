//! Esquemas dos acervos: leitura do arquivo TOML e classificação pelo caminho e pelo nome.
//!
//! O motor é genérico: nada aqui sabe de contabilidade. Tudo o que é específico de um acervo
//! (facetas, tipos de documento, pastas, regras de nome) vem do arquivo de esquema, que fica na
//! pasta raiz do acervo com o nome [`ARQUIVO_ESQUEMA`].
//!
//! Na Fase 1, a ficha é preenchida a partir de:
//! - o caminho: dossiê (1ª subpasta) e tipo de documento (pela pasta de destino);
//! - o nome do arquivo, lido "de trás para frente" pela regra de nome.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};

/// Nome do arquivo de esquema dentro da pasta raiz do acervo.
pub const ARQUIVO_ESQUEMA: &str = "k-acervo.esquema.toml";

/// Facetas próprias do motor (não são declaradas no esquema).
pub const FACETA_DOSSIE: &str = "dossie";
pub const FACETA_TIPO: &str = "tipo_documento";
/// Marcador da regra de nome para "a data que vale" do tipo de documento.
const REFERENCIA: &str = "referencia";

/// Modelos de esquema que vêm com o app.
pub const MODELOS: &[(&str, &str, &str)] = &[
    ("clientes_pj", "Clientes PJ", include_str!("../esquemas/clientes_pj.toml")),
    ("biblioteca", "Biblioteca técnica", include_str!("../esquemas/biblioteca.toml")),
];

// ------------------------------------------------------------------------------------------
// Formato do arquivo
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct Esquema {
    pub acervo: Acervo,
    pub dossie: Option<ConfigDossie>,
    #[serde(default)]
    pub modelo_pastas: ModeloPastas,
    #[serde(default, rename = "faceta")]
    pub facetas: Vec<Faceta>,
    #[serde(default, rename = "tipo_documento")]
    pub tipos: Vec<TipoDocumento>,
    #[serde(default, rename = "regra_nome")]
    pub regras: Vec<RegraNome>,
    #[serde(default, rename = "excecao")]
    pub excecoes: Vec<Excecao>,
    /// Abreviações da busca: sigla → significado (ex.: LC → Lei Complementar).
    /// Digitar um lado também procura o outro.
    #[serde(default)]
    pub abreviacoes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct Acervo {
    pub codigo: String,
    pub nome: String,
    pub versao_esquema: u32,
    #[serde(default)]
    pub descricao: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct ConfigDossie {
    pub nome: String,
    /// Ex.: "{codigo} - {nome}".
    pub padrao_pasta: String,
    pub digitos_codigo: Option<usize>,
    /// Prefixo dos dossiês especiais (ex.: "##").
    pub especiais: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct ModeloPastas {
    #[serde(default)]
    pub pastas: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TipoFaceta {
    Lista,
    Hierarquica,
    Data,
    Periodo,
    Texto,
    Numero,
    Cadastro,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct Faceta {
    pub codigo: String,
    pub nome: String,
    pub tipo: TipoFaceta,
    #[serde(default)]
    pub valores: Vec<String>,
    #[serde(default)]
    pub multipla: bool,
    #[serde(default)]
    pub novos_valores: bool,
    /// As listas de escolha aparecem em ordem alfabética; `true` mantém a ordem do arquivo.
    #[serde(default)]
    pub manter_ordem: bool,
    #[serde(default)]
    pub descricao: String,
}

/// Ordena para mostrar numa lista de escolha: sem diferenciar acentos e maiúsculas, e com
/// os números em ordem numérica ("2" antes de "10").
pub fn ordenar_para_lista<T>(itens: &mut [T], chave: impl Fn(&T) -> &str) {
    itens.sort_by_cached_key(|i| chave_alfabetica(chave(i)));
}

fn chave_alfabetica(s: &str) -> (Vec<(String, u64)>, String) {
    let n = normalizar(s);
    let mut partes = Vec::new();
    let mut texto = String::new();
    let mut numero = String::new();
    for c in n.chars() {
        if c.is_ascii_digit() {
            numero.push(c);
        } else {
            if !numero.is_empty() {
                partes.push((std::mem::take(&mut texto), numero.parse().unwrap_or(u64::MAX)));
                numero.clear();
            }
            texto.push(c);
        }
    }
    partes.push((texto, numero.parse().unwrap_or(0)));
    (partes, s.to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct TipoDocumento {
    pub codigo: String,
    pub nome: String,
    #[serde(default)]
    pub descricao: String,
    /// Pasta de destino única (atalho para um só `destino`).
    pub pasta: Option<String>,
    #[serde(default)]
    pub destino: Vec<Destino>,
    /// Faceta que recebe a "data que vale" do nome. Padrão: "competencia".
    pub data_que_vale: Option<String>,
    /// Valores de faceta que todo documento deste tipo tem (ex.: natureza = Permanente).
    #[serde(default)]
    pub fixos: BTreeMap<String, String>,
    #[serde(default)]
    pub reconhecer: Vec<String>,
    #[serde(default)]
    pub validade: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Destino {
    pub pasta: String,
    #[serde(default)]
    pub quando: BTreeMap<String, String>,
    #[serde(default)]
    pub fixos: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct RegraNome {
    #[serde(default)]
    pub nome: String,
    #[serde(default)]
    pub quando: BTreeMap<String, String>,
    pub padrao: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Excecao {
    pub pasta: String,
    #[serde(default)]
    pub extensoes: Vec<String>,
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rotulos {
    pub acervo: String,
    pub facetas: BTreeMap<String, String>,
    pub tipos: BTreeMap<String, String>,
}

// ------------------------------------------------------------------------------------------
// Resultado da classificação
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Situacao {
    /// Nome segue a regra e o arquivo está na pasta de destino do tipo.
    NoPadrao,
    /// Nome não segue nenhuma regra de nome.
    ForaDoPadrao,
    /// Nome segue a regra, mas a pasta não é a de destino (ou o código não bate com o dossiê).
    ForaDoLugar,
    /// A regra de nome não se aplica (legado, XML de nota, dossiê especial...).
    Excecao,
}

impl Situacao {
    pub fn codigo(self) -> &'static str {
        match self {
            Situacao::NoPadrao => "no_padrao",
            Situacao::ForaDoPadrao => "fora_do_padrao",
            Situacao::ForaDoLugar => "fora_do_lugar",
            Situacao::Excecao => "excecao",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classificacao {
    /// (faceta, valor), na ordem em que foram encontrados.
    pub valores: Vec<(String, String)>,
    pub situacao: Situacao,
    pub motivo: String,
}

// ------------------------------------------------------------------------------------------
// Esquema compilado (pronto para classificar)
// ------------------------------------------------------------------------------------------

struct RegraCompilada {
    indice: usize,
    re: Regex,
    /// Grupo do regex → código da faceta.
    campos: Vec<(String, String)>,
}

pub struct EsquemaCompilado {
    pub esquema: Esquema,
    regras: Vec<RegraCompilada>,
    dossie_re: Option<Regex>,
}

impl EsquemaCompilado {
    pub fn de_texto(texto: &str) -> Result<Self, String> {
        let esquema: Esquema =
            toml::from_str(texto).map_err(|e| format!("Erro no arquivo de esquema: {e}"))?;
        Self::compilar(esquema)
    }

    /// Lê o esquema da pasta raiz do acervo. `None` se a pasta não tem esquema.
    pub fn da_pasta(raiz: &Path) -> Option<Result<Self, String>> {
        let arquivo = raiz.join(ARQUIVO_ESQUEMA);
        if !arquivo.is_file() {
            return None;
        }
        Some(
            std::fs::read_to_string(&arquivo)
                .map_err(|e| format!("Não foi possível ler {ARQUIVO_ESQUEMA}: {e}"))
                .and_then(|t| Self::de_texto(&t)),
        )
    }

    fn compilar(esquema: Esquema) -> Result<Self, String> {
        let mut erros: Vec<String> = Vec::new();
        validar(&esquema, &mut erros);

        let mut regras = Vec::new();
        for (indice, r) in esquema.regras.iter().enumerate() {
            match compilar_padrao(&esquema, &r.padrao) {
                Ok((re, campos)) => regras.push(RegraCompilada { indice, re, campos }),
                Err(e) => erros.push(format!("Regra de nome \"{}\": {e}", r.padrao)),
            }
        }
        let dossie_re = match &esquema.dossie {
            Some(d) => match compilar_padrao_dossie(d) {
                Ok(re) => Some(re),
                Err(e) => {
                    erros.push(format!("Padrão de pasta da gaveta: {e}"));
                    None
                }
            },
            None => None,
        };
        if !erros.is_empty() {
            return Err(format!("O esquema tem problemas:\n- {}", erros.join("\n- ")));
        }
        Ok(Self { esquema, regras, dossie_re })
    }

    pub fn nome(&self) -> &str {
        &self.esquema.acervo.nome
    }

    /// Nome que o esquema dá ao dossiê (ex.: "Cliente"), se o acervo tem dossiês.
    pub fn nome_dossie(&self) -> Option<&str> {
        self.esquema.dossie.as_ref().map(|d| d.nome.as_str())
    }

    /// Como uma pasta logo abaixo da raiz se encaixa: dossiê, dossiê especial ("##...")
    /// ou outra pasta (fora do padrão de nome dos dossiês).
    pub fn tipo_pasta_dossie(&self, nome: &str) -> &'static str {
        let Some(cfg) = &self.esquema.dossie else { return "pasta" };
        if cfg.especiais.as_deref().is_some_and(|p| nome.starts_with(p)) {
            "especial"
        } else if self.dossie_re.as_ref().is_some_and(|re| re.is_match(nome)) {
            "dossie"
        } else {
            "outra"
        }
    }

    /// Aviso se a pasta raiz parece ser um dossiê (o esquema deveria estar na pasta acima).
    pub fn aviso_raiz(&self, raiz: &Path) -> Option<String> {
        let cfg = self.esquema.dossie.as_ref()?;
        let nome = raiz.file_name()?.to_string_lossy().into_owned();
        let re = self.dossie_re.as_ref()?;
        re.is_match(&nome).then(|| {
            let acima = raiz
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!(
                "Esta pasta parece ser uma gaveta ({}: \"{nome}\"). O esquema {} deve ficar na \
                 pasta que contém as gavetas{}, e é ela que deve ser vigiada.",
                cfg.nome,
                self.esquema.acervo.nome,
                if acima.is_empty() { String::new() } else { format!(" (ex.: \"{acima}\" ou outra acima)") }
            )
        })
    }

    /// Nomes para mostrar na tela: faceta/tipo (código) → nome completo.
    pub fn rotulos(&self) -> Rotulos {
        let mut facetas: BTreeMap<String, String> = self
            .esquema
            .facetas
            .iter()
            .map(|f| (f.codigo.clone(), f.nome.clone()))
            .collect();
        facetas.insert(
            FACETA_DOSSIE.into(),
            self.esquema.dossie.as_ref().map(|d| d.nome.clone()).unwrap_or("Gaveta".into()),
        );
        facetas.insert(FACETA_TIPO.into(), "Tipo de arquivo".into());
        Rotulos {
            acervo: self.esquema.acervo.nome.clone(),
            facetas,
            tipos: self.esquema.tipos.iter().map(|t| (t.codigo.clone(), t.nome.clone())).collect(),
        }
    }

    fn faceta(&self, codigo: &str) -> Option<&Faceta> {
        self.esquema.facetas.iter().find(|f| f.codigo == codigo)
    }

    fn tipo(&self, codigo: &str) -> Option<&TipoDocumento> {
        self.esquema.tipos.iter().find(|t| t.codigo == codigo)
    }

    /// Classifica um arquivo pelo caminho relativo à pasta raiz do acervo.
    pub fn classificar(&self, relativo: &Path) -> Classificacao {
        let partes: Vec<String> = relativo
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        let Some((arquivo, pastas)) = partes.split_last() else {
            return excecao(Vec::new(), "Caminho vazio");
        };
        let mut valores: Vec<(String, String)> = Vec::new();

        // 1. Dossiê.
        let mut codigo_dossie: Option<String> = None;
        let pastas_no_dossie: &[String] = match &self.esquema.dossie {
            None => pastas,
            Some(cfg) => {
                let Some((pasta_dossie, resto)) = pastas.split_first() else {
                    return excecao(valores, "Arquivo solto na pasta do gabinete, fora de uma gaveta");
                };
                valores.push((FACETA_DOSSIE.into(), pasta_dossie.clone()));
                if let Some(prefixo) = &cfg.especiais {
                    if pasta_dossie.starts_with(prefixo.as_str()) {
                        return excecao(valores, "Gaveta especial");
                    }
                }
                match self.dossie_re.as_ref().and_then(|re| re.captures(pasta_dossie)) {
                    Some(c) => codigo_dossie = c.name("codigo").map(|m| m.as_str().to_string()),
                    None => {
                        return excecao(
                            valores,
                            &format!("Pasta fora do padrão de gaveta ({})", cfg.padrao_pasta),
                        );
                    }
                }
                resto
            }
        };

        // 2. Exceções.
        let extensao = Path::new(arquivo)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        for e in &self.esquema.excecoes {
            let extensao_ok = e.extensoes.is_empty()
                || e.extensoes.iter().any(|x| x.eq_ignore_ascii_case(&extensao));
            if extensao_ok && pasta_casa(&e.pasta, pastas_no_dossie) {
                return excecao(valores, &e.motivo);
            }
        }

        // 3. Regra de nome.
        let base = Path::new(arquivo)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tipos_pela_pasta: Vec<&TipoDocumento> = self
            .esquema
            .tipos
            .iter()
            .filter(|t| destinos(t).iter().any(|d| pasta_casa(&d.pasta, pastas_no_dossie)))
            .collect();

        for regra in &self.regras {
            let cfg = &self.esquema.regras[regra.indice];
            let Some(cap) = regra.re.captures(&base) else { continue };
            let mut lidos: Vec<(String, String)> = Vec::new();
            for (grupo, faceta) in &regra.campos {
                if let Some(m) = cap.name(grupo) {
                    lidos.push((faceta.clone(), self.canonico(faceta, m.as_str())));
                }
            }
            // Tipo de documento: do nome, da condição da regra ou da pasta.
            let tipo_codigo = lidos
                .iter()
                .find(|(f, _)| f == FACETA_TIPO)
                .map(|(_, v)| v.clone())
                .or_else(|| cfg.quando.get(FACETA_TIPO).cloned())
                .or_else(|| match tipos_pela_pasta.as_slice() {
                    [unico] => Some(unico.codigo.clone()),
                    _ => None,
                });
            let tipo = tipo_codigo.as_deref().and_then(|c| self.tipo(c));

            // Um tipo com regra própria só aceita a regra própria.
            if let Some(t) = tipo {
                let tem_regra_propria = self.esquema.regras.iter().any(|r| {
                    r.quando.get(FACETA_TIPO).is_some_and(|c| c == &t.codigo)
                });
                let esta_e_propria = cfg.quando.get(FACETA_TIPO).is_some_and(|c| c == &t.codigo);
                if tem_regra_propria && !esta_e_propria {
                    continue;
                }
            }

            let mut candidato = valores.clone();
            if let Some(t) = tipo {
                if !candidato.iter().any(|(f, _)| f == FACETA_TIPO) {
                    candidato.push((FACETA_TIPO.into(), t.codigo.clone()));
                }
            }
            for (faceta, valor) in lidos {
                let faceta = if faceta == REFERENCIA {
                    tipo.and_then(|t| t.data_que_vale.clone())
                        .unwrap_or_else(|| "competencia".into())
                } else {
                    faceta
                };
                if faceta == FACETA_TIPO && candidato.iter().any(|(f, _)| f == FACETA_TIPO) {
                    continue;
                }
                candidato.push((faceta, valor));
            }

            // Pasta de destino.
            let destino = tipo.and_then(|t| {
                destinos(t).into_iter().find(|d| {
                    pasta_casa(&d.pasta, pastas_no_dossie)
                        && d.quando.iter().all(|(f, v)| tem_valor(&candidato, f, v))
                })
            });
            if let Some(t) = tipo {
                let fixos = t.fixos.iter().chain(destino.iter().flat_map(|d| d.fixos.iter()));
                for (f, v) in fixos {
                    if !candidato.iter().any(|(fc, _)| fc == f) {
                        candidato.push((f.clone(), v.clone()));
                    }
                }
            }

            // Condições da regra.
            if !cfg.quando.iter().all(|(f, v)| tem_valor(&candidato, f, v)) {
                continue;
            }

            // Código do dossiê no nome confere com a pasta?
            let codigo_no_nome = regra
                .campos
                .iter()
                .find(|(_, f)| f == FACETA_DOSSIE)
                .and_then(|(g, _)| cap.name(g))
                .map(|m| m.as_str().to_string());
            candidato.retain(|(f, v)| !(f == FACETA_DOSSIE && Some(v) == codigo_no_nome.as_ref()));
            if let (Some(no_nome), Some(da_pasta)) = (&codigo_no_nome, &codigo_dossie) {
                if no_nome != da_pasta {
                    return Classificacao {
                        valores: candidato,
                        situacao: Situacao::ForaDoLugar,
                        motivo: format!(
                            "O nome tem o código {no_nome}, mas a gaveta é {da_pasta}"
                        ),
                    };
                }
            }

            return match (tipo, destino) {
                (Some(_), Some(_)) => Classificacao {
                    valores: candidato,
                    situacao: Situacao::NoPadrao,
                    motivo: String::new(),
                },
                (Some(t), None) => Classificacao {
                    valores: candidato,
                    situacao: Situacao::ForaDoLugar,
                    motivo: format!(
                        "{} deveria estar em: {}",
                        t.codigo,
                        destinos(t).iter().map(|d| d.pasta.as_str()).collect::<Vec<_>>().join(" ou ")
                    ),
                },
                (None, _) => Classificacao {
                    valores: candidato,
                    situacao: Situacao::ForaDoLugar,
                    motivo: "Não foi possível saber o tipo de arquivo pela pasta".into(),
                },
            };
        }

        // 4. Nenhuma regra serviu: tipo só pela pasta, se não houver dúvida.
        if let [unico] = tipos_pela_pasta.as_slice() {
            valores.push((FACETA_TIPO.into(), unico.codigo.clone()));
        }
        Classificacao {
            valores,
            situacao: Situacao::ForaDoPadrao,
            motivo: "O nome não segue a regra de nome do gabinete".into(),
        }
    }

    /// Escreve o valor como está na lista do esquema (maiúsculas e acentos), se estiver nela.
    fn canonico(&self, faceta: &str, valor: &str) -> String {
        let lista: Vec<&String> = if faceta == FACETA_TIPO {
            self.esquema.tipos.iter().map(|t| &t.codigo).collect()
        } else {
            self.faceta(faceta).map(|f| f.valores.iter().collect()).unwrap_or_default()
        };
        let normal = normalizar(valor);
        lista
            .into_iter()
            .find(|v| normalizar(v) == normal)
            .cloned()
            .unwrap_or_else(|| valor.to_string())
    }
}

fn excecao(valores: Vec<(String, String)>, motivo: &str) -> Classificacao {
    Classificacao { valores, situacao: Situacao::Excecao, motivo: motivo.to_string() }
}

fn tem_valor(valores: &[(String, String)], faceta: &str, valor: &str) -> bool {
    valores.iter().any(|(f, v)| f == faceta && normalizar(v) == normalizar(valor))
}

/// Todos os destinos do tipo (o atalho `pasta` vira um destino sem condições).
fn destinos(t: &TipoDocumento) -> Vec<Destino> {
    let mut lista: Vec<Destino> = t
        .pasta
        .iter()
        .map(|p| Destino { pasta: p.clone(), quando: BTreeMap::new(), fixos: BTreeMap::new() })
        .collect();
    lista.extend(t.destino.iter().cloned());
    lista
}

// ------------------------------------------------------------------------------------------
// Validação
// ------------------------------------------------------------------------------------------

fn validar(e: &Esquema, erros: &mut Vec<String>) {
    for (sigla, significado) in &e.abreviacoes {
        if !sigla.chars().any(char::is_alphanumeric) || !significado.chars().any(char::is_alphanumeric) {
            erros.push(format!("Abreviação vazia: \"{sigla}\" = \"{significado}\""));
        }
    }
    let mut codigos: HashSet<&str> = HashSet::new();
    for f in &e.facetas {
        if f.codigo == FACETA_DOSSIE || f.codigo == FACETA_TIPO || f.codigo == REFERENCIA {
            erros.push(format!("O detalhe \"{}\" é reservado do motor", f.codigo));
        }
        if !codigos.insert(&f.codigo) {
            erros.push(format!("Detalhe repetido: {}", f.codigo));
        }
    }
    let faceta_existe = |c: &str| c == FACETA_TIPO || c == FACETA_DOSSIE || codigos.contains(c);

    let mut tipos: HashSet<&str> = HashSet::new();
    for t in &e.tipos {
        if !tipos.insert(&t.codigo) {
            erros.push(format!("Tipo de arquivo repetido: {}", t.codigo));
        }
        if t.pasta.is_none() && t.destino.is_empty() {
            erros.push(format!("O tipo {} não tem pasta de destino", t.codigo));
        }
        if let Some(d) = &t.data_que_vale {
            match e.facetas.iter().find(|f| &f.codigo == d) {
                Some(f) if matches!(f.tipo, TipoFaceta::Data | TipoFaceta::Periodo) => {}
                _ => erros.push(format!(
                    "Tipo {}: data_que_vale \"{d}\" precisa ser um detalhe de data ou período",
                    t.codigo
                )),
            }
        }
        let fixos = t.fixos.iter().chain(t.destino.iter().flat_map(|d| d.fixos.iter()));
        let quandos = t.destino.iter().flat_map(|d| d.quando.iter());
        for (f, v) in fixos.chain(quandos) {
            if !faceta_existe(f) {
                erros.push(format!("Tipo {}: detalhe desconhecido \"{f}\"", t.codigo));
            } else if let Some(fc) = e.facetas.iter().find(|x| &x.codigo == f) {
                if !fc.valores.is_empty()
                    && !fc.novos_valores
                    && !fc.valores.iter().any(|x| normalizar(x) == normalizar(v))
                {
                    erros.push(format!(
                        "Tipo {}: \"{v}\" não está na lista do detalhe {f}",
                        t.codigo
                    ));
                }
            }
        }
    }
    for r in &e.regras {
        for f in r.quando.keys() {
            if !faceta_existe(f) {
                erros.push(format!("Regra de nome \"{}\": detalhe desconhecido \"{f}\"", r.padrao));
            }
        }
        if let Some(t) = r.quando.get(FACETA_TIPO) {
            if !tipos.contains(t.as_str()) {
                erros.push(format!("Regra de nome \"{}\": tipo desconhecido \"{t}\"", r.padrao));
            }
        }
    }
}

// ------------------------------------------------------------------------------------------
// Regras de nome → expressões regulares
// ------------------------------------------------------------------------------------------

/// Traduz uma regra de nome em expressão regular (um "molde" de texto) para ler o nome.
fn compilar_padrao(e: &Esquema, padrao: &str) -> Result<(Regex, Vec<(String, String)>), String> {
    let mut re = String::from("(?i)^");
    let mut campos: Vec<(String, String)> = Vec::new();
    let mut abertos = 0usize;
    let mut chars = padrao.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let mut dentro = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(x) => dentro.push(x),
                        None => return Err("falta fechar uma chave }".into()),
                    }
                }
                let (faceta, formato) = match dentro.split_once(':') {
                    Some((f, fmt)) => (f.trim().to_string(), Some(fmt.trim().to_string())),
                    None => (dentro.trim().to_string(), None),
                };
                let trecho = trecho_regex(e, &faceta, formato.as_deref())?;
                let grupo = format!("c{}", campos.len());
                re.push_str(&format!("(?P<{grupo}>{trecho})"));
                campos.push((grupo, faceta));
            }
            '[' => {
                re.push_str("(?:");
                abertos += 1;
            }
            ']' => {
                if abertos == 0 {
                    return Err("colchete ] sem abertura".into());
                }
                // "??": tenta primeiro sem o trecho opcional (evita confundir _v2 com detalhe).
                re.push_str(")??");
                abertos -= 1;
            }
            outro => re.push_str(&regex::escape(&outro.to_string())),
        }
    }
    if abertos > 0 {
        return Err("falta fechar um colchete ]".into());
    }
    re.push('$');
    let re = Regex::new(&re).map_err(|e| e.to_string())?;
    Ok((re, campos))
}

fn trecho_regex(e: &Esquema, faceta: &str, formato: Option<&str>) -> Result<String, String> {
    if faceta == FACETA_DOSSIE {
        return Ok(match e.dossie.as_ref().and_then(|d| d.digitos_codigo) {
            Some(n) => format!(r"\d{{{n}}}"),
            None => r"[^_]+?".into(),
        });
    }
    if faceta == FACETA_TIPO {
        return Ok(alternativas(e.tipos.iter().map(|t| t.codigo.as_str())));
    }
    if faceta == REFERENCIA {
        return trecho_data(formato.unwrap_or("AAAA-MM"));
    }
    let f = e
        .facetas
        .iter()
        .find(|f| f.codigo == faceta)
        .ok_or_else(|| format!("detalhe desconhecido \"{faceta}\""))?;
    match f.tipo {
        TipoFaceta::Data | TipoFaceta::Periodo => {
            trecho_data(formato.unwrap_or(if f.tipo == TipoFaceta::Data { "AAAA-MM-DD" } else { "AAAA-MM" }))
        }
        TipoFaceta::Numero => Ok(r"\d+(?:\.\d+)*".into()),
        TipoFaceta::Texto => Ok(".+?".into()),
        TipoFaceta::Lista | TipoFaceta::Hierarquica | TipoFaceta::Cadastro => {
            if f.valores.is_empty() || f.novos_valores {
                Ok(".+?".into())
            } else {
                Ok(alternativas(f.valores.iter().map(String::as_str)))
            }
        }
    }
}

fn trecho_data(formato: &str) -> Result<String, String> {
    const MES: &str = "(?:0[1-9]|1[0-2])";
    const DIA: &str = "(?:0[1-9]|[12][0-9]|3[01])";
    Ok(match formato {
        "AAAA" => r"\d{4}".into(),
        "AAAA-MM" => format!(r"\d{{4}}-{MES}"),
        "AAAAMM" => format!(r"\d{{4}}{MES}"),
        "AAAA-MM-DD" => format!(r"\d{{4}}-{MES}-{DIA}"),
        "AAAAMMDD" => format!(r"\d{{4}}{MES}{DIA}"),
        outro => return Err(format!("formato de data desconhecido \"{outro}\"")),
    })
}

/// "A|B|C", com as versões sem acento e as mais longas primeiro (DARF-PREV antes de DARF).
fn alternativas<'a>(valores: impl Iterator<Item = &'a str>) -> String {
    let mut lista: Vec<String> = Vec::new();
    for v in valores {
        for forma in [v.to_string(), sem_acento(v)] {
            if !lista.contains(&forma) {
                lista.push(forma);
            }
        }
    }
    lista.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
    let partes: Vec<String> = lista.iter().map(|v| regex::escape(v)).collect();
    format!("(?:{})", partes.join("|"))
}

#[cfg(test)]
#[test]
fn aviso_quando_a_raiz_e_um_dossie() {
    let e = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
    assert!(e.aviso_raiz(Path::new("/teste/0002 - XANZILIO")).is_some());
    assert!(e.aviso_raiz(Path::new("/teste/PESSOA JURIDICA")).is_none());
    let b = EsquemaCompilado::de_texto(MODELOS[1].2).unwrap();
    assert!(b.aviso_raiz(Path::new("/teste/0002 - XANZILIO")).is_none(), "sem dossiê");
}

#[test]
fn ordem_alfabetica_das_listas() {
    let mut v = vec!["Ébano", "item 10", "abacate", "Item 2", "Zebra", "CNPJ", "ata"];
    ordenar_para_lista(&mut v, |x| x);
    assert_eq!(v, ["abacate", "ata", "CNPJ", "Ébano", "Item 2", "item 10", "Zebra"]);
}

fn compilar_padrao_dossie(d: &ConfigDossie) -> Result<Regex, String> {
    let mut re = String::from("(?i)^");
    let mut resto = d.padrao_pasta.as_str();
    while let Some(i) = resto.find('{') {
        re.push_str(&regex::escape(&resto[..i]));
        let fim = resto[i..].find('}').ok_or("falta fechar uma chave }")? + i;
        match &resto[i + 1..fim] {
            "codigo" => match d.digitos_codigo {
                Some(n) => re.push_str(&format!(r"(?P<codigo>\d{{{n}}})")),
                None => re.push_str(r"(?P<codigo>\w+)"),
            },
            "nome" => re.push_str(r"(?P<nome>.+)"),
            outro => return Err(format!("marcador desconhecido {{{outro}}}")),
        }
        resto = &resto[fim + 1..];
    }
    re.push_str(&regex::escape(resto));
    re.push('$');
    Regex::new(&re).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------------------------------
// Pastas
// ------------------------------------------------------------------------------------------

/// Compara as pastas com um padrão como '20_FISCAL\{AAAA}\{AAAA-MM}' ou '_LEGADO\**'.
pub fn pasta_casa(padrao: &str, pastas: &[String]) -> bool {
    let partes: Vec<&str> = padrao.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    casa_partes(&partes, pastas)
}

fn casa_partes(padrao: &[&str], pastas: &[String]) -> bool {
    match padrao.split_first() {
        None => pastas.is_empty(),
        Some((&"**", resto)) => (0..=pastas.len()).any(|i| casa_partes(resto, &pastas[i..])),
        Some((p, resto)) => match pastas.split_first() {
            Some((pasta, outras)) => casa_uma(p, pasta) && casa_partes(resto, outras),
            None => false,
        },
    }
}

fn casa_uma(padrao: &str, pasta: &str) -> bool {
    let so_digitos = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    match padrao {
        "{*}" => true,
        "{AAAA}" => pasta.len() == 4 && so_digitos(pasta),
        "{AAAA-MM}" => {
            pasta.len() == 7
                && so_digitos(&pasta[..4])
                && &pasta[4..5] == "-"
                && matches!(pasta[5..].parse::<u32>(), Ok(1..=12))
        }
        literal => normalizar(literal) == normalizar(pasta),
    }
}

// ------------------------------------------------------------------------------------------
// Texto
// ------------------------------------------------------------------------------------------

/// Minúsculas e sem acento, para comparar sem diferenciar.
pub fn normalizar(s: &str) -> String {
    sem_acento(s).to_lowercase()
}

pub fn sem_acento(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' => 'c',
            'Ç' => 'C',
            outro => outro,
        })
        .collect()
}

// ------------------------------------------------------------------------------------------
// Testes
// ------------------------------------------------------------------------------------------

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;

    fn pj() -> EsquemaCompilado {
        EsquemaCompilado::de_texto(MODELOS[0].2).unwrap()
    }
    fn bib() -> EsquemaCompilado {
        EsquemaCompilado::de_texto(MODELOS[1].2).unwrap()
    }
    fn caminho(c: &str) -> PathBuf {
        c.split('\\').collect()
    }
    fn valor<'a>(c: &'a Classificacao, faceta: &str) -> Option<&'a str> {
        c.valores.iter().find(|(f, _)| f == faceta).map(|(_, v)| v.as_str())
    }

    #[test]
    fn modelos_validos() {
        for (codigo, _, texto) in MODELOS {
            EsquemaCompilado::de_texto(texto).unwrap_or_else(|e| panic!("{codigo}: {e}"));
        }
    }

    #[test]
    fn pj_guia_no_padrao() {
        let c = pj().classificar(&caminho(r"0123 - EMPRESA EXEMPLO\20_FISCAL\2026\2026-11\2026-11_0123_DAS_GUIA.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "dossie"), Some("0123 - EMPRESA EXEMPLO"));
        assert_eq!(valor(&c, "tipo_documento"), Some("DAS"));
        assert_eq!(valor(&c, "competencia"), Some("2026-11"));
        assert_eq!(valor(&c, "tipo_arquivo"), Some("GUIA"));
        assert_eq!(valor(&c, "natureza"), Some("Periódico"));
    }

    #[test]
    fn pj_versao_e_detalhe() {
        let p = pj();
        let c = p.classificar(&caminho(r"0123 - X\20_FISCAL\2026\2026-11\2026-11_0123_DCTFWEB_RECIBO_v2.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "versao"), Some("2"));
        assert_eq!(valor(&c, "detalhe"), None);

        let c = p.classificar(&caminho(
            r"0123 - X\40_BANCOS\ITAU - 56789\2026\2026-10_0123_EXTRATO_RECEB_ITAU-56789-ULT-20261002.ofx",
        ));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "detalhe"), Some("ITAU-56789-ULT-20261002"));
    }

    #[test]
    fn pj_anual_e_permanente() {
        let p = pj();
        let c = p.classificar(&caminho(r"0123 - X\10_CONTABIL\2026\2026_0123_ECD_RECIBO.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "competencia"), Some("2026"));

        let c = p.classificar(&caminho(
            r"0123 - X\00_PERMANENTE\02_SOCIETARIO\2024-03_0123_ALTERACAO_RECEB_3A-ALTERACAO.pdf",
        ));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "data"), Some("2024-03"));
        assert_eq!(valor(&c, "natureza"), Some("Permanente"));
        assert_eq!(valor(&c, "detalhe"), Some("3A-ALTERACAO"));
    }

    #[test]
    fn pj_parcelamento_depende_do_tipo_do_arquivo() {
        let p = pj();
        let guia = p.classificar(&caminho(r"0123 - X\20_FISCAL\2026\2026-11\2026-11_0123_PARCEL-RFB_GUIA.pdf"));
        assert_eq!(guia.situacao, Situacao::NoPadrao, "{}", guia.motivo);
        let termo_errado =
            p.classificar(&caminho(r"0123 - X\20_FISCAL\2026\2026-03\2026-03_0123_PARCEL-PGFN_RECEB_TERMO.pdf"));
        assert_eq!(termo_errado.situacao, Situacao::ForaDoLugar);
        let termo = p.classificar(&caminho(r"0123 - X\60_FISCO_CERTIDOES\2026-03_0123_PARCEL-PGFN_RECEB_TERMO.pdf"));
        assert_eq!(termo.situacao, Situacao::NoPadrao, "{}", termo.motivo);
    }

    #[test]
    fn pj_fora_do_lugar_e_fora_do_padrao() {
        let p = pj();
        let c = p.classificar(&caminho(r"0123 - X\80_ATENDIMENTO\2026-11_0123_DAS_GUIA.pdf"));
        assert_eq!(c.situacao, Situacao::ForaDoLugar);
        assert!(c.motivo.contains("20_FISCAL"));

        let c = p.classificar(&caminho(r"0123 - X\20_FISCAL\2026\2026-11\2026-11_0999_DAS_GUIA.pdf"));
        assert_eq!(c.situacao, Situacao::ForaDoLugar);
        assert!(c.motivo.contains("0999"));

        let c = p.classificar(&caminho(r"0123 - X\00_PERMANENTE\01_CADASTRO\cartao cnpj.pdf"));
        assert_eq!(c.situacao, Situacao::ForaDoPadrao);
        assert_eq!(valor(&c, "tipo_documento"), None); // a pasta tem vários tipos possíveis
    }

    #[test]
    fn pj_excecoes() {
        let p = pj();
        for (c, trecho) in [
            (r"0123 - X\_LEGADO\2023\qualquer coisa.pdf", "Legado"),
            (r"0123 - X\20_FISCAL\2026\2026-11\NFE\35261112345678000199550010000012341000012345.xml", "XML"),
            (r"##01_ENTRADA_GERAL\scan001.pdf", "especial"),
            (r"XANZILIO\_LEGADO\README.md", "gaveta"),
            (r"solto.pdf", "fora de uma gaveta"),
        ] {
            let r = p.classificar(&caminho(c));
            assert_eq!(r.situacao, Situacao::Excecao, "{c}");
            assert!(r.motivo.contains(trecho), "{c}: {}", r.motivo);
        }
    }

    #[test]
    fn biblioteca_norma_e_outros() {
        let b = bib();
        let c = b.classificar(&caminho(r"Normas\LC-214-2025 - Reforma Tributaria do Consumo.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "tipo_documento"), Some("NORMA"));
        assert_eq!(valor(&c, "especie"), Some("LC"));
        assert_eq!(valor(&c, "numero"), Some("214"));
        assert_eq!(valor(&c, "ano"), Some("2025"));
        assert_eq!(valor(&c, "titulo"), Some("Reforma Tributaria do Consumo"));

        let c = b.classificar(&caminho(r"Normas\IN-RFB-2237-2024 - DCTFWeb e MIT.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "orgao"), Some("RFB"));

        let c = b.classificar(&caminho(r"Normas\Resolucao-CGSN-140-2018 - Simples.pdf"));
        assert_eq!(valor(&c, "especie"), Some("Resolução"));

        // Norma com nome de "demais materiais" não vale: a norma tem regra própria.
        let c = b.classificar(&caminho(r"Normas\SEBRAE - Guia.pdf"));
        assert_eq!(c.situacao, Situacao::ForaDoPadrao);

        let c = b.classificar(&caminho(r"Cartilhas\SEBRAE - Guia do MEI.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "fonte"), Some("SEBRAE"));
        assert_eq!(valor(&c, "tipo_documento"), Some("CARTILHA"));
    }

    #[test]
    fn esquema_com_erro_explica_o_problema() {
        let texto = r#"
            [acervo]
            codigo = "x"
            nome = "X"
            versao_esquema = 1
            [[tipo_documento]]
            codigo = "A"
            nome = "A"
            fixos = { natureza = "Talvez" }
        "#;
        let erro = EsquemaCompilado::de_texto(texto).err().unwrap();
        assert!(erro.contains("não tem pasta de destino"), "{erro}");
        assert!(erro.contains("detalhe desconhecido \"natureza\""), "{erro}");
    }

    #[test]
    fn pastas_com_padrao() {
        let p = |s: &str| s.split('\\').map(String::from).collect::<Vec<_>>();
        assert!(pasta_casa(r"20_FISCAL\{AAAA}\{AAAA-MM}", &p(r"20_FISCAL\2026\2026-11")));
        assert!(!pasta_casa(r"20_FISCAL\{AAAA}\{AAAA-MM}", &p(r"20_FISCAL\2026\2026-13")));
        assert!(pasta_casa(r"_LEGADO\**", &p(r"_LEGADO")));
        assert!(pasta_casa(r"_LEGADO\**", &p(r"_LEGADO\2020\x")));
        assert!(pasta_casa(r"**\NFE", &p(r"20_FISCAL\2026\2026-11\NFE")));
        assert!(pasta_casa(r"Notícias\**", &p(r"Noticias")));
    }
}
