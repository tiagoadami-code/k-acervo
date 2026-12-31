//! Esquemas dos gabinetes: leitura do arquivo TOML e classificação pelo caminho e pelo nome.
//!
//! O motor é genérico: nada aqui sabe de contabilidade. Tudo o que é específico de um gabinete
//! (detalhes, tipos de arquivo, pastas, regras de nome) vem do arquivo de esquema, que fica na
//! pasta raiz do gabinete com o nome [`ARQUIVO_ESQUEMA`].
//!
//! Na Fase 1, a ficha é preenchida a partir de:
//! - o caminho: gaveta (1ª subpasta) e tipo de arquivo (pela pasta de destino);
//! - o nome do arquivo, lido "de trás para frente" pela regra de nome.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path};

/// Nome do arquivo de esquema dentro da pasta raiz do gabinete.
pub const ARQUIVO_ESQUEMA: &str = "k-acervo.esquema.toml";

/// Detalhes próprios do motor (não são declaradas no esquema).
pub const DETALHE_GAVETA: &str = "gaveta";
pub const DETALHE_TIPO: &str = "tipo_arquivo";
/// Marcador da regra de nome para "a data que vale" do tipo de arquivo.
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
    pub gabinete: Gabinete,
    pub gaveta: Option<ConfigGaveta>,
    pub caixa_entrada: Option<CaixaEntrada>,
    #[serde(default)]
    pub modelo_pastas: ModeloPastas,
    #[serde(default, rename = "detalhe")]
    pub detalhes: Vec<Detalhe>,
    #[serde(default, rename = "tipo_arquivo")]
    pub tipos: Vec<TipoArquivo>,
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
pub struct Gabinete {
    pub codigo: String,
    pub nome: String,
    pub versao_esquema: u32,
    #[serde(default)]
    pub descricao: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // campos usados nas próximas etapas (reconhecimento, validade...)
pub struct ConfigGaveta {
    pub nome: String,
    /// Ex.: "{codigo} - {nome}".
    pub padrao_pasta: String,
    pub digitos_codigo: Option<usize>,
    /// Prefixo das gavetas especiais (ex.: "##").
    pub especiais: Option<String>,
    /// O que identifica a gaveta no texto de um documento. Os valores ficam no cadastro das
    /// gavetas (ver `gavetas`).
    pub identificador: Option<Identificador>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Identificador {
    Cnpj,
    Cpf,
    Outro,
}

/// De quanto em quanto tempo há um documento do tipo: decide se o nome leva o mês.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Periodicidade {
    Mensal,
    Anual,
}

impl Periodicidade {
    pub fn formato(self) -> &'static str {
        match self {
            Periodicidade::Mensal => "AAAA-MM",
            Periodicidade::Anual => "AAAA",
        }
    }

    pub fn codigo(self) -> &'static str {
        match self {
            Periodicidade::Mensal => "mensal",
            Periodicidade::Anual => "anual",
        }
    }
}

/// Pasta (a partir da raiz do gabinete) onde chegam os arquivos ainda não arquivados.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaixaEntrada {
    pub pasta: String,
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
pub enum TipoDetalhe {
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
pub struct Detalhe {
    pub codigo: String,
    pub nome: String,
    pub tipo: TipoDetalhe,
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
pub struct TipoArquivo {
    pub codigo: String,
    pub nome: String,
    #[serde(default)]
    pub descricao: String,
    /// Pasta de destino única (atalho para um só `destino`).
    pub pasta: Option<String>,
    #[serde(default)]
    pub destino: Vec<Destino>,
    /// Detalhe que recebe a "data que vale" do nome. Padrão: "competencia".
    pub data_que_vale: Option<String>,
    /// Sem ela, a data do nome pode ter o mês ou só o ano.
    pub periodicidade: Option<Periodicidade>,
    /// Valores de detalhe que todo documento deste tipo tem (ex.: natureza = Permanente).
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
    pub gabinete: String,
    pub detalhes: BTreeMap<String, String>,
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
    /// Nome segue a regra, mas a pasta não é a de destino (ou o código não bate com a gaveta).
    ForaDoLugar,
    /// A regra de nome não se aplica (legado, XML de nota, gaveta especial...).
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
    /// (detalhe, valor), na ordem em que foram encontrados.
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
    /// Grupo do regex → código do detalhe.
    campos: Vec<(String, String)>,
}

pub struct EsquemaCompilado {
    pub esquema: Esquema,
    regras: Vec<RegraCompilada>,
    gaveta_re: Option<Regex>,
}

impl EsquemaCompilado {
    pub fn de_texto(texto: &str) -> Result<Self, String> {
        // Esquemas gravados antes da versão 0.18.0 usam os nomes antigos das chaves.
        let texto = crate::nomes_antigos::atualizar(texto)?;
        let esquema: Esquema =
            toml::from_str(&texto).map_err(|e| format!("Erro no arquivo de esquema: {e}"))?;
        Self::compilar(esquema)
    }

    /// Lê o esquema da pasta raiz do gabinete. `None` se a pasta não tem esquema.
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
        let gaveta_re = match &esquema.gaveta {
            Some(d) => match compilar_padrao_gaveta(d) {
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
        Ok(Self { esquema, regras, gaveta_re })
    }

    pub fn nome(&self) -> &str {
        &self.esquema.gabinete.nome
    }

    /// Nome que o esquema dá à gaveta (ex.: "Cliente"), se o gabinete tem gavetas.
    pub fn nome_gaveta(&self) -> Option<&str> {
        self.esquema.gaveta.as_ref().map(|d| d.nome.as_str())
    }

    /// Como uma pasta logo abaixo da raiz se encaixa: gaveta, gaveta especial ("##...")
    /// ou outra pasta (fora do padrão de nome das gavetas).
    pub fn tipo_pasta_gaveta(&self, nome: &str) -> &'static str {
        let Some(cfg) = &self.esquema.gaveta else { return "pasta" };
        if cfg.especiais.as_deref().is_some_and(|p| nome.starts_with(p)) {
            "especial"
        } else if self.gaveta_re.as_ref().is_some_and(|re| re.is_match(nome)) {
            "gaveta"
        } else {
            "outra"
        }
    }

