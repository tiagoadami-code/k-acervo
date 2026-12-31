//! Cadastro das gavetas: os identificadores de cada uma (CNPJ, CPF ou outro), que dizem de quem
//! é um documento quando aparecem no texto dele.
//!
//! Fica na raiz do gabinete, em `k-acervo.gavetas.toml`, e viaja com as pastas. O tipo do
//! identificador vem do esquema (`identificador`, em `[gaveta]`). Cada gaveta é reconhecida pelo
//! código do nome da pasta ou, se o gabinete não usa código, pelo nome inteiro. Uma gaveta pode
//! ter mais de um identificador (filiais); um identificador é de uma gaveta só.

use crate::cadastro::{guardar_copia, versao_do_texto};
use crate::conteudo::decodificar;
use crate::esquema::{EsquemaCompilado, Identificador, normalizar};
use serde::{Deserialize, Serialize};
use std::path::Path;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table};

pub const ARQUIVO_GAVETAS: &str = "k-acervo.gavetas.toml";

const CABECALHO: &str = "# Cadastro das gavetas deste gabinete — K-Acervo\n\
# Os identificadores (CNPJ, CPF...) dizem de quem é um documento. Prefira editar pela tela\n\
# \"Cadastro das gavetas\" do app. Linhas começadas por # são comentários.\n";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registro {
    /// Código da gaveta (ex.: "0123") ou, sem código, o nome da pasta.
    pub gaveta: String,
    #[serde(default)]
    pub identificadores: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Arquivo {
    #[serde(default)]
    gaveta: Vec<Registro>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GavetaCadastro {
    pub gaveta: String,
    /// Nome da pasta; vazio = está no cadastro, mas a pasta não existe (mais).
    pub pasta: String,
    pub identificadores: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Cadastro {
    pub gabinete: String,
    /// Nome da gaveta no esquema (ex.: "Cliente").
    pub nome_gaveta: String,
    /// `None` = o esquema ainda não diz qual é o identificador.
    pub identificador: Option<Identificador>,
    pub versao: String,
    pub gavetas: Vec<GavetaCadastro>,
}

/// Uma linha da lista importada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Linha {
    pub gaveta: String,
    pub nome: String,
    pub identificador: String,
    /// Por que não dá para usar a linha (ex.: não há pasta para o código).
    pub problema: Option<String>,
}

fn ler_texto(raiz: &Path) -> Result<String, String> {
    match std::fs::read_to_string(raiz.join(ARQUIVO_GAVETAS)) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("Não foi possível ler {ARQUIVO_GAVETAS}: {e}")),
    }
}

fn registros(texto: &str) -> Result<Vec<Registro>, String> {
    toml::from_str::<Arquivo>(texto)
        .map(|a| a.gaveta)
        .map_err(|e| format!("Erro no arquivo {ARQUIVO_GAVETAS}: {e}"))
}

/// Pastas das gavetas (sem as especiais), com a chave de cada uma no cadastro.
fn pastas(raiz: &Path, esquema: &EsquemaCompilado) -> Vec<(String, String)> {
    let mut lista: Vec<(String, String)> = std::fs::read_dir(raiz)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| esquema.tipo_pasta_gaveta(n) == "gaveta")
        .map(|n| (esquema.codigo_gaveta(&n).unwrap_or_else(|| n.clone()), n))
        .collect();
    lista.sort_by_cached_key(|(_, n)| normalizar(n));
    // Duas pastas com o mesmo código contam como uma gaveta só.
    let mut vistas: Vec<String> = Vec::new();
    lista.retain(|(c, _)| {
        let nova = !vistas.contains(c);
        vistas.push(c.clone());
        nova
    });
    lista
}

pub fn ler(raiz: &Path, esquema: &EsquemaCompilado) -> Result<Cadastro, String> {
    let config = esquema.esquema.gaveta.as_ref().ok_or("Este gabinete não tem gavetas.")?;
    let texto = ler_texto(raiz)?;
    let mut gravados = registros(&texto)?;
    let mut gavetas: Vec<GavetaCadastro> = pastas(raiz, esquema)
        .into_iter()
        .map(|(gaveta, pasta)| {
            let i = gravados.iter().position(|r| r.gaveta == gaveta);
            let identificadores = i.map(|i| gravados.remove(i).identificadores).unwrap_or_default();
            GavetaCadastro { gaveta, pasta, identificadores }
        })
        .collect();
    gavetas.extend(gravados.into_iter().map(|r| GavetaCadastro {
        gaveta: r.gaveta,
        pasta: String::new(),
        identificadores: r.identificadores,
    }));
    Ok(Cadastro {
        gabinete: esquema.nome().to_string(),
        nome_gaveta: config.nome.clone(),
        identificador: config.identificador,
        versao: versao_do_texto(&texto),
        gavetas,
    })
}

