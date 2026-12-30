//! Operações com arquivos: renomear e mover um documento, com histórico e desfazer.
//!
//! Regras:
//! - nada acontece sem confirmação: a tela mostra a proposta e devolve exatamente o que a pessoa
//!   confirmou; se algo mudou no meio, a operação é recusada;
//! - um arquivo existente nunca é substituído;
//! - a operação é anotada no histórico **antes** de mexer no arquivo. Se o app for interrompido
//!   no meio, [`recuperar`] confere no disco o que aconteceu ao abrir de novo;
//! - o conteúdo do arquivo não é lido nem alterado (um arquivo só na nuvem não é baixado).

use crate::esquema::{EsquemaCompilado, PASTA_LIVRE, normalizar};
use crate::varredura::prefixo_da_pasta;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct OpcaoDestino {
    /// Caminho completo que o arquivo passará a ter.
    pub caminho: String,
    /// Pasta de destino, a partir da raiz do gabinete.
    pub pasta: String,
    /// A pasta ainda não existe e será criada.
    pub pasta_nova: bool,
    /// Por que não dá para usar este destino (ex.: já existe um arquivo com o nome).
    pub impedimento: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropostaArquivo {
    pub caminho_antes: String,
    pub nome_antes: String,
    pub pasta_antes: String,
    pub nome_depois: String,
    /// Mais de uma quando a pessoa precisa escolher a pasta (ex.: qual banco).
    pub opcoes: Vec<OpcaoDestino>,
    /// A pessoa escolhe entre as pastas do gabinete (a do esquema é só uma sugestão).
    pub escolher_pasta: bool,
    /// O documento já está com o nome e na pasta certos.
    pub sem_mudanca: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Operacao {
    pub id: i64,
    pub caminho_antes: String,
    pub caminho_depois: String,
    pub situacao: String,
    pub feita_em: String,
    pub desfeita_em: Option<String>,
    pub pode_desfazer: bool,
}

fn erro_bd(e: rusqlite::Error) -> String {
    format!("Erro no catálogo: {e}")
}

/// Nome e pasta que o documento deve ter, segundo a ficha salva. Na caixa de entrada, a pessoa
/// escolhe também a `gaveta`, e `digitados` são os valores da tela, ainda não salvos (um valor
/// vazio tira o que estava na ficha).
pub fn propor(
    conn: &Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
    gaveta: Option<&str>,
    digitados: &[(String, String)],
) -> Result<PropostaArquivo, String> {
    let caminho_antes: String = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [id], |l| l.get(0))
        .map_err(|_| "Documento não encontrado no catálogo.".to_string())?;
    let atual = PathBuf::from(&caminho_antes);
    if !atual.is_file() {
        return Err(format!("O arquivo não foi encontrado: {caminho_antes}"));
    }
    let relativo =
        atual.strip_prefix(raiz).map_err(|_| "O documento não está na pasta do gabinete.")?;
    let da_ficha: Vec<(String, String)> = {
        let mut st = conn
            .prepare("SELECT detalhe, valor FROM ficha WHERE documento_id = ?1 ORDER BY origem = 'manual' DESC, rowid")
            .map_err(erro_bd)?;
        let linhas = st.query_map([id], |l| Ok((l.get(0)?, l.get(1)?))).map_err(erro_bd)?;
        linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)?
    };
    let mut valores: Vec<(String, String)> =
        digitados.iter().filter(|(_, v)| !v.trim().is_empty()).cloned().collect();
    valores.extend(da_ficha.into_iter().filter(|(d, _)| !digitados.iter().any(|(x, _)| x == d)));
    let p = esquema.propor(relativo, &valores, gaveta)?;

    let base = match &p.gaveta {
        Some(g) => raiz.join(g),
        None => raiz.to_path_buf(),
    };
    if !base.is_dir() {
        return Err(format!("A pasta não existe: {}", base.display()));
    }
    let mut pastas = pastas_no_disco(base, &p.pastas);
    if p.escolher_pasta {
        // Todas as que existem e, no fim, a sugerida pelo esquema, se ainda não existir.
        pastas.retain(|s| !s.is_dir());
        let mut existentes = Vec::new();
        todas_as_pastas(raiz, &mut Vec::new(), esquema, &mut existentes);
        existentes.append(&mut pastas);
        pastas = existentes;
    }
    if pastas.is_empty() {
        return Err(format!(
            "Não há pasta para escolher em {}. Crie a pasta no Explorador e tente de novo.",
            p.pastas.join("\\")
        ));
    }
    let mostrar = |pasta: &Path| {
        pasta.strip_prefix(raiz).unwrap_or(pasta).to_string_lossy().into_owned()
    };
    let mut opcoes = Vec::new();
    for pasta in &pastas {
        let destino = pasta.join(&p.nome);
        opcoes.push(OpcaoDestino {
            caminho: destino.to_str().ok_or("Nome de pasta inválido")?.to_string(),
            pasta: mostrar(pasta),
            pasta_nova: !pasta.is_dir(),
            impedimento: ocupado(&atual, &destino)
                .then(|| "Já existe um arquivo com este nome nesta pasta. Nada será substituído.".into()),
        });
    }
    Ok(PropostaArquivo {
        nome_antes: atual.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        pasta_antes: atual.parent().map(mostrar).unwrap_or_default(),
        nome_depois: p.nome,
        sem_mudanca: opcoes.len() == 1 && opcoes[0].caminho == caminho_antes,
        caminho_antes,
        opcoes,
        escolher_pasta: p.escolher_pasta,
    })
}

