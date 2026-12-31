//! Esquemas gravados antes da versão 0.18.0 usam os nomes antigos nas chaves (`acervo`,
//! `dossie`, `faceta`, `tipo_documento`). Aqui o texto é traduzido para os nomes atuais ao ser
//! lido, mantendo comentários e formato. O arquivo na pasta só muda quando a pessoa salva o
//! Cadastro do esquema (com a prévia e a confirmação de sempre).

use regex::Regex;
use std::borrow::Cow;
use toml_edit::{DocumentMut, Item, Key, Table, TableLike, Value};

/// Código de detalhe: antigo → atual. Vale tudo de uma vez (`tipo_arquivo` e `detalhe` eram
/// códigos do esquema Clientes PJ e hoje são nomes do motor).
fn codigo_atual(antigo: &str) -> &str {
    match antigo {
        "dossie" => "gaveta",
        "tipo_documento" => "tipo_arquivo",
        "tipo_arquivo" => "documento",
        "detalhe" => "anotacoes",
        outro => outro,
    }
}

/// O texto do esquema com os nomes atuais. Um esquema já atual volta igual.
pub fn atualizar(texto: &str) -> Result<Cow<'_, str>, String> {
    // Texto com erro de escrita segue como está: quem o lê em seguida explica o erro.
    let Ok(mut doc) = texto.parse::<DocumentMut>() else { return Ok(Cow::Borrowed(texto)) };
    if !doc.contains_key("acervo") {
        return Ok(Cow::Borrowed(texto));
    }

    for f in tabelas(&mut doc, "faceta") {
        // Os dois detalhes de Clientes PJ que se confundiam com os nomes novos também mudam na
        // tela, se a pessoa não escolheu outro nome para eles.
        let nome = match f.get("codigo").and_then(Item::as_str) {
            Some("tipo_arquivo") => Some(("Tipo do arquivo", "Documento")),
            Some("detalhe") => Some(("Detalhe", "Anotações")),
            _ => None,
        };
        if let Some((antigo, atual)) = nome {
            trocar_texto(f, "nome", |n| if n == antigo { atual } else { n }.to_string());
        }
        trocar_texto(f, "codigo", |c| codigo_atual(c).to_string());
    }
    for t in tabelas(&mut doc, "tipo_documento") {
        trocar_texto(t, "data_que_vale", |c| codigo_atual(c).to_string());
        trocar_codigos(t.get_mut("fixos"));
        if let Some(destinos) = t.get_mut("destino").and_then(Item::as_array_of_tables_mut) {
            for d in destinos.iter_mut() {
                trocar_codigos(d.get_mut("fixos"));
                trocar_codigos(d.get_mut("quando"));
            }
        }
    }
    let campo = Regex::new(r"\{\s*(\w+)\s*(:[^}]*)?\}").map_err(|e| e.to_string())?;
    for r in tabelas(&mut doc, "regra_nome") {
        trocar_codigos(r.get_mut("quando"));
        trocar_texto(r, "padrao", |p| {
            campo
                .replace_all(p, |c: &regex::Captures| {
                    format!("{{{}{}}}", codigo_atual(&c[1]), c.get(2).map_or("", |m| m.as_str()))
                })
                .into_owned()
        });
    }
    for (antiga, nova) in [
        ("acervo", "gabinete"),
        ("dossie", "gaveta"),
        ("faceta", "detalhe"),
        ("tipo_documento", "tipo_arquivo"),
    ] {
        if doc.contains_key(antiga) && doc.contains_key(nova) {
            return Err(format!(
                "O arquivo de esquema mistura o nome antigo \"{antiga}\" e o novo \"{nova}\": use só o novo."
            ));
        }
        // A posição no arquivo fica guardada na própria tabela: a ordem não muda.
        if let Some(item) = doc.remove(antiga) {
            doc.insert(nova, item);
        }
    }
    Ok(Cow::Owned(doc.to_string()))
}

fn tabelas<'a>(doc: &'a mut DocumentMut, nome: &str) -> impl Iterator<Item = &'a mut Table> {
    doc.get_mut(nome).and_then(Item::as_array_of_tables_mut).into_iter().flat_map(|a| a.iter_mut())
}

/// Troca o texto de uma chave, mantendo o comentário ao lado.
fn trocar_texto(t: &mut Table, chave: &str, troca: impl Fn(&str) -> String) {
    let Some(valor) = t.get_mut(chave).and_then(Item::as_value_mut) else { return };
    let Some(antes) = valor.as_str() else { return };
    let depois = troca(antes);
    if depois != antes {
        let mut novo = Value::from(depois);
        *novo.decor_mut() = valor.decor().clone();
        *valor = novo;
    }
}