/// Grava os identificadores, mantendo os comentários do arquivo e guardando a versão anterior.
pub fn salvar(
    raiz: &Path,
    esquema: &EsquemaCompilado,
    copias: &Path,
    versao: &str,
    novos: &[Registro],
) -> Result<(), String> {
    let tipo = esquema
        .esquema
        .gaveta
        .as_ref()
        .and_then(|g| g.identificador)
        .ok_or("O esquema não diz qual é o identificador das gavetas.")?;
    let texto = ler_texto(raiz)?;
    if versao_do_texto(&texto) != versao {
        return Err("O cadastro das gavetas foi alterado fora desta tela. Feche e abra de novo.".into());
    }
    registros(&texto)?;
    let novos = conferir(tipo, novos)?;

    let mut doc: DocumentMut =
        texto.parse().map_err(|e| format!("Erro no arquivo {ARQUIVO_GAVETAS}: {e}"))?;
    if texto.is_empty() {
        doc.decor_mut().set_prefix(CABECALHO);
    }
    if doc.get("gaveta").is_none() {
        doc.insert("gaveta", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    let tabelas = doc["gaveta"].as_array_of_tables_mut().ok_or("Erro no arquivo de gavetas")?;
    tabelas.retain(|t| {
        let g = t.get("gaveta").and_then(Item::as_str).unwrap_or_default();
        novos.iter().any(|r| r.gaveta == g)
    });
    for r in &novos {
        let lista = toml_edit::value(r.identificadores.iter().collect::<toml_edit::Array>());
        let existente = tabelas
            .iter_mut()
            .find(|t| t.get("gaveta").and_then(Item::as_str) == Some(r.gaveta.as_str()));
        match existente {
            Some(t) => {
                t.insert("identificadores", lista);
            }
            None => {
                let mut t = Table::new();
                t.insert("gaveta", toml_edit::value(r.gaveta.as_str()));
                t.insert("identificadores", lista);
                tabelas.push(t);
            }
        }
    }
    let mut novo = doc.to_string();
    // Um arquivo só com o cabeçalho não guarda o prefixo do documento em todos os casos.
    if texto.is_empty() && !novo.starts_with('#') {
        novo = format!("{CABECALHO}{novo}");
    }
    if registros(&novo)?.len() != novos.len() {
        return Err("Não foi possível montar o arquivo das gavetas. Nada foi gravado.".into());
    }
    if !texto.is_empty() {
        guardar_copia(raiz, copias, &texto, ".toml")?;
    }
    std::fs::write(raiz.join(ARQUIVO_GAVETAS), novo)
        .map_err(|e| format!("Não foi possível gravar {ARQUIVO_GAVETAS}: {e}"))
}

/// Confere e formata tudo; as gavetas sem identificador ficam de fora.
fn conferir(tipo: Identificador, novos: &[Registro]) -> Result<Vec<Registro>, String> {
    let mut erros: Vec<String> = Vec::new();
    let mut donos: Vec<(String, String)> = Vec::new();
    let mut saida = Vec::new();
    for r in novos {
        let mut lista: Vec<String> = Vec::new();
        for v in r.identificadores.iter().filter(|v| !v.trim().is_empty()) {
            match validar(tipo, v) {
                Ok(v) if lista.contains(&v) => {}
                Ok(v) => match donos.iter().find(|(d, _)| *d == v) {
                    Some((_, dono)) => erros.push(format!("{v} está em duas gavetas: {dono} e {}", r.gaveta)),
                    None => {
                        donos.push((v.clone(), r.gaveta.clone()));
                        lista.push(v);
                    }
                },
                Err(e) => erros.push(format!("{}: {e}", r.gaveta)),
            }
        }
        if !lista.is_empty() {
            saida.push(Registro { gaveta: r.gaveta.clone(), identificadores: lista });
        }
    }
    if erros.is_empty() { Ok(saida) } else { Err(format!("Corrija antes de salvar:\n- {}", erros.join("\n- "))) }
}

/// Confere o identificador e devolve-o escrito do modo usual (12.345.678/0001-95).
pub fn validar(tipo: Identificador, texto: &str) -> Result<String, String> {
    let texto = texto.trim();
    let limpo: String =
        texto.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    let erro = |nome: &str| Err(format!("\"{texto}\" não é um {nome} válido"));
    match tipo {
        Identificador::Cnpj => {
            // O Excel tira os zeros à esquerda.
            let c = if limpo.len() >= 11 { format!("{limpo:0>14}") } else { limpo };
            if !cnpj_valido(&c) {
                return erro("CNPJ");
            }
            Ok(format!("{}.{}.{}/{}-{}", &c[..2], &c[2..5], &c[5..8], &c[8..12], &c[12..]))
        }
        Identificador::Cpf => {
            let c = if limpo.len() >= 8 { format!("{limpo:0>11}") } else { limpo };
            if !cpf_valido(&c) {
                return erro("CPF");
            }
            Ok(format!("{}.{}.{}-{}", &c[..3], &c[3..6], &c[6..9], &c[9..]))
        }
        Identificador::Outro if limpo.len() < 4 => {
            Err(format!("\"{texto}\" é curto demais: use ao menos 4 letras ou números"))
        }
        Identificador::Outro => Ok(texto.to_string()),
    }
}

/// Resto da divisão por 11 da soma com pesos, na forma dos dígitos verificadores.
fn digito(caracteres: &[u8], pesos: impl Iterator<Item = u32>) -> u8 {
    let soma: u32 = caracteres.iter().zip(pesos).map(|(c, p)| u32::from(c - b'0') * p).sum();
    match soma % 11 {
        0 | 1 => b'0',
        r => b'0' + (11 - r) as u8,
    }
}

/// CNPJ de 14 posições. As 12 primeiras podem ter letras (formato em vigor desde 2026): cada
/// letra vale o código dela na tabela ASCII menos 48, como os números.
pub fn cnpj_valido(c: &str) -> bool {
    let b = c.as_bytes();
    let repetido = b.iter().all(|x| Some(x) == b.first());
    if b.len() != 14
        || repetido
        || !b.iter().all(|x| x.is_ascii_digit() || x.is_ascii_uppercase())
        || !b[12..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let pesos = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    digito(&b[..12], pesos[1..].iter().copied()) == b[12] && digito(&b[..13], pesos.iter().copied()) == b[13]
}

pub fn cpf_valido(c: &str) -> bool {
    let b = c.as_bytes();
    b.len() == 11
        && b.iter().all(u8::is_ascii_digit)
        && !b.iter().all(|x| *x == b[0])
        && digito(&b[..9], (2..=10).rev()) == b[9]
        && digito(&b[..10], (2..=11).rev()) == b[10]
}

/// Lê uma lista exportada (ex.: relação de empresas do Calima, em CSV): precisa das colunas do
/// código e do identificador. Só lê: quem junta ao cadastro e salva é a pessoa, na tela.
pub fn importar(raiz: &Path, esquema: &EsquemaCompilado, bytes: &[u8]) -> Result<Vec<Linha>, String> {
    let config = esquema.esquema.gaveta.as_ref().ok_or("Este gabinete não tem gavetas.")?;
    let tipo = config.identificador.ok_or("O esquema não diz qual é o identificador das gavetas.")?;
    let texto = decodificar(bytes);
    let texto = texto.trim_start_matches('\u{feff}');
    let primeira = texto.lines().next().unwrap_or_default();
    let separador = [';', '\t', ','].into_iter().max_by_key(|s| (primeira.matches(*s).count(), *s == ';'));
    let mut linhas = linhas_csv(texto, separador.unwrap_or(';')).into_iter();
    let titulos: Vec<String> =
        linhas.next().unwrap_or_default().iter().map(|t| normalizar(t.trim())).collect();
    let coluna = |nomes: &[&str]| {
        nomes.iter().find_map(|n| titulos.iter().position(|t| t == n)).or_else(|| {
            nomes.iter().find_map(|n| titulos.iter().position(|t| t.contains(n)))
        })
    };
    let nome_id = match tipo {
        Identificador::Cnpj => "cnpj",
        Identificador::Cpf => "cpf",
        Identificador::Outro => "identificador",
    };
    let (Some(c_codigo), Some(c_id)) = (coluna(&["codigo", "cod", "gaveta"]), coluna(&[nome_id])) else {
        return Err(format!(
            "A lista precisa ter as colunas \"Código\" e \"{}\" na primeira linha.",
            nome_id.to_uppercase()
        ));
    };
    let c_nome = coluna(&["razao social", "nome"]);
    let pastas = pastas(raiz, esquema);
    let campo = |l: &[String], i: usize| l.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
    Ok(linhas
        .filter(|l| l.iter().any(|c| !c.trim().is_empty()))
        .map(|l| {
            let mut gaveta = campo(&l, c_codigo);
            if gaveta.chars().all(|c| c.is_ascii_digit()) {
                let digitos = config.digitos_codigo.unwrap_or(0);
                gaveta = format!("{gaveta:0>digitos$}");
            }
            let bruto = campo(&l, c_id);
            let valido = validar(tipo, &bruto);
            let problema = if bruto.is_empty() {
                Some(format!("Sem {}", nome_id.to_uppercase()))
            } else if let Err(e) = &valido {
                Some(e.clone())
            } else if !pastas.iter().any(|(c, _)| *c == gaveta) {
                Some("Não há pasta com este código no gabinete".into())
            } else {
                None
            };
            Linha {
                gaveta,
                nome: c_nome.map(|i| campo(&l, i)).unwrap_or_default(),
                identificador: valido.unwrap_or(bruto),
                problema,
            }
        })
        .collect())
}

/// Linhas e colunas de um CSV, com campos entre aspas (e "" para uma aspa dentro deles).
fn linhas_csv(texto: &str, separador: char) -> Vec<Vec<String>> {
    let mut linhas = Vec::new();
    let mut linha: Vec<String> = Vec::new();
    let mut campo = String::new();
    let mut aspas = false;
    let mut letras = texto.chars().peekable();
    while let Some(c) = letras.next() {
        match c {
            '"' if aspas && letras.peek() == Some(&'"') => {
                campo.push('"');
                letras.next();
            }
            '"' if aspas => aspas = false,
            '"' if campo.is_empty() => aspas = true,
            c if c == separador && !aspas => linha.push(std::mem::take(&mut campo)),
            '\r' if !aspas => {}
            '\n' if !aspas => {
                linha.push(std::mem::take(&mut campo));
                linhas.push(std::mem::take(&mut linha));
            }
            c => campo.push(c),
        }
    }
    if !campo.is_empty() || !linha.is_empty() {
        linha.push(campo);
        linhas.push(linha);
    }
    linhas
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::esquema::MODELOS;

    // Números fictícios, com os dígitos verificadores certos.
    const A: &str = "11.222.333/0001-81";
    const B: &str = "12.345.678/0001-95";

    fn preparar() -> (tempfile::TempDir, tempfile::TempDir, EsquemaCompilado) {
        let raiz = tempfile::tempdir().unwrap();
        for p in ["0001 - ALFA", "0002 - BETA", "##01_ENTRADA_GERAL", "SEM CODIGO"] {
            std::fs::create_dir(raiz.path().join(p)).unwrap();
        }
        (raiz, tempfile::tempdir().unwrap(), EsquemaCompilado::de_texto(MODELOS[0].2).unwrap())
    }

    fn registro(gaveta: &str, ids: &[&str]) -> Registro {
        Registro { gaveta: gaveta.into(), identificadores: ids.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn valida_e_formata() {
        let cnpj = |t: &str| validar(Identificador::Cnpj, t);
        assert_eq!(cnpj("11222333000181").unwrap(), A);
        assert_eq!(cnpj("12.abc.345/01de-35").unwrap(), "12.ABC.345/01DE-35", "CNPJ com letras");
        assert!(cnpj("11.222.333/0001-82").is_err());
        assert!(cnpj("00.000.000/0000-00").is_err() && cnpj("").is_err() && cnpj("Ação").is_err());
        assert_eq!(cnpj("191").ok(), None);
        assert_eq!(cnpj("191000000100").ok(), None);
        let cpf = |t: &str| validar(Identificador::Cpf, t);
        assert_eq!(cpf("52998224725").unwrap(), "529.982.247-25");
        assert!(cpf("529.982.247-24").is_err() && cpf("111.111.111-11").is_err());
        assert!(validar(Identificador::Outro, "ab").is_err());
        assert_eq!(validar(Identificador::Outro, " Curso 12 ").unwrap(), "Curso 12");
    }

    #[test]
    fn salva_mantem_comentarios_e_recusa_repetido() {
        let (raiz, copias, e) = preparar();
        let c = ler(raiz.path(), &e).unwrap();
        assert_eq!(c.gavetas.iter().map(|g| g.gaveta.as_str()).collect::<Vec<_>>(), ["0001", "0002"]);
        let salvar = |v: &str, r: &[Registro]| salvar(raiz.path(), &e, copias.path(), v, r);
        assert!(salvar(&c.versao, &[registro("0001", &[A]), registro("0002", &[A])]).unwrap_err().contains("duas gavetas"));
        assert!(!raiz.path().join(ARQUIVO_GAVETAS).exists());
        salvar(&c.versao, &[registro("0001", &["11222333000181", A]), registro("0002", &[""])]).unwrap();
        let arquivo = raiz.path().join(ARQUIVO_GAVETAS);
        let texto = std::fs::read_to_string(&arquivo).unwrap();
        assert!(texto.starts_with("# Cadastro das gavetas"), "{texto}");
        assert!(texto.contains(&format!("[[gaveta]]\ngaveta = \"0001\"\nidentificadores = [\"{A}\"]")), "{texto}");
        assert!(salvar(&c.versao, &[]).unwrap_err().contains("fora desta tela"));

        std::fs::write(&arquivo, texto.replace("[[gaveta]]", "# matriz\n[[gaveta]]")).unwrap();
        let c = ler(raiz.path(), &e).unwrap();
        assert_eq!(c.gavetas[0].identificadores, [A]);
        salvar(&c.versao, &[registro("0001", &[A]), registro("0002", &[B])]).unwrap();
        let texto = std::fs::read_to_string(&arquivo).unwrap();
        assert!(texto.contains("# matriz\n") && texto.contains(B), "{texto}");
        assert_eq!(std::fs::read_dir(copias.path()).unwrap().count(), 1, "a versão anterior foi guardada");

        // Gaveta cuja pasta sumiu continua visível no cadastro.
        std::fs::remove_dir(raiz.path().join("0002 - BETA")).unwrap();
        let c = ler(raiz.path(), &e).unwrap();
        assert_eq!((c.gavetas[1].gaveta.as_str(), c.gavetas[1].pasta.as_str()), ("0002", ""));
    }

    #[test]
    fn importa_a_lista_do_sistema_contabil() {
        let (raiz, _c, e) = preparar();
        let csv = "Código;Razão social;Nome fantasia;CNPJ;CPF\r\n\
                   \"1\";\"ALFA; \"\"X\"\" LTDA\";\"\";\"11.222.333/0001-81\";\"\"\r\n\
                   \"2\";\"BETA\";\"\";\"12.345.678/0001-90\";\"\"\r\n\
                   \"1000\";\"GAMA\";\"\";\"12.345.678/0001-95\";\"\"\r\n";
        let l = importar(raiz.path(), &e, csv.as_bytes()).unwrap();
        assert_eq!(
            l[0],
            Linha { gaveta: "0001".into(), nome: "ALFA; \"X\" LTDA".into(), identificador: A.into(), problema: None }
        );
        assert!(l[1].problema.as_ref().unwrap().contains("não é um CNPJ válido"));
        assert!(l[2].problema.as_ref().unwrap().contains("Não há pasta"));
        assert_eq!(l.len(), 3);
        // Windows-1252, separado por vírgula.
        let l = importar(raiz.path(), &e, b"C\xf3digo,CNPJ\n0002,12345678000195\n").unwrap();
        assert_eq!((l[0].gaveta.as_str(), l[0].identificador.as_str(), &l[0].problema), ("0002", B, &None));
        assert!(importar(raiz.path(), &e, b"a;b\n1;2\n").is_err());
    }
}