/// As pastas do gabinete, em ordem alfabética, cada uma seguida das subpastas. Ficam de fora a
/// caixa de entrada, as ocultas (`.x`) e as de controle do GoodSync.
fn todas_as_pastas(
    base: &Path,
    partes: &mut Vec<String>,
    esquema: &EsquemaCompilado,
    saida: &mut Vec<PathBuf>,
) {
    let mut nomes: Vec<String> = std::fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        // `file_type` não segue atalhos de pasta: não há risco de volta sem fim.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.') && !n.eq_ignore_ascii_case("_gsdata_"))
        .collect();
    nomes.sort_by_cached_key(|n| normalizar(n));
    for nome in nomes {
        let pasta = base.join(&nome);
        partes.push(nome);
        if !esquema.na_caixa(partes) {
            saida.push(pasta.clone());
            todas_as_pastas(&pasta, partes, esquema, saida);
        }
        partes.pop();
    }
}

/// Pastas reais que correspondem às propostas. Uma pasta que já existe é usada como está escrita
/// no disco (maiúsculas e acentos); a pasta livre vira uma opção para cada pasta existente.
fn pastas_no_disco(base: PathBuf, partes: &[String]) -> Vec<PathBuf> {
    let Some((parte, resto)) = partes.split_first() else { return vec![base] };
    let mut existentes: Vec<String> = std::fs::read_dir(&base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    existentes.sort_by_key(|n| normalizar(n));
    if parte == PASTA_LIVRE {
        return existentes.iter().flat_map(|n| pastas_no_disco(base.join(n), resto)).collect();
    }
    let nome = existentes
        .iter()
        .find(|n| *n == parte)
        .or_else(|| existentes.iter().find(|n| normalizar(n) == normalizar(parte)))
        .unwrap_or(parte);
    pastas_no_disco(base.join(nome), resto)
}

/// Há outro arquivo no destino? Trocar só maiúsculas e minúsculas do nome é permitido: no
/// Windows, o destino "existe" porque é o próprio arquivo.
fn ocupado(de: &Path, para: &Path) -> bool {
    let mesmo = de == para
        || (cfg!(windows) && de.to_string_lossy().to_lowercase() == para.to_string_lossy().to_lowercase());
    !mesmo && para.symlink_metadata().is_ok()
}

/// Renomeia e move o documento para o destino confirmado. Devolve o número da operação.
pub fn executar(
    conn: &mut Connection,
    id: i64,
    raiz: &Path,
    esquema: &EsquemaCompilado,
    gaveta: Option<&str>,
    caminho_antes: &str,
    destino: &str,
) -> Result<i64, String> {
    let p = propor(conn, id, raiz, esquema, gaveta, &[])?;
    let opcao = p.opcoes.iter().find(|o| o.caminho == destino);
    let (true, Some(opcao)) = (p.caminho_antes == caminho_antes, opcao) else {
        return Err("O documento ou a ficha mudou depois da confirmação. Confira a proposta de novo.".into());
    };
    if let Some(i) = &opcao.impedimento {
        return Err(i.clone());
    }
    if caminho_antes == destino {
        return Err("O documento já está com este nome e nesta pasta.".into());
    }
    conn.execute(
        "INSERT INTO operacao (documento_id, hash, caminho_antes, caminho_depois, situacao)
         SELECT id, hash, ?2, ?3, 'iniciada' FROM documento WHERE id = ?1",
        params![id, caminho_antes, destino],
    )
    .map_err(erro_bd)?;
    let operacao = conn.last_insert_rowid();
    if let Err(e) = mover(Path::new(caminho_antes), Path::new(destino)) {
        // Nada aconteceu com o arquivo: a anotação sai do histórico.
        conn.execute("DELETE FROM operacao WHERE id = ?1", [operacao]).map_err(erro_bd)?;
        return Err(e);
    }
    if let Err(e) = concluir(conn, operacao, id, destino, "feita") {
        // O catálogo não gravou: o arquivo volta, para os dois não ficarem diferentes. Se nem
        // isso der certo, a operação continua "iniciada" e `recuperar` acerta ao abrir.
        if mover(Path::new(destino), Path::new(caminho_antes)).is_ok() {
            let _ = conn.execute("DELETE FROM operacao WHERE id = ?1", [operacao]);
        }
        return Err(e);
    }
    Ok(operacao)
}

/// Desfaz a operação: o arquivo volta ao nome e à pasta de antes. As pastas criadas ficam.
pub fn desfazer(conn: &mut Connection, operacao: i64) -> Result<i64, String> {
    let (documento, antes, depois, situacao): (i64, String, String, String) = conn
        .query_row(
            "SELECT documento_id, caminho_antes, caminho_depois, situacao FROM operacao WHERE id = ?1",
            [operacao],
            |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?)),
        )
        .map_err(|_| "Operação não encontrada no histórico.".to_string())?;
    if situacao != "feita" {
        return Err("Esta operação já foi desfeita.".into());
    }
    let atual: Option<String> = conn
        .query_row("SELECT caminho FROM documento WHERE id = ?1", [documento], |l| l.get(0))
        .optional()
        .map_err(erro_bd)?;
    if atual.as_deref() != Some(depois.as_str()) || !Path::new(&depois).is_file() {
        return Err("O documento não está mais onde esta operação o deixou. Se houve outra operação \
                    depois, desfaça aquela primeiro."
            .into());
    }
    let muda = |c: &Connection, s: &str| {
        c.execute("UPDATE operacao SET situacao = ?2 WHERE id = ?1", params![operacao, s])
            .map_err(erro_bd)
    };
    muda(conn, "desfazendo")?;
    if let Err(e) = mover(Path::new(&depois), Path::new(&antes)) {
        muda(conn, "feita")?;
        return Err(e);
    }
    if let Err(e) = concluir(conn, operacao, documento, &antes, "desfeita") {
        if mover(Path::new(&antes), Path::new(&depois)).is_ok() {
            let _ = muda(conn, "feita");
        }
        return Err(e);
    }
    Ok(documento)
}