/// Troca os códigos usados como chaves em `quando` e `fixos`, na mesma ordem.
fn trocar_codigos(item: Option<&mut Item>) {
    let Some(t) = item.and_then(Item::as_table_like_mut) else { return };
    let chaves: Vec<String> = t.iter().map(|(k, _)| k.to_string()).collect();
    if chaves.iter().all(|k| codigo_atual(k) == k) {
        return;
    }
    let itens: Vec<(String, Item)> =
        chaves.into_iter().filter_map(|k| t.remove(&k).map(|i| (k, i))).collect();
    for (k, i) in itens {
        TableLike::insert(t, Key::new(codigo_atual(&k)).get(), i);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::esquema::{EsquemaCompilado, MODELOS, Situacao};
    use std::path::Path;

    const PJ: &str = include_str!("../testes/clientes_pj_nomes_antigos.toml");
    const BIBLIOTECA: &str = include_str!("../testes/biblioteca_nomes_antigos.toml");

    fn sem_comentarios(t: &str) -> Vec<String> {
        t.lines().filter(|l| !l.trim_start().starts_with('#')).map(|l| l.trim_end().to_string()).collect()
    }

    /// Tira do modelo o que entrou na versão 2 (0.24.0).
    fn sem_novidades(texto: &str) -> String {
        let linhas = texto.lines().filter(|l| !l.starts_with("identificador =") && !l.starts_with("periodicidade ="));
        linhas.map(|l| format!("{l}\n")).collect::<String>().replace("versao_esquema = 2", "versao_esquema = 1")
    }

    #[test]
    fn modelos_antigos_viram_os_atuais() {
        // A caixa de entrada entrou no modelo depois da troca de nomes (versão 0.21.0).
        let caixa = "[caixa_entrada]                      # onde chegam os arquivos ainda não arquivados\n\
                     pasta = \"##01_ENTRADA_GERAL\"\n\n";
        let pj = MODELOS[0].2.replace("\r\n", "\n");
        assert!(pj.contains(caixa));
        for (antigo, atual) in [(PJ, sem_novidades(&pj.replace(caixa, "")).as_str()), (BIBLIOTECA, include_str!("../testes/biblioteca_v1.toml"))] {
            let novo = atualizar(antigo).unwrap();
            // Linha por linha, só os comentários com os nomes antigos podem ser diferentes.
            assert_eq!(sem_comentarios(&novo), sem_comentarios(atual));
            assert_eq!(novo.lines().count(), antigo.lines().count(), "comentários mantidos");
            assert!(matches!(atualizar(&novo).unwrap(), Cow::Borrowed(_)), "só uma vez");
        }
    }

    #[test]
    fn esquema_antigo_classifica_como_o_atual() {
        let antigo = EsquemaCompilado::de_texto(PJ).unwrap();
        let atual = EsquemaCompilado::de_texto(MODELOS[0].2).unwrap();
        for c in [
            "0123 - X/20_FISCAL/2026/2026-11/2026-11_0123_DAS_GUIA.pdf",
            "0123 - X/20_FISCAL/2026/2026-11/2026-11_0123_PARCEL-RFB_GUIA.pdf",
            "0123 - X/40_BANCOS/ITAU - 56789/2026/2026-10_0123_EXTRATO_RECEB_ITAU-56789.ofx",
            "0123 - X/80_ATENDIMENTO/qualquer.pdf",
        ] {
            assert_eq!(antigo.classificar(Path::new(c)), atual.classificar(Path::new(c)), "{c}");
        }
        let r = antigo.classificar(Path::new("0123 - X/20_FISCAL/2026/2026-11/2026-11_0123_DAS_GUIA.pdf"));
        assert_eq!(r.situacao, Situacao::NoPadrao);
        assert!(r.valores.contains(&("documento".into(), "GUIA".into())));
    }

    #[test]
    fn nomes_de_exibicao_mudam_so_se_forem_os_originais() {
        let esquema = |a: &str, b: &str| {
            format!(
                "[acervo]\n[[faceta]]\ncodigo = \"tipo_arquivo\"\nnome = \"{a}\" # nota\n\
                 [[faceta]]\ncodigo = \"detalhe\"\nnome = \"{b}\"\n"
            )
        };
        let t = esquema("Tipo do arquivo", "Detalhe");
        let novo = atualizar(&t).unwrap();
        assert!(novo.contains("nome = \"Documento\" # nota") && novo.contains("nome = \"Anotações\""), "{novo}");
        let t = esquema("Etapa", "Conta");
        let novo = atualizar(&t).unwrap();
        assert!(novo.contains("nome = \"Etapa\"") && novo.contains("nome = \"Conta\""), "{novo}");
    }

    #[test]
    fn mistura_e_texto_com_erro() {
        assert!(atualizar("[acervo]\n[gabinete]\n").unwrap_err().contains("mistura"));
        assert!(matches!(atualizar("[acervo\n").unwrap(), Cow::Borrowed(_)));
    }

    #[test]
    fn salvar_o_cadastro_atualiza_o_arquivo_antigo() {
        let texto = PJ.replace("\r\n", "\n");
        let (_, mut detalhes, tipos, abreviacoes) = crate::cadastro::ler(&texto).unwrap();
        let sem_mudar = crate::cadastro::CadastroEditado {
            detalhes: detalhes.clone(),
            tipos: tipos.clone(),
            abreviacoes: abreviacoes.clone(),
        };
        let (igual, mudancas) = crate::cadastro::aplicar(&texto, &sem_mudar).unwrap();
        assert!(mudancas.is_empty() && igual == texto, "sem mudança, o arquivo fica como está");

        detalhes.iter_mut().find(|d| d.codigo == "grupo").unwrap().valores = vec!["Fiscal".into()];
        let editado = crate::cadastro::CadastroEditado { detalhes, tipos, abreviacoes };
        let (novo, mudancas) = crate::cadastro::aplicar(&texto, &editado).unwrap();
        assert_eq!(mudancas.len(), 2, "{mudancas:?}");
        assert!(novo.contains("[gabinete]") && !novo.contains("[acervo]"));
        assert!(novo.contains("# árvore de \"0000 - MODELO CLIENTE\""), "comentários mantidos");
    }
}