    /// Aviso se a pasta raiz parece ser uma gaveta (o esquema deveria estar na pasta acima).
    pub fn aviso_raiz(&self, raiz: &Path) -> Option<String> {
        let cfg = self.esquema.gaveta.as_ref()?;
        let nome = raiz.file_name()?.to_string_lossy().into_owned();
        let re = self.gaveta_re.as_ref()?;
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
                self.esquema.gabinete.nome,
                if acima.is_empty() { String::new() } else { format!(" (ex.: \"{acima}\" ou outra acima)") }
            )
        })
    }

    /// Nomes para mostrar na tela: detalhe/tipo (código) → nome completo.
    pub fn rotulos(&self) -> Rotulos {
        let mut detalhes: BTreeMap<String, String> = self
            .esquema
            .detalhes
            .iter()
            .map(|f| (f.codigo.clone(), f.nome.clone()))
            .collect();
        detalhes.insert(
            DETALHE_GAVETA.into(),
            self.esquema.gaveta.as_ref().map(|d| d.nome.clone()).unwrap_or("Gaveta".into()),
        );
        detalhes.insert(DETALHE_TIPO.into(), "Tipo de arquivo".into());
        Rotulos {
            gabinete: self.esquema.gabinete.nome.clone(),
            detalhes,
            tipos: self.esquema.tipos.iter().map(|t| (t.codigo.clone(), t.nome.clone())).collect(),
        }
    }

    fn detalhe(&self, codigo: &str) -> Option<&Detalhe> {
        self.esquema.detalhes.iter().find(|f| f.codigo == codigo)
    }

    fn tipo(&self, codigo: &str) -> Option<&TipoArquivo> {
        self.esquema.tipos.iter().find(|t| t.codigo == codigo)
    }

    /// Classifica um arquivo pelo caminho relativo à pasta raiz do gabinete.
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

        // 1. Gaveta.
        let mut codigo_gaveta: Option<String> = None;
        let pastas_no_gaveta: &[String] = match &self.esquema.gaveta {
            None => pastas,
            Some(cfg) => {
                let Some((pasta_gaveta, resto)) = pastas.split_first() else {
                    return excecao(valores, "Arquivo solto na pasta do gabinete, fora de uma gaveta");
                };
                valores.push((DETALHE_GAVETA.into(), pasta_gaveta.clone()));
                if let Some(prefixo) = &cfg.especiais {
                    if pasta_gaveta.starts_with(prefixo.as_str()) {
                        return excecao(valores, "Gaveta especial");
                    }
                }
                match self.gaveta_re.as_ref().and_then(|re| re.captures(pasta_gaveta)) {
                    Some(c) => codigo_gaveta = c.name("codigo").map(|m| m.as_str().to_string()),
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
            if extensao_ok && pasta_casa(&e.pasta, pastas_no_gaveta) {
                return excecao(valores, &e.motivo);
            }
        }

        // 3. Regra de nome.
        let base = Path::new(arquivo)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Na caixa de entrada, a pasta ainda não diz nada sobre o documento.
        let na_caixa = self.na_caixa(pastas);
        if let (Some(d), Some(p), false) = (self.detalhe_da_pasta(), pastas_no_gaveta.first(), na_caixa) {
            valores.push((d.codigo.clone(), self.canonico(&d.codigo, p)));
        }
        let tipos_pela_pasta: Vec<&TipoArquivo> = self
            .esquema
            .tipos
            .iter()
            .filter(|_| !na_caixa)
            .filter(|t| destinos(t).iter().any(|d| pasta_casa(&d.pasta, pastas_no_gaveta)))
            .collect();

        for regra in &self.regras {
            let cfg = &self.esquema.regras[regra.indice];
            let Some(cap) = regra.re.captures(&base) else { continue };
            let mut lidos: Vec<(String, String)> = Vec::new();
            for (grupo, detalhe) in &regra.campos {
                if let Some(m) = cap.name(grupo) {
                    lidos.push((detalhe.clone(), self.canonico(detalhe, m.as_str())));
                }
            }
            // Tipo de arquivo: do nome, da condição da regra ou da pasta.
            let tipo_codigo = lidos
                .iter()
                .find(|(f, _)| f == DETALHE_TIPO)
                .map(|(_, v)| v.clone())
                .or_else(|| cfg.quando.get(DETALHE_TIPO).cloned())
                .or_else(|| match tipos_pela_pasta.as_slice() {
                    [unico] => Some(unico.codigo.clone()),
                    _ => None,
                });
            let tipo = tipo_codigo.as_deref().and_then(|c| self.tipo(c));

            // Um tipo com regra própria só aceita a regra própria.
            if let Some(t) = tipo {
                let tem_regra_propria = self.esquema.regras.iter().any(|r| {
                    r.quando.get(DETALHE_TIPO).is_some_and(|c| c == &t.codigo)
                });
                let esta_e_propria = cfg.quando.get(DETALHE_TIPO).is_some_and(|c| c == &t.codigo);
                if tem_regra_propria && !esta_e_propria {
                    continue;
                }
            }

            let mut candidato = valores.clone();
            if let Some(t) = tipo {
                if !candidato.iter().any(|(f, _)| f == DETALHE_TIPO) {
                    candidato.push((DETALHE_TIPO.into(), t.codigo.clone()));
                }
            }
            for (detalhe, valor) in lidos {
                let detalhe = if detalhe == REFERENCIA {
                    tipo.and_then(|t| t.data_que_vale.clone())
                        .unwrap_or_else(|| "competencia".into())
                } else {
                    detalhe
                };
                if detalhe == DETALHE_TIPO && candidato.iter().any(|(f, _)| f == DETALHE_TIPO) {
                    continue;
                }
                candidato.push((detalhe, valor));
            }

            // Pasta de destino.
            let destino = tipo.and_then(|t| {
                destinos(t).into_iter().find(|d| {
                    !na_caixa
                        && pasta_casa(&d.pasta, pastas_no_gaveta)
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

            // Código da gaveta no nome confere com a pasta?
            let codigo_no_nome = regra
                .campos
                .iter()
                .find(|(_, f)| f == DETALHE_GAVETA)
                .and_then(|(g, _)| cap.name(g))
                .map(|m| m.as_str().to_string());
            candidato.retain(|(f, v)| !(f == DETALHE_GAVETA && Some(v) == codigo_no_nome.as_ref()));
            if let (Some(no_nome), Some(da_pasta)) = (&codigo_no_nome, &codigo_gaveta) {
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

            // Um tipo anual não leva o mês no nome, e um mensal não fica só com o ano.
            if let Some((t, p)) = tipo.and_then(|t| t.periodicidade.map(|p| (t, p))) {
                let codigo = t.data_que_vale.as_deref().unwrap_or("competencia");
                let data = candidato.iter().find(|(f, _)| f == codigo).map(|(_, v)| v);
                if data.is_some_and(|v| v.len() != p.formato().len()) {
                    let motivo =
                        format!("{} é {}: no nome, a data deve ser {}", t.codigo, p.codigo(), p.formato());
                    return Classificacao { valores: candidato, situacao: Situacao::ForaDoPadrao, motivo };
                }
            }

            // O ano e o mês da pasta precisam bater com a data do documento.
            if let (Some(t), Some(d)) = (tipo, &destino) {
                let codigo = t.data_que_vale.as_deref().unwrap_or("competencia");
                let data = candidato.iter().find(|(f, _)| f == codigo).map(|(_, v)| v.clone());
                if let Some((data, certa)) =
                    data.and_then(|v| pasta_da_data(&d.pasta, pastas_no_gaveta, &v).map(|c| (v, c)))
                {
                    let nome = self.detalhe(codigo).map_or(codigo, |d| d.nome.as_str());
                    return Classificacao {
                        valores: candidato,
                        situacao: Situacao::ForaDoLugar,
                        motivo: format!("{nome} {data}: deveria estar em {certa}"),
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
            valores.push((DETALHE_TIPO.into(), unico.codigo.clone()));
        }
        Classificacao {
            valores,
            situacao: Situacao::ForaDoPadrao,
            motivo: "O nome não segue a regra de nome do gabinete".into(),
        }
    }

    /// Nome e pasta que o documento deve ter, segundo a ficha (`valores`: detalhe e valor, já
    /// com os manuais no lugar dos automáticos). É a regra de nome lida no sentido direto.
    /// O nome proposto é sempre conferido: precisa ser lido de volta por `classificar`.
    /// `gaveta_nova`: gaveta escolhida para um documento que ainda está na caixa de entrada.
    pub fn propor(
        &self,
        relativo: &Path,
        valores: &[(String, String)],
        gaveta_nova: Option<&str>,
    ) -> Result<Proposta, String> {
        if let Some(g) = gaveta_nova {
            if self.tipo_pasta_gaveta(g) != "gaveta" {
                return Err(format!("\"{g}\" não é uma gaveta deste gabinete."));
            }
        }
        let atual = self.classificar(relativo);
        if gaveta_nova.is_none() && atual.situacao == Situacao::Excecao {
            return Err(format!("Este arquivo não se renomeia pelo app: {}.", atual.motivo));
        }
        let mut pastas: Vec<String> = relativo
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let arquivo = pastas.pop().ok_or("Caminho vazio")?;
        let na_caixa = self.na_caixa(&pastas);
        let gaveta = match gaveta_nova {
            Some(g) => {
                pastas.clear();
                Some(g.to_string())
            }
            None => self.esquema.gaveta.is_some().then(|| pastas.remove(0)),
        };
        let codigo_gaveta = gaveta.as_deref().and_then(|g| self.codigo_gaveta(g));

        let valor = |d: &str| valores.iter().find(|(f, _)| f == d).map(|(_, v)| v.as_str());
        let tipo = valor(DETALHE_TIPO)
            .and_then(|c| self.tipo(c))
            .ok_or("Preencha o Tipo de arquivo na ficha e salve antes de renomear.")?;
        let data_que_vale = tipo.data_que_vale.as_deref().unwrap_or("competencia");
        if let (Some(p), Some(v)) = (tipo.periodicidade, valor(data_que_vale)) {
            if v.len() != p.formato().len() {
                let nome = self.detalhe(data_que_vale).map_or(data_que_vale, |d| d.nome.as_str());
                return Err(format!("{} é {}: preencha {nome} como {}.", tipo.nome, p.codigo(), p.formato()));
            }
        }
        let campo = |detalhe: &str, formato: Option<&str>| -> Result<String, String> {
            let (codigo, texto) = match detalhe {
                DETALHE_GAVETA => (DETALHE_GAVETA, codigo_gaveta.as_deref()),
                REFERENCIA => (data_que_vale, valor(data_que_vale)),
                outro => (outro, valor(outro)),
            };
            let nome = self.detalhe(codigo).map_or(codigo, |d| d.nome.as_str());
            let texto = texto.ok_or_else(|| nome.to_string())?;
            let de_data = detalhe == REFERENCIA
                || self
                    .detalhe(codigo)
                    .is_some_and(|d| matches!(d.tipo, TipoDetalhe::Data | TipoDetalhe::Periodo));
            let pronto = if de_data {
                let padrao = if self.detalhe(codigo).is_some_and(|d| d.tipo == TipoDetalhe::Data)
                    && detalhe != REFERENCIA
                {
                    "AAAA-MM-DD"
                } else {
                    "AAAA-MM"
                };
                let formato = formato.unwrap_or(padrao);
                formatar_data(texto, formato).ok_or_else(|| format!("{nome} no formato {formato}"))?
            } else {
                texto_para_nome(texto)
            };
            if pronto.is_empty() { Err(nome.to_string()) } else { Ok(pronto) }
        };

        // Nome: a primeira regra que serve ao tipo e tem todos os detalhes preenchidos.
        let mut faltas: Option<Vec<String>> = None;
        let mut base: Option<String> = None;
        for r in self.regras_do_tipo(&tipo.codigo) {
            if !r.quando.iter().all(|(f, v)| tem_valor(valores, f, v)) {
                continue;
            }
            match preencher_padrao(&r.padrao, &campo) {
                Ok(n) => {
                    base = Some(n);
                    break;
                }
                // Mostra o que falta para a regra mais perto de servir.
                Err(f) if faltas.as_ref().is_none_or(|a| f.len() < a.len()) => faltas = Some(f),
                Err(_) => {}
            }
        }
        let base = base.ok_or_else(|| match faltas {
            Some(f) => format!("Para gerar o nome, falta preencher na ficha: {}.", f.join(", ")),
            None => "Nenhuma regra de nome do esquema serve para este documento.".into(),
        })?;
        let nome = match Path::new(&arquivo).extension() {
            Some(e) => format!("{base}.{}", e.to_string_lossy()),
            None => base,
        };

        // Pasta: destinos que combinam com a ficha; os que têm condição vêm antes.
        let mut possiveis: Vec<Destino> = destinos(tipo)
            .into_iter()
            .filter(|d| d.quando.iter().all(|(f, v)| tem_valor(valores, f, v)))
            .filter(|d| {
                d.fixos.iter().all(|(f, v)| valor(f).is_none() || tem_valor(valores, f, v))
            })
            .collect();
        if possiveis.iter().any(|d| !d.quando.is_empty()) {
            possiveis.retain(|d| !d.quando.is_empty());
        }
        // Pastas que os valores da ficha indicam para o primeiro nível (ex.: os temas).
        let da_ficha: Vec<String> = self
            .detalhe_da_pasta()
            .map(|d| valores.iter().filter(|(c, _)| *c == d.codigo).map(|(_, v)| valor_para_pasta(v)).collect())
            .unwrap_or_default();
        let outra_pasta = !da_ficha.is_empty()
            && pastas.first().is_some_and(|p| !da_ficha.iter().any(|v| normalizar(v) == normalizar(p)));
        let na_atual = possiveis
            .iter()
            .position(|d| !na_caixa && !outra_pasta && pasta_casa(&d.pasta, &pastas));
        let destino = match (na_atual, possiveis.len()) {
            (Some(i), _) => &possiveis[i],
            (None, 1) => &possiveis[0],
            (None, 0) => {
                return Err(format!("Nenhuma pasta de destino do tipo {} combina com a ficha.", tipo.codigo));
            }
            _ => {
                let mut nomes: Vec<&str> = possiveis
                    .iter()
                    .flat_map(|d| d.fixos.keys())
                    .map(|f| self.detalhe(f).map_or(f.as_str(), |d| d.nome.as_str()))
                    .collect();
                nomes.sort();
                nomes.dedup();
                return Err(format!(
                    "O tipo {} tem mais de uma pasta de destino. Preencha na ficha: {}.",
                    tipo.codigo,
                    nomes.join(", ")
                ));
            }
        };
        let partes: Vec<&str> = destino.pasta.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        let mut subpasta = Vec::new();
        let data_certa =
            valor(data_que_vale).is_none_or(|v| pasta_da_data(&destino.pasta, &pastas, v).is_none());
        let destino_pastas = if na_atual.is_some() && data_certa && partes.contains(&"**") {
            pastas.clone()
        } else {
            let mut saida = Vec::new();
            for (i, p) in partes.iter().enumerate() {
                match *p {
                    "**" => {}
                    // Qualquer nome: mantém a pasta em que já está, ou a pessoa escolhe.
                    PASTA_LIVRE => saida.push(match na_atual {
                        Some(_) => pastas[i].clone(),
                        None => PASTA_LIVRE.into(),
                    }),
                    "{AAAA}" | "{AAAA-MM}" => saida.push(
                        campo(REFERENCIA, Some(p.trim_matches(['{', '}'])))
                            .map_err(|f| format!("Para achar a pasta, falta preencher na ficha: {f}."))?,
                    ),
                    // Subpasta opcional: quem confere se ela existe é a operação, no disco.
                    p if p.starts_with('[') => {
                        if let Some(v) = codigo_na_pasta(p).and_then(valor) {
                            subpasta = self.nomes_do_valor(v);
                        }
                    }
                    p => match codigo_na_pasta(p) {
                        Some(c) => {
                            let nome = self.detalhe(c).map_or(c, |d| d.nome.as_str());
                            let v = da_ficha.first().filter(|v| !v.is_empty()).ok_or_else(|| {
                                format!("Para achar a pasta, falta preencher na ficha: {nome}.")
                            })?;
                            saida.push(v.clone());
                        }
                        None => saida.push(p.to_string()),
                    },
                }
            }
            saida
        };
        if gaveta.is_none() && self.na_caixa(&destino_pastas) {
            return Err(format!("\"{}\" é a caixa de entrada. Escolha outro nome.", destino_pastas[0]));
        }

        // Prova: o nome novo, na pasta nova, precisa ser reconhecido como o mesmo tipo.
        let mut prova: std::path::PathBuf = gaveta.iter().collect();
        prova.extend(&destino_pastas);
        prova.push(&nome);
        let c = self.classificar(&prova);
        if c.situacao != Situacao::NoPadrao || !tem_valor(&c.valores, DETALHE_TIPO, &tipo.codigo) {
            return Err(format!(
                "O nome gerado (\"{nome}\") não segue a regra de nome do gabinete. Confira os valores da ficha."
            ));
        }
        Ok(Proposta { nome, gaveta, pastas: destino_pastas, subpasta })
    }

    /// Detalhe que dá nome às pastas do primeiro nível (ex.: '{tema}\Guias\**' → tema).
    pub fn detalhe_da_pasta(&self) -> Option<&Detalhe> {
        self.esquema
            .tipos
            .iter()
            .flat_map(destinos)
            .find_map(|d| codigo_na_pasta(d.pasta.split(['\\', '/']).next()?).map(str::to_string))
            .and_then(|c| self.detalhe(&c))
    }

    /// As pastas (a partir da raiz) ficam na caixa de entrada ou dentro dela?
    pub fn na_caixa(&self, pastas: &[String]) -> bool {
        self.esquema.caixa_entrada.as_ref().is_some_and(|c| {
            let caixa: Vec<&str> = c.pasta.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
            pastas.len() >= caixa.len()
                && caixa.iter().zip(pastas).all(|(a, b)| normalizar(a) == normalizar(b))
        })
    }

    /// O valor e o outro lado das abreviações dele (LC → Lei Complementar).
    fn nomes_do_valor(&self, valor: &str) -> Vec<String> {
        let mut nomes = vec![valor.to_string()];
        for (sigla, significado) in &self.esquema.abreviacoes {
            if normalizar(sigla) == normalizar(valor) {
                nomes.push(significado.clone());
            } else if normalizar(significado) == normalizar(valor) {
                nomes.push(sigla.clone());
            }
        }
        nomes
    }

    /// Regras de nome que valem para o tipo: a própria dele ou, sem ela, as gerais.
    fn regras_do_tipo(&self, tipo: &str) -> Vec<&RegraNome> {
        let do_tipo = |r: &&RegraNome| r.quando.get(DETALHE_TIPO).is_some_and(|c| c == tipo);
        let proprias: Vec<&RegraNome> = self.esquema.regras.iter().filter(do_tipo).collect();
        if !proprias.is_empty() {
            return proprias;
        }
        self.esquema.regras.iter().filter(|r| !r.quando.contains_key(DETALHE_TIPO)).collect()
    }

    /// Detalhes que decidem o nome e a pasta de um tipo de arquivo, na ordem do esquema, e se
    /// cada um é obrigatório.
    pub fn campos_do_tipo(&self, tipo: &str) -> Vec<(String, bool)> {
        let Some(t) = self.tipo(tipo) else { return Vec::new() };
        let mut campos: BTreeMap<String, bool> = BTreeMap::new();
        let mut anotar = |c: &str, obrigatorio: bool| {
            let o = campos.entry(c.to_string()).or_default();
            *o = *o || obrigatorio;
        };
        for r in self.regras_do_tipo(tipo) {
            let mut opcional = 0usize;
            let mut resto = r.padrao.as_str();
            while let Some(c) = resto.chars().next() {
                resto = &resto[c.len_utf8()..];
                match c {
                    '[' => opcional += 1,
                    ']' => opcional = opcional.saturating_sub(1),
                    '{' => {
                        let (dentro, depois) = resto.split_once('}').unwrap_or((resto, ""));
                        resto = depois;
                        let codigo = dentro.split(':').next().unwrap_or_default().trim();
                        let codigo = match codigo {
                            REFERENCIA => t.data_que_vale.as_deref().unwrap_or("competencia"),
                            outro => outro,
                        };
                        if codigo != DETALHE_GAVETA && codigo != DETALHE_TIPO {
                            anotar(codigo, opcional == 0);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Tipo com mais de um destino: os detalhes que separam um do outro.
        let lista = destinos(t);
        for parte in lista.iter().flat_map(|d| d.pasta.split(['\\', '/'])) {
            if let Some(c) = codigo_na_pasta(parte) {
                anotar(c, !parte.starts_with('['));
            }
        }
        if lista.len() > 1 {
            for d in lista.iter().flat_map(|d| d.quando.keys().chain(d.fixos.keys())) {
                if !t.fixos.contains_key(d) {
                    anotar(d, true);
                }
            }
        }
        self.esquema
            .detalhes
            .iter()
            .filter_map(|d| campos.get(&d.codigo).map(|o| (d.codigo.clone(), *o)))
            .collect()
    }

    /// Formato da data do nome, se o tipo tem periodicidade: (detalhe, "AAAA" ou "AAAA-MM").
    pub fn formato_da_data(&self, tipo: &str) -> Option<(&str, &'static str)> {
        let t = self.tipo(tipo)?;
        Some((t.data_que_vale.as_deref().unwrap_or("competencia"), t.periodicidade?.formato()))
    }

    /// Lê um nome de arquivo que já segue a regra de nome (ex.: baixado com o nome certo).
    /// Devolve o código da gaveta, se o nome tiver, e os valores.
    pub fn ler_nome(&self, arquivo: &str) -> Option<(Option<String>, Vec<(String, String)>)> {
        let base = Path::new(arquivo).file_stem()?.to_string_lossy().into_owned();
        for regra in &self.regras {
            let cfg = &self.esquema.regras[regra.indice];
            let Some(cap) = regra.re.captures(&base) else { continue };
            let lido = |detalhe: &str| {
                let (grupo, _) = regra.campos.iter().find(|(_, d)| d == detalhe)?;
                cap.name(grupo).map(|m| self.canonico(detalhe, m.as_str()))
            };
            // Sem o tipo no nome, a regra é ampla demais para se confiar nela.
            let Some(tipo) = lido(DETALHE_TIPO).or_else(|| cfg.quando.get(DETALHE_TIPO).cloned()) else {
                continue;
            };
            if !self.regras_do_tipo(&tipo).iter().any(|r| r.padrao == cfg.padrao) {
                continue;
            }
            let data = self.tipo(&tipo).and_then(|t| t.data_que_vale.clone());
            let mut valores = vec![(DETALHE_TIPO.to_string(), tipo)];
            for (_, detalhe) in &regra.campos {
                if detalhe == DETALHE_GAVETA || detalhe == DETALHE_TIPO {
                    continue;
                }
                if let Some(v) = lido(detalhe) {
                    let codigo = match detalhe.as_str() {
                        REFERENCIA => data.clone().unwrap_or("competencia".into()),
                        outro => outro.to_string(),
                    };
                    valores.push((codigo, v));
                }
            }
            return Some((lido(DETALHE_GAVETA), valores));
        }
        None
    }

    /// Código da gaveta (ex.: "0123") lido do nome da pasta dela.
    pub fn codigo_gaveta(&self, pasta: &str) -> Option<String> {
        self.gaveta_re.as_ref()?.captures(pasta)?.name("codigo").map(|m| m.as_str().to_string())
    }

    /// Escreve o valor como está na lista do esquema (maiúsculas e acentos), se estiver nela.
    fn canonico(&self, detalhe: &str, valor: &str) -> String {
        let lista: Vec<&String> = if detalhe == DETALHE_TIPO {
            self.esquema.tipos.iter().map(|t| &t.codigo).collect()
        } else {
            self.detalhe(detalhe).map(|f| f.valores.iter().collect()).unwrap_or_default()
        };
        let normal = normalizar(valor);
        lista
            .into_iter()
            .find(|v| normalizar(v) == normal)
            .cloned()
            .unwrap_or_else(|| valor.to_string())
    }
}

/// Pedaço de uma pasta de destino que aceita qualquer nome (ex.: BANCO - CONTA).
pub const PASTA_LIVRE: &str = "{*}";

/// Nome e pasta propostos para um documento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposta {
    pub nome: String,
    /// Pasta da gaveta (se o gabinete tem gavetas). Não muda.
    pub gaveta: Option<String>,
    /// Pastas dentro da gaveta. Pode conter [`PASTA_LIVRE`], que a pessoa escolhe.
    pub pastas: Vec<String>,
    /// Nomes de uma subpasta a usar dentro da última, se ela já existir no disco (ver
    /// [`subpasta_serve`]). Vazio = nenhuma.
    pub subpasta: Vec<String>,
}

/// Código do detalhe num pedaço de pasta: "{tema}" ou "[{especie}]".
fn codigo_na_pasta(parte: &str) -> Option<&str> {
    let p = parte.strip_prefix('[').and_then(|p| p.strip_suffix(']')).unwrap_or(parte);
    let c = p.strip_prefix('{')?.strip_suffix('}')?;
    (!matches!(c, "*" | "AAAA" | "AAAA-MM")).then_some(c)
}

/// Nome de pasta para um valor: numa lista em árvore, só o primeiro nível.
fn valor_para_pasta(valor: &str) -> String {
    texto_para_nome(valor.split('>').next().unwrap_or_default().trim())
}

/// A pasta do disco corresponde a um dos nomes? Aceita o plural e um complemento depois de
/// " - " ("Atos Conjuntos - CGIBS" serve para Ato Conjunto).
pub fn subpasta_serve(pasta: &str, nomes: &[String]) -> bool {
    let singular = |s: &str| -> Vec<String> {
        normalizar(s)
            .split_whitespace()
            .map(|p| match p.strip_suffix("oes") {
                Some(r) => format!("{r}ao"),
                None => p.strip_suffix('s').unwrap_or(p).to_string(),
            })
            .collect()
    };
    let pasta = singular(pasta.split(" - ").next().unwrap_or_default());
    nomes.iter().any(|n| singular(n) == pasta)
}

/// Preenche uma regra de nome. Um trecho opcional `[...]` sem valor sai do nome; os detalhes
/// obrigatórios sem valor são devolvidos no erro.
fn preencher_padrao(
    padrao: &str,
    campo: &impl Fn(&str, Option<&str>) -> Result<String, String>,
) -> Result<String, Vec<String>> {
    let mut saida = String::new();
    let mut faltas = Vec::new();
    // Trechos opcionais abertos: tamanho do nome ao abrir e se algum valor faltou.
    let mut abertos: Vec<(usize, bool)> = Vec::new();
    let mut resto = padrao;
    while let Some(c) = resto.chars().next() {
        resto = &resto[c.len_utf8()..];
        match c {
            '{' => {
                let (dentro, depois) = resto.split_once('}').unwrap_or((resto, ""));
                resto = depois;
                let (detalhe, formato) = match dentro.split_once(':') {
                    Some((d, f)) => (d.trim(), Some(f.trim())),
                    None => (dentro.trim(), None),
                };
                match (campo(detalhe, formato), abertos.last_mut()) {
                    (Ok(v), _) => saida.push_str(&v),
                    (Err(_), Some(aberto)) => aberto.1 = true,
                    (Err(f), None) => faltas.push(f),
                }
            }
            '[' => abertos.push((saida.len(), false)),
            ']' => {
                if let Some((inicio, true)) = abertos.pop() {
                    saida.truncate(inicio);
                }
            }
            outro => saida.push(outro),
        }
    }
    if faltas.is_empty() { Ok(saida) } else { Err(faltas) }
}

/// "2026-11-05" no formato pedido (ex.: AAAA-MM). `None` se a data não chega a esse detalhe.
fn formatar_data(valor: &str, formato: &str) -> Option<String> {
    let tamanho = formato.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let com_traco = match tamanho {
        4 => 4,
        6 => 7,
        _ => 10,
    };
    let inicio = valor.get(..com_traco)?;
    Some(if formato.contains('-') { inicio.to_string() } else { inicio.replace('-', "") })
}

/// Troca o que o Windows não aceita em nome de arquivo por "-".
fn texto_para_nome(s: &str) -> String {
    let limpo: String = s
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    limpo.trim_matches([' ', '.']).to_string()
}

fn excecao(valores: Vec<(String, String)>, motivo: &str) -> Classificacao {
    Classificacao { valores, situacao: Situacao::Excecao, motivo: motivo.to_string() }
}

fn tem_valor(valores: &[(String, String)], detalhe: &str, valor: &str) -> bool {
    valores.iter().any(|(f, v)| f == detalhe && normalizar(v) == normalizar(valor))
}

/// Todos os destinos do tipo (o atalho `pasta` vira um destino sem condições).
fn destinos(t: &TipoArquivo) -> Vec<Destino> {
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
    if let Some(c) = &e.caixa_entrada {
        if let Err(m) = conferir_pasta_entrada(&c.pasta) {
            erros.push(m);
        }
    }
    let mut codigos: HashSet<&str> = HashSet::new();
    for f in &e.detalhes {
        if f.codigo == DETALHE_GAVETA || f.codigo == DETALHE_TIPO || f.codigo == REFERENCIA {
            erros.push(format!("O detalhe \"{}\" é reservado do motor", f.codigo));
        }
        if !codigos.insert(&f.codigo) {
            erros.push(format!("Detalhe repetido: {}", f.codigo));
        }
    }
    let detalhe_existe = |c: &str| c == DETALHE_TIPO || c == DETALHE_GAVETA || codigos.contains(c);

    let mut tipos: HashSet<&str> = HashSet::new();
    for t in &e.tipos {
        if !tipos.insert(&t.codigo) {
            erros.push(format!("Tipo de arquivo repetido: {}", t.codigo));
        }
        if t.pasta.is_none() && t.destino.is_empty() {
            erros.push(format!("O tipo {} não tem pasta de destino", t.codigo));
        }
        for d in destinos(t) {
            let partes: Vec<&str> = d.pasta.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
            for (i, parte) in partes.iter().enumerate() {
                let Some(c) = codigo_na_pasta(parte) else { continue };
                let no_fim = partes[i + 1..].iter().all(|p| *p == "**");
                if !codigos.contains(c) {
                    erros.push(format!("Tipo {}: a pasta usa um detalhe desconhecido \"{c}\"", t.codigo));
                } else if parte.starts_with('[') && !no_fim {
                    erros.push(format!("Tipo {}: a subpasta {parte} só pode ser a última", t.codigo));
                } else if !parte.starts_with('[') && i > 0 {
                    erros.push(format!("Tipo {}: {parte} só pode ser a primeira pasta", t.codigo));
                }
            }
        }
        if let Some(d) = &t.data_que_vale {
            match e.detalhes.iter().find(|f| &f.codigo == d) {
                Some(f) if matches!(f.tipo, TipoDetalhe::Data | TipoDetalhe::Periodo) => {}
                _ => erros.push(format!(
                    "Tipo {}: data_que_vale \"{d}\" precisa ser um detalhe de data ou período",
                    t.codigo
                )),
            }
        }
        let fixos = t.fixos.iter().chain(t.destino.iter().flat_map(|d| d.fixos.iter()));
        let quandos = t.destino.iter().flat_map(|d| d.quando.iter());
        for (f, v) in fixos.chain(quandos) {
            if !detalhe_existe(f) {
                erros.push(format!("Tipo {}: detalhe desconhecido \"{f}\"", t.codigo));
            } else if let Some(fc) = e.detalhes.iter().find(|x| &x.codigo == f) {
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
            if !detalhe_existe(f) {
                erros.push(format!("Regra de nome \"{}\": detalhe desconhecido \"{f}\"", r.padrao));
            }
        }
        if let Some(t) = r.quando.get(DETALHE_TIPO) {
            if !tipos.contains(t.as_str()) {
                erros.push(format!("Regra de nome \"{}\": tipo desconhecido \"{t}\"", r.padrao));
            }
        }
    }
}

/// A caixa de entrada é uma pasta dentro do gabinete, com nome que o Windows aceita.
pub fn conferir_pasta_entrada(pasta: &str) -> Result<(), String> {
    let partes: Vec<&str> = pasta.split(['\\', '/']).collect();
    let ruim = |p: &&str| {
        p.trim().is_empty() || p.trim() != *p || p.ends_with('.') || p.contains(['<', '>', ':', '"', '|', '?', '*'])
    };
    if partes.iter().any(ruim) {
        return Err(format!(
            "Caixa de entrada: \"{pasta}\" não serve. Use o nome de uma pasta dentro do gabinete."
        ));
    }
    Ok(())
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
                let (detalhe, formato) = match dentro.split_once(':') {
                    Some((f, fmt)) => (f.trim().to_string(), Some(fmt.trim().to_string())),
                    None => (dentro.trim().to_string(), None),
                };
                let trecho = trecho_regex(e, &detalhe, formato.as_deref())?;
                let grupo = format!("c{}", campos.len());
                re.push_str(&format!("(?P<{grupo}>{trecho})"));
                campos.push((grupo, detalhe));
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

fn trecho_regex(e: &Esquema, detalhe: &str, formato: Option<&str>) -> Result<String, String> {
    if detalhe == DETALHE_GAVETA {
        return Ok(match e.gaveta.as_ref().and_then(|d| d.digitos_codigo) {
            Some(n) => format!(r"\d{{{n}}}"),
            None => r"[^_]+?".into(),
        });
    }
    if detalhe == DETALHE_TIPO {
        return Ok(alternativas(e.tipos.iter().map(|t| t.codigo.as_str())));
    }
    if detalhe == REFERENCIA {
        return trecho_data(formato.unwrap_or("AAAA-MM"));
    }
    let f = e
        .detalhes
        .iter()
        .find(|f| f.codigo == detalhe)
        .ok_or_else(|| format!("detalhe desconhecido \"{detalhe}\""))?;
    match f.tipo {
        TipoDetalhe::Data | TipoDetalhe::Periodo => {
            trecho_data(formato.unwrap_or(if f.tipo == TipoDetalhe::Data { "AAAA-MM-DD" } else { "AAAA-MM" }))
        }
        TipoDetalhe::Numero => Ok(r"\d+(?:\.\d+)*".into()),
        TipoDetalhe::Texto => Ok(".+?".into()),
        TipoDetalhe::Lista | TipoDetalhe::Hierarquica | TipoDetalhe::Cadastro => {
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
fn aviso_quando_a_raiz_e_uma_gaveta() {
    let e = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
    assert!(e.aviso_raiz(Path::new("/teste/0002 - EXEMPLO UM")).is_some());
    assert!(e.aviso_raiz(Path::new("/teste/PESSOA JURIDICA")).is_none());
    let b = EsquemaCompilado::de_texto(MODELOS[1].2).unwrap();
    assert!(b.aviso_raiz(Path::new("/teste/0002 - EXEMPLO UM")).is_none(), "sem gaveta");
}

#[test]
fn ordem_alfabetica_das_listas() {
    let mut v = vec!["Ébano", "item 10", "abacate", "Item 2", "Zebra", "CNPJ", "ata"];
    ordenar_para_lista(&mut v, |x| x);
    assert_eq!(v, ["abacate", "ata", "CNPJ", "Ébano", "Item 2", "item 10", "Zebra"]);
}

fn compilar_padrao_gaveta(d: &ConfigGaveta) -> Result<Regex, String> {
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

/// As pastas de ano e de mês estão diferentes da data do documento? Devolve a pasta certa.
/// Compara só o que os dois têm: uma data com o ano só não é comparada com o mês da pasta.
fn pasta_da_data(padrao: &str, pastas: &[String], data: &str) -> Option<String> {
    let mut certa = pastas.to_vec();
    let partes = padrao.split(['\\', '/']).filter(|p| !p.is_empty());
    // Depois de "**" ou de uma subpasta opcional, não se sabe qual pasta corresponde a qual.
    for (parte, pasta) in partes.take_while(|p| *p != "**" && !p.starts_with('[')).zip(&mut certa) {
        let tamanho = match parte {
            "{AAAA}" => 4,
            "{AAAA-MM}" => 7,
            _ => continue,
        };
        match (data.get(..tamanho), data.get(..4)) {
            (Some(d), _) => *pasta = d.to_string(),
            (None, Some(ano)) if !pasta.starts_with(ano) => *pasta = ano.to_string(),
            _ => {}
        }
    }
    (certa != pastas).then(|| certa.join("\\"))
}

fn casa_partes(padrao: &[&str], pastas: &[String]) -> bool {
    match padrao.split_first() {
        None => pastas.is_empty(),
        Some((&"**", resto)) => (0..=pastas.len()).any(|i| casa_partes(resto, &pastas[i..])),
        // Subpasta opcional.
        Some((p, resto)) if p.starts_with('[') && codigo_na_pasta(p).is_some() => {
            casa_partes(resto, pastas) || (!pastas.is_empty() && casa_partes(resto, &pastas[1..]))
        }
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
        p if codigo_na_pasta(p).is_some() => true,
        "{AAAA}" => pasta.len() == 4 && so_digitos(pasta),
        "{AAAA-MM}" => {
            pasta.len() == 7
                && pasta.split_once('-').is_some_and(|(ano, mes)| {
                    ano.len() == 4 && so_digitos(ano) && so_digitos(mes) && matches!(mes.parse::<u32>(), Ok(1..=12))
                })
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

    fn proposta(modelo: usize, relativo: &str, valores: &[(&str, &str)]) -> Result<(String, String), String> {
        let e = EsquemaCompilado::de_texto(MODELOS[modelo].2).unwrap();
        let valores: Vec<(String, String)> =
            valores.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let relativo: std::path::PathBuf = relativo.split('/').collect();
        e.propor(&relativo, &valores, None).map(|p| (p.pastas.join("/"), p.nome))
    }

    #[test]
    fn campos_que_decidem_o_nome() {
        let e = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
        let campos = |t: &str| {
            e.campos_do_tipo(t)
                .into_iter()
                .map(|(c, o)| if o { format!("{c}*") } else { c })
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(campos("DAS"), "competencia* documento* anotacoes versao");
        assert_eq!(campos("CNPJ"), "data* documento* anotacoes versao");
        assert_eq!(campos("ESOCIAL"), "natureza* competencia* documento* anotacoes versao");
        assert_eq!(campos("CERTIFICADO-A1"), "validade*");
        assert_eq!(campos("NAO-EXISTE"), "");
    }

    #[test]
    fn le_um_nome_que_ja_segue_a_regra() {
        let e = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
        let ler = |n: &str| {
            e.ler_nome(n).map(|(g, v)| {
                let v: Vec<String> = v.iter().map(|(d, v)| format!("{d}={v}")).collect();
                (g.unwrap_or_default(), v.join(" "))
            })
        };
        assert_eq!(
            ler("2026-11_0123_das_guia_v2.pdf"),
            Some(("0123".into(), "tipo_arquivo=DAS competencia=2026-11 documento=GUIA versao=2".into()))
        );
        assert_eq!(ler("2026-11_0123_CNPJ_RECEB.pdf").unwrap().1, "tipo_arquivo=CNPJ data=2026-11 documento=RECEB");
        assert_eq!(
            ler("0123_CERTIFICADO-A1_VAL-2027-05.pfx").unwrap().1,
            "tipo_arquivo=CERTIFICADO-A1 validade=2027-05"
        );
        assert_eq!(ler("guia baixada.pdf"), None);
        let b = EsquemaCompilado::de_texto(MODELOS[1].2).unwrap();
        assert!(b.ler_nome("Nota - qualquer coisa.pdf").is_none(), "a regra geral não diz o tipo");
    }

    #[test]
    fn caixa_de_entrada_so_dentro_do_gabinete() {
        for ok in ["##01_ENTRADA_GERAL", r"Entrada\Digitalizados"] {
            assert!(conferir_pasta_entrada(ok).is_ok(), "{ok}");
        }
        for ruim in ["", "..", r"..\X", r"C:\X", r"\X", "a/*", " X"] {
            assert!(conferir_pasta_entrada(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn propor_mensal_anual_e_opcionais() {
        let de = "0123 - X/80_ATENDIMENTO/guia baixada.PDF";
        let das = [("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026-11")];
        assert_eq!(
            proposta(0, de, &das).unwrap(),
            ("20_FISCAL/2026/2026-11".into(), "2026-11_0123_DAS_GUIA.PDF".into())
        );
        let mut com_opcionais = das.to_vec();
        com_opcionais.extend([("anotacoes", "FILIAL: 2"), ("versao", "2")]);
        assert_eq!(proposta(0, de, &com_opcionais).unwrap().1, "2026-11_0123_DAS_GUIA_FILIAL- 2_v2.PDF");
        assert_eq!(
            proposta(0, de, &[("tipo_arquivo", "DEFIS"), ("documento", "RECIBO"), ("competencia", "2026")]).unwrap(),
            ("20_FISCAL/2026".into(), "2026_0123_DEFIS_RECIBO.PDF".into())
        );
    }

    #[test]
    fn propor_diz_o_que_falta() {
        let de = "0123 - X/80_ATENDIMENTO/a.pdf";
        assert!(proposta(0, de, &[]).unwrap_err().contains("Tipo de arquivo"));
        let e = proposta(0, de, &[("tipo_arquivo", "DAS")]).unwrap_err();
        assert!(e.contains("Documento") && e.contains("Competência"), "{e}");
        // Guia mensal só com o ano: não há como achar a pasta do mês.
        let e = proposta(0, de, &[("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026")])
            .unwrap_err();
        assert!(e.contains("Competência"), "{e}");
        let e = proposta(0, de, &[("tipo_arquivo", "ESOCIAL"), ("documento", "RECIBO"), ("competencia", "2026-11")])
            .unwrap_err();
        assert!(e.contains("Natureza"), "{e}");
    }

    #[test]
    fn propor_escolhe_o_destino_pela_ficha() {
        let de = "0123 - X/80_ATENDIMENTO/a.pdf";
        let parcel = |doc| {
            proposta(0, de, &[("tipo_arquivo", "PARCEL-RFB"), ("documento", doc), ("competencia", "2026-11")])
                .unwrap()
                .0
        };
        assert_eq!(parcel("GUIA"), "20_FISCAL/2026/2026-11");
        assert_eq!(parcel("RECIBO"), "60_FISCO_CERTIDOES");
        let e = proposta(
            0,
            de,
            &[("tipo_arquivo", "ESOCIAL"), ("documento", "RECIBO"), ("competencia", "2026-11"), ("natureza", "Periódico")],
        );
        assert_eq!(e.unwrap().0, "30_DP_FOLHA/2026/2026-11");
    }

    #[test]
    fn propor_certificado_e_excecoes() {
        assert_eq!(
            proposta(0, "0123 - X/80_ATENDIMENTO/cert.pfx", &[("tipo_arquivo", "CERTIFICADO-A1"), ("validade", "2027-05-10")])
                .unwrap()
                .1,
            "0123_CERTIFICADO-A1_VAL-2027-05.pfx"
        );
        let das = [("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026-11")];
        assert!(proposta(0, "0123 - X/_LEGADO/a.pdf", &das).is_err());
        assert!(proposta(0, "##01_ENTRADA_GERAL/a.pdf", &das).is_err());
        assert!(proposta(0, "a.pdf", &das).is_err());
    }

    #[test]
    fn propor_na_biblioteca_usa_o_tema_e_o_tipo() {
        let v = [("tipo_arquivo", "NORMA"), ("especie", "LC"), ("numero", "214"), ("ano", "2025"), ("titulo", "Reforma")];
        let com = |tema| [&v[..], &[("tema", tema)]].concat();
        // Já está na pasta do tipo: a subpasta fica.
        assert_eq!(
            proposta(1, "Reforma/Legislacao/Federais/lc214.pdf", &com("Reforma")).unwrap(),
            ("Reforma/Legislacao/Federais".into(), "LC-214-2025 - Reforma.pdf".into())
        );
        assert_eq!(proposta(1, "Reforma/lc214.pdf", &com("Reforma")).unwrap().0, "Reforma/Legislação");
        // Tema trocado na ficha: muda de pasta. Tema em árvore: vale o primeiro nível.
        assert_eq!(proposta(1, "Reforma/Legislacao/x.pdf", &com("Holding")).unwrap().0, "Holding/Legislação");
        assert_eq!(proposta(1, "x.pdf", &com("Tributário > Consumo")).unwrap().0, "Tributário/Legislação");
        assert!(proposta(1, "x.pdf", &v).unwrap_err().contains("Tema"));
        let e = bib();
        let campos = e.campos_do_tipo("MANUAL");
        assert_eq!(campos[0], ("tema".to_string(), true));
        let v: Vec<(String, String)> = com("Reforma").iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let p = e.propor(Path::new("x.pdf"), &v, None).unwrap();
        assert_eq!(p.subpasta, ["LC", "Lei Complementar"]);
    }

    #[test]
    fn subpasta_da_especie() {
        let serve = |p: &str, n: &[&str]| subpasta_serve(p, &n.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(serve("Lei Complementar", &["LC", "Lei Complementar"]));
        assert!(serve("Projetos de Lei", &["PL", "Projeto de Lei"]));
        assert!(serve("Atos Conjuntos - CGIBS", &["Ato Conjunto"]));
        assert!(serve("Resoluções", &["Resolução"]));
        assert!(!serve("Lei Complementar", &["Lei"]));
        assert!(!serve("Comunicado Conjunto CGIBS-RFB", &["Ato Conjunto"]));
    }

    #[test]
    fn caixa_de_entrada_nao_e_um_tema() {
        let texto = format!("{}\n[caixa_entrada]\npasta = \"Entrada\"\n", MODELOS[1].2);
        let b = EsquemaCompilado::de_texto(&texto).unwrap();
        let c = b.classificar(&caminho(r"Entrada\Guias\SEBRAE - Guia.pdf"));
        assert_eq!((c.situacao, valor(&c, "tema")), (Situacao::ForaDoLugar, None));
        let v = |tema: &str| -> Vec<(String, String)> {
            [("tipo_arquivo", "MANUAL"), ("fonte", "RFB"), ("titulo", "CBS"), ("tema", tema)]
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .to_vec()
        };
        let de = caminho(r"Entrada\x.pdf");
        assert!(b.propor(&de, &v("entrada"), None).unwrap_err().contains("caixa de entrada"));
        assert_eq!(b.propor(&de, &v("Holding"), None).unwrap().pastas, ["Holding", "Guias"]);
    }

    #[test]
    fn detalhe_na_pasta_so_no_lugar_certo() {
        let com = |p: &str| EsquemaCompilado::de_texto(&MODELOS[1].2.replace(r"{tema}\Guias\**", p)).map(|_| ());
        assert!(com(r"{tema}\Guias").is_ok());
        assert!(com(r"{assunto}\Guias").unwrap_err().contains("desconhecido"));
        assert!(com(r"Guias\{tema}").unwrap_err().contains("primeira"));
        assert!(com(r"{tema}\[{especie}]\Guias").unwrap_err().contains("última"));
    }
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
    fn valor<'a>(c: &'a Classificacao, detalhe: &str) -> Option<&'a str> {
        c.valores.iter().find(|(f, _)| f == detalhe).map(|(_, v)| v.as_str())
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
        assert_eq!(valor(&c, "gaveta"), Some("0123 - EMPRESA EXEMPLO"));
        assert_eq!(valor(&c, "tipo_arquivo"), Some("DAS"));
        assert_eq!(valor(&c, "competencia"), Some("2026-11"));
        assert_eq!(valor(&c, "documento"), Some("GUIA"));
        assert_eq!(valor(&c, "natureza"), Some("Periódico"));
    }

    #[test]
    fn pj_versao_e_detalhe() {
        let p = pj();
        let c = p.classificar(&caminho(r"0123 - X\20_FISCAL\2026\2026-11\2026-11_0123_DCTFWEB_RECIBO_v2.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "versao"), Some("2"));
        assert_eq!(valor(&c, "anotacoes"), None);

        let c = p.classificar(&caminho(
            r"0123 - X\40_BANCOS\ITAU - 56789\2026\2026-10_0123_EXTRATO_RECEB_ITAU-56789-ULT-20261002.ofx",
        ));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "anotacoes"), Some("ITAU-56789-ULT-20261002"));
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
        assert_eq!(valor(&c, "anotacoes"), Some("3A-ALTERACAO"));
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
    fn tipo_anual_nao_leva_o_mes() {
        let e = pj();
        let r = e.classificar(&caminho(r"0123 - X\10_CONTABIL\2026\2026-11_0123_ECD_RECIBO.pdf"));
        assert_eq!((r.situacao, r.motivo.as_str()), (Situacao::ForaDoPadrao, "ECD é anual: no nome, a data deve ser AAAA"));
        let r = e.classificar(&caminho(r"0123 - X\10_CONTABIL\2026\2026_0123_ECD_RECIBO.pdf"));
        assert_eq!(r.situacao, Situacao::NoPadrao, "{}", r.motivo);
        let com = |data| [("tipo_arquivo", "DIMOB"), ("documento", "RECIBO"), ("competencia", data)];
        assert!(proposta(0, "0123 - X/a.pdf", &com("2025-12")).unwrap_err().contains("anual"));
        assert_eq!(
            proposta(0, "0123 - X/a.pdf", &com("2025")).unwrap(),
            ("20_FISCAL/2025".into(), "2025_0123_DIMOB_RECIBO.pdf".into())
        );
        assert_eq!(e.formato_da_data("ECF"), Some(("competencia", "AAAA")));
        assert_eq!(e.formato_da_data("DAS"), None);
    }

    #[test]
    fn ano_e_mes_da_pasta_conferem_com_a_data() {
        let e = pj();
        let c = |p: &str| e.classificar(&caminho(&format!(r"0123 - X\{p}")));
        let r = c(r"20_FISCAL\2026\2026-10\2026-11_0123_DAS_GUIA.pdf");
        assert_eq!(r.situacao, Situacao::ForaDoLugar);
        assert_eq!(r.motivo, r"Competência 2026-11: deveria estar em 20_FISCAL\2026\2026-11");
        assert_eq!(valor(&r, "competencia"), Some("2026-11"), "a ficha continua preenchida");
        assert_eq!(c(r"20_FISCAL\2026\2026-11\2026-11_0123_DAS_GUIA.pdf").situacao, Situacao::NoPadrao);
        assert_eq!(c(r"20_FISCAL\2025\2026-11\2026-11_0123_DAS_GUIA.pdf").situacao, Situacao::ForaDoLugar);
        // Pasta só de ano: o mês do nome não importa. A pasta livre (banco) fica como está.
        assert_eq!(c(r"40_BANCOS\ITAU - 1\2026\2026-10_0123_EXTRATO_RECEB.ofx").situacao, Situacao::NoPadrao);
        assert!(c(r"40_BANCOS\ITAU - 1\2025\2026-10_0123_EXTRATO_RECEB.ofx").motivo.ends_with(r"40_BANCOS\ITAU - 1\2026"));
        // Só o ano no nome: não se compara com o mês da pasta.
        assert_eq!(c(r"20_FISCAL\2026\2026-11\2026_0123_DAS_GUIA.pdf").situacao, Situacao::NoPadrao);
        assert_eq!(c(r"20_FISCAL\2025\2025-11\2026_0123_DAS_GUIA.pdf").situacao, Situacao::ForaDoLugar);
        // Renomear e mover propõe a pasta que o motivo indica.
        let v = [("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026-11")];
        let p = proposta(0, "0123 - X/20_FISCAL/2026/2026-10/2026-11_0123_DAS_GUIA.pdf", &v).unwrap();
        assert_eq!(p.0, "20_FISCAL/2026/2026-11");
        // Nome de pasta com acento no lugar do mês não interrompe a leitura.
        assert!(!pasta_casa("{AAAA-MM}", &["NOTÍAS".into()]));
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
        assert_eq!(valor(&c, "tipo_arquivo"), None); // a pasta tem vários tipos possíveis
    }

    #[test]
    fn pj_excecoes() {
        let p = pj();
        for (c, trecho) in [
            (r"0123 - X\_LEGADO\2023\qualquer coisa.pdf", "Legado"),
            (r"0123 - X\20_FISCAL\2026\2026-11\NFE\35261112345678000199550010000012341000012345.xml", "XML"),
            (r"##01_ENTRADA_GERAL\scan001.pdf", "especial"),
            (r"EXEMPLO UM\_LEGADO\README.md", "gaveta"),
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
        let c = b.classificar(&caminho(r"Reforma\Legislação\Lei Complementar\LC-214-2025 - Reforma Tributaria do Consumo.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "tipo_arquivo"), Some("NORMA"));
        assert_eq!(valor(&c, "tema"), Some("Reforma"));
        assert_eq!(valor(&c, "especie"), Some("LC"));
        assert_eq!(valor(&c, "numero"), Some("214"));
        assert_eq!(valor(&c, "ano"), Some("2025"));
        assert_eq!(valor(&c, "titulo"), Some("Reforma Tributaria do Consumo"));

        let c = b.classificar(&caminho(r"Reforma\Legislação\IN-RFB-2237-2024 - DCTFWeb e MIT.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "orgao"), Some("RFB"));

        let c = b.classificar(&caminho(r"Reforma\Legislação\Resolucao-CGSN-140-2018 - Simples.pdf"));
        assert_eq!(valor(&c, "especie"), Some("Resolução"));

        // Norma com nome de "demais materiais" não vale: a norma tem regra própria.
        let c = b.classificar(&caminho(r"Reforma\Legislação\SEBRAE - Guia.pdf"));
        assert_eq!(c.situacao, Situacao::ForaDoPadrao);

        let c = b.classificar(&caminho(r"Reforma\Cartilhas\SEBRAE - Guia do MEI.pdf"));
        assert_eq!(c.situacao, Situacao::NoPadrao, "{}", c.motivo);
        assert_eq!(valor(&c, "fonte"), Some("SEBRAE"));
        assert_eq!(valor(&c, "tipo_arquivo"), Some("CARTILHA"));
    }

    #[test]
    fn esquema_com_erro_explica_o_problema() {
        let texto = r#"
            [gabinete]
            codigo = "x"
            nome = "X"
            versao_esquema = 1
            [[tipo_arquivo]]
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