/// Grava no catálogo o novo caminho do documento e a situação da operação.
fn concluir(
    conn: &mut Connection,
    operacao: i64,
    documento: i64,
    caminho: &str,
    situacao: &str,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(erro_bd)?;
    // Um documento que não existe mais no disco pode ainda ocupar este caminho no catálogo.
    // Ele continua lá como ausente (com a ficha), num caminho que não se confunde com arquivo.
    tx.execute(
        "UPDATE documento SET caminho = caminho || '?ausente-' || id,
                ausente_desde = coalesce(ausente_desde, datetime('now'))
          WHERE caminho = ?1 AND id <> ?2",
        params![caminho, documento],
    )
    .map_err(erro_bd)?;
    tx.execute(
        "UPDATE documento SET caminho = ?1, ausente_desde = NULL WHERE id = ?2",
        params![caminho, documento],
    )
    .map_err(erro_bd)?;
    tx.execute(
        "UPDATE operacao SET situacao = ?2,
                desfeita_em = iif(?2 = 'desfeita', datetime('now'), NULL) WHERE id = ?1",
        params![operacao, situacao],
    )
    .map_err(erro_bd)?;
    tx.commit().map_err(erro_bd)
}

/// Ao abrir o app: acerta as operações interrompidas no meio (queda de energia, por exemplo),
/// conferindo no disco onde o arquivo está. Sem certeza (ex.: disco desligado), não mexe.
pub fn recuperar(conn: &mut Connection) -> Result<(), String> {
    let pendentes: Vec<(i64, i64, String, String, String)> = {
        let mut st = conn
            .prepare(
                "SELECT id, documento_id, caminho_antes, caminho_depois, situacao FROM operacao
                  WHERE situacao IN ('iniciada', 'desfazendo') ORDER BY id",
            )
            .map_err(erro_bd)?;
        let linhas = st
            .query_map([], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?, l.get(4)?)))
            .map_err(erro_bd)?;
        linhas.collect::<rusqlite::Result<_>>().map_err(erro_bd)?
    };
    for (id, documento, antes, depois, situacao) in pendentes {
        let em_antes = Path::new(&antes).is_file();
        let em_depois = Path::new(&depois).is_file();
        match (situacao.as_str(), em_antes, em_depois) {
            ("iniciada", false, true) => concluir(conn, id, documento, &depois, "feita")?,
            ("iniciada", true, _) => {
                conn.execute("DELETE FROM operacao WHERE id = ?1", [id]).map_err(erro_bd)?;
            }
            ("desfazendo", true, false) => concluir(conn, id, documento, &antes, "desfeita")?,
            ("desfazendo", _, true) => concluir(conn, id, documento, &depois, "feita")?,
            _ => {}
        }
    }
    Ok(())
}

/// Operações, da mais recente para a mais antiga.
pub fn listar(conn: &Connection, limite: i64) -> rusqlite::Result<Vec<Operacao>> {
    let mut st = conn.prepare(
        "SELECT o.id, o.caminho_antes, o.caminho_depois, o.situacao,
                datetime(o.feita_em, 'localtime'), datetime(o.desfeita_em, 'localtime'),
                o.situacao = 'feita' AND d.caminho IS o.caminho_depois AND d.ausente_desde IS NULL
           FROM operacao o LEFT JOIN documento d ON d.id = o.documento_id
          ORDER BY o.id DESC LIMIT ?1",
    )?;
    let linhas = st.query_map([limite], |l| {
        Ok(Operacao {
            id: l.get(0)?,
            caminho_antes: l.get(1)?,
            caminho_depois: l.get(2)?,
            situacao: l.get(3)?,
            feita_em: l.get(4)?,
            desfeita_em: l.get(5)?,
            pode_desfazer: l.get(6)?,
        })
    })?;
    linhas.collect()
}

/// O caminho de volta da operação está numa das pastas vigiadas?
pub fn conferir_pasta(conn: &Connection, operacao: i64, vigiadas: &[String]) -> Result<PathBuf, String> {
    let antes: String = conn
        .query_row("SELECT caminho_antes FROM operacao WHERE id = ?1", [operacao], |l| l.get(0))
        .map_err(|_| "Operação não encontrada no histórico.".to_string())?;
    vigiadas
        .iter()
        .find(|p| antes.starts_with(&prefixo_da_pasta(p)))
        .map(PathBuf::from)
        .ok_or_else(|| "A pasta desta operação não é mais vigiada. Volte a vigiá-la para desfazer.".into())
}

/// Move o arquivo, criando a pasta de destino se faltar. Nunca substitui um arquivo.
fn mover(de: &Path, para: &Path) -> Result<(), String> {
    if ocupado(de, para) {
        return Err(format!("Já existe um arquivo em {}. Nada foi alterado.", para.display()));
    }
    if let Some(pasta) = para.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("Não foi possível criar a pasta {}: {e}", pasta.display()))?;
    }
    renomear_sem_substituir(de, para).map_err(|e| match (e.kind(), e.raw_os_error()) {
        (io::ErrorKind::AlreadyExists, _) => {
            format!("Já existe um arquivo em {}. Nada foi alterado.", para.display())
        }
        (_, Some(32 | 33)) if cfg!(windows) => {
            "O arquivo está aberto em outro programa. Feche-o e tente de novo. Nada foi alterado.".into()
        }
        _ => format!("Não foi possível renomear ou mover o arquivo: {e}. Nada foi alterado."),
    })
}

/// No Windows, `std::fs::rename` substitui o arquivo de destino. Aqui se usa a função do
/// Windows sem a opção de substituir: ela mesma recusa, sem intervalo entre conferir e mover.
#[cfg(windows)]
fn renomear_sem_substituir(de: &Path, para: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(de: *const u16, para: *const u16, opcoes: u32) -> i32;
    }
    // O prefixo \\?\ permite caminhos com mais de 260 letras.
    fn longo(p: &Path) -> io::Result<Vec<u16>> {
        let p = std::path::absolute(p)?;
        let texto: Vec<u16> = p.as_os_str().encode_wide().collect();
        let comeca = |s: &str| texto.starts_with(&s.encode_utf16().collect::<Vec<u16>>());
        let (prefixo, resto) = if comeca(r"\\?\") {
            ("", &texto[..])
        } else if comeca(r"\\") {
            (r"\\?\UNC\", &texto[2..])
        } else {
            (r"\\?\", &texto[..])
        };
        Ok(prefixo.encode_utf16().chain(resto.iter().copied()).chain([0]).collect())
    }
    let (de, para) = (longo(de)?, longo(para)?);
    // SAFETY: os dois textos terminam em zero e continuam vivos durante a chamada.
    if unsafe { MoveFileExW(de.as_ptr(), para.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn renomear_sem_substituir(de: &Path, para: &Path) -> io::Result<()> {
    if ocupado(de, para) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(de, para)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ficha::{self, Alteracao};
    use crate::gabinete::{self, EstadoEsquema, Esquemas, criar_esquema};
    use crate::{catalogo, esquema::MODELOS, varredura};
    use std::fs;
    use std::sync::Arc;

    struct Teste {
        _dir: tempfile::TempDir,
        raiz: PathBuf,
        conn: Connection,
        estado: EstadoEsquema,
    }

    impl Teste {
        /// Gabinete Clientes PJ com os arquivos indicados (caminho e conteúdo).
        fn novo(arquivos: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let raiz = std::path::absolute(dir.path()).unwrap();
            for a in arquivos {
                let c = raiz.join(a.split('/').collect::<PathBuf>());
                fs::create_dir_all(c.parent().unwrap()).unwrap();
                fs::write(c, format!("conteudo de {a}")).unwrap();
            }
            criar_esquema(&raiz, MODELOS[0].2).unwrap();
            let mut t = Teste {
                _dir: dir,
                conn: catalogo::abrir_em_memoria().unwrap(),
                estado: Esquemas::default().recarregar(&raiz),
                raiz,
            };
            t.varrer();
            t
        }
        fn varrer(&mut self) -> varredura::Resumo {
            let r = varredura::varrer(&mut self.conn, &self.raiz, |_| {}).unwrap();
            gabinete::atualizar_fichas(&mut self.conn, &self.raiz, &self.estado, None).unwrap();
            r
        }
        fn esquema(&self) -> Arc<EsquemaCompilado> {
            let EstadoEsquema::Carregado(e) = &self.estado else { panic!() };
            e.clone()
        }
        fn caminho(&self, c: &str) -> PathBuf {
            self.raiz.join(c.split('/').collect::<PathBuf>())
        }
        fn id(&self, c: &str) -> i64 {
            let c = self.caminho(c);
            self.conn
                .query_row("SELECT id FROM documento WHERE caminho = ?1", [c.to_str().unwrap()], |l| l.get(0))
                .unwrap()
        }
        fn preencher(&mut self, id: i64, valores: &[(&str, &str)]) {
            let a: Vec<Alteracao> = valores
                .iter()
                .map(|(d, v)| Alteracao { detalhe: d.to_string(), valores: Some(vec![v.to_string()]) })
                .collect();
            ficha::salvar(&mut self.conn, id, &self.raiz, &self.estado, &a).unwrap();
        }
        fn propor(&self, id: i64) -> Result<PropostaArquivo, String> {
            propor(&self.conn, id, &self.raiz, &self.esquema(), None, &[])
        }
        fn executar(&mut self, id: i64) -> Result<i64, String> {
            let p = self.propor(id)?;
            let e = self.esquema();
            executar(&mut self.conn, id, &self.raiz, &e, None, &p.caminho_antes, &p.opcoes[0].caminho)
        }
    }

    const DAS: &[(&str, &str)] =
        &[("tipo_arquivo", "DAS"), ("documento", "GUIA"), ("competencia", "2026-11")];
    const ORIGEM: &str = "0123 - EMPRESA/80_ATENDIMENTO/guia ação º.pdf";
    const DESTINO: &str = "0123 - EMPRESA/20_FISCAL/2026/2026-11/2026-11_0123_DAS_GUIA.pdf";

    #[test]
    fn renomeia_move_e_desfaz() {
        let mut t = Teste::novo(&[ORIGEM]);
        let id = t.id(ORIGEM);
        t.preencher(id, DAS);
        let p = t.propor(id).unwrap();
        assert!(p.opcoes[0].pasta_nova && !p.sem_mudanca);
        assert!(t.caminho(ORIGEM).exists(), "propor não altera nada");
        assert!(!t.caminho(DESTINO).parent().unwrap().exists());

        let op = t.executar(id).unwrap();
        assert!(!t.caminho(ORIGEM).exists());
        assert_eq!(fs::read_to_string(t.caminho(DESTINO)).unwrap(), format!("conteudo de {ORIGEM}"));
        assert_eq!(t.id(DESTINO), id);
        // O vigia passa depois e não vê novidade; a ficha manual continua.
        let r = t.varrer();
        assert_eq!((r.inalterados, r.novos, r.movidos, r.ausentes), (1, 0, 0, 0));
        assert!(t.propor(id).unwrap().sem_mudanca);
        assert!(listar(&t.conn, 10).unwrap()[0].pode_desfazer);

        assert_eq!(desfazer(&mut t.conn, op).unwrap(), id);
        assert!(t.caminho(ORIGEM).exists() && !t.caminho(DESTINO).exists());
        assert_eq!(t.id(ORIGEM), id);
        let h = listar(&t.conn, 10).unwrap();
        assert_eq!(h[0].situacao, "desfeita");
        assert!(!h[0].pode_desfazer && h[0].desfeita_em.is_some());
        assert!(desfazer(&mut t.conn, op).is_err());
    }

    #[test]
    fn nunca_substitui() {
        let mut t = Teste::novo(&[ORIGEM, DESTINO]);
        let id = t.id(ORIGEM);
        t.preencher(id, DAS);
        assert!(t.propor(id).unwrap().opcoes[0].impedimento.is_some());
        assert!(t.executar(id).is_err());
        // Mesmo que o arquivo apareça depois da conferência.
        assert!(mover(&t.caminho(ORIGEM), &t.caminho(DESTINO)).is_err());
        assert!(renomear_sem_substituir(&t.caminho(ORIGEM), &t.caminho(DESTINO)).is_err());
        assert_eq!(fs::read_to_string(t.caminho(DESTINO)).unwrap(), format!("conteudo de {DESTINO}"));
        assert!(t.caminho(ORIGEM).exists());
        assert!(listar(&t.conn, 10).unwrap().is_empty());
    }

    #[test]
    fn desfazer_nao_substitui_e_respeita_a_ordem() {
        let mut t = Teste::novo(&[ORIGEM]);
        let id = t.id(ORIGEM);
        t.preencher(id, DAS);
        let primeira = t.executar(id).unwrap();
        t.preencher(id, &[("versao", "2")]);
        let segunda = t.executar(id).unwrap();
        assert!(desfazer(&mut t.conn, primeira).unwrap_err().contains("desfaça aquela"));
        desfazer(&mut t.conn, segunda).unwrap();
        fs::write(t.caminho(ORIGEM), "outro").unwrap();
        assert!(desfazer(&mut t.conn, primeira).unwrap_err().contains("Já existe"));
        assert_eq!(fs::read_to_string(t.caminho(ORIGEM)).unwrap(), "outro");
        assert!(listar(&t.conn, 10).unwrap()[1].pode_desfazer);
    }

    #[test]
    fn so_faz_o_que_foi_confirmado() {
        let mut t = Teste::novo(&[ORIGEM]);
        let id = t.id(ORIGEM);
        t.preencher(id, DAS);
        let p = t.propor(id).unwrap();
        t.preencher(id, &[("competencia", "2026-12")]);
        let e = t.esquema();
        let r = executar(&mut t.conn, id, &t.raiz, &e, None, &p.caminho_antes, &p.opcoes[0].caminho);
        assert!(r.unwrap_err().contains("mudou"));
        assert!(t.caminho(ORIGEM).exists());
    }

    #[test]
    fn destino_de_documento_ausente_fica_livre() {
        let mut t = Teste::novo(&[ORIGEM, DESTINO]);
        let (id, antigo) = (t.id(ORIGEM), t.id(DESTINO));
        fs::remove_file(t.caminho(DESTINO)).unwrap();
        t.varrer();
        t.preencher(id, DAS);
        t.executar(id).unwrap();
        assert_eq!(t.id(DESTINO), id);
        let ausente: bool = t
            .conn
            .query_row("SELECT ausente_desde IS NOT NULL FROM documento WHERE id = ?1", [antigo], |l| l.get(0))
            .unwrap();
        assert!(ausente);
    }

    #[test]
    fn escolhe_entre_as_pastas_de_banco_e_usa_o_nome_do_disco() {
        let mut t = Teste::novo(&[
            ORIGEM,
            "0123 - EMPRESA/40_bancos/ITAU - 1/2025/x.pdf",
            "0123 - EMPRESA/40_bancos/BB - 2/2026/y.pdf",
        ]);
        let id = t.id(ORIGEM);
        let tipo = t
            .esquema()
            .esquema
            .tipos
            .iter()
            .find(|x| x.pasta.as_deref() == Some(r"40_BANCOS\{*}\{AAAA}"))
            .unwrap()
            .codigo
            .clone();
        t.preencher(id, &[("tipo_arquivo", &tipo), ("documento", "RECEB"), ("competencia", "2026-11")]);
        let p = t.propor(id).unwrap();
        let pastas: Vec<PathBuf> = p.opcoes.iter().map(|o| PathBuf::from(&o.pasta)).collect();
        let esperado = |b: &str| ["0123 - EMPRESA", "40_bancos", b, "2026"].iter().collect::<PathBuf>();
        assert_eq!(pastas, [esperado("BB - 2"), esperado("ITAU - 1")]);
        assert_eq!((p.opcoes[0].pasta_nova, p.opcoes[1].pasta_nova), (false, true));
    }

    #[test]
    fn recupera_operacao_interrompida() {
        // Interrompida depois de mover e antes de gravar no catálogo.
        let mut t = Teste::novo(&[ORIGEM]);
        let id = t.id(ORIGEM);
        let (antes, depois) = (t.caminho(ORIGEM), t.caminho(DESTINO));
        let anotar = |c: &Connection, s: &str| {
            c.execute(
                "INSERT INTO operacao (documento_id, hash, caminho_antes, caminho_depois, situacao)
                 VALUES (?1, 'h', ?2, ?3, ?4)",
                params![id, antes.to_str(), depois.to_str(), s],
            )
            .unwrap();
        };
        // Antes de mover: nada aconteceu.
        anotar(&t.conn, "iniciada");
        recuperar(&mut t.conn).unwrap();
        assert!(listar(&t.conn, 10).unwrap().is_empty());
        // Depois de mover.
        anotar(&t.conn, "iniciada");
        mover(&antes, &depois).unwrap();
        recuperar(&mut t.conn).unwrap();
        let h = listar(&t.conn, 10).unwrap();
        assert!(h[0].situacao == "feita" && h[0].pode_desfazer);
        assert_eq!(t.id(DESTINO), id);
        // No meio do desfazer.
        t.conn.execute("UPDATE operacao SET situacao = 'desfazendo'", []).unwrap();
        mover(&depois, &antes).unwrap();
        recuperar(&mut t.conn).unwrap();
        assert_eq!(listar(&t.conn, 10).unwrap()[0].situacao, "desfeita");
        assert_eq!(t.id(ORIGEM), id);
    }
}
