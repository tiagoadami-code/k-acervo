//! Vigia de pastas: percebe mudanças nas pastas vigiadas e atualiza o catálogo sozinho.
//!
//! Funciona assim:
//! 1. O Windows avisa cada arquivo criado, alterado, renomeado ou apagado.
//! 2. O vigia junta os avisos e espera `ESPERA` sem avisos novos (no máximo `ESPERA_MAXIMA`),
//!    para não reagir no meio de uma cópia ou de uma sincronização.
//! 3. Varre só as subpastas onde houve mudança, com a mesma reconciliação pelo hash da
//!    varredura manual. Como a varredura só lê, nada nos arquivos é alterado.

use crate::gabinete::{self, EstadoEsquema, Esquemas};
use crate::esquema::ARQUIVO_ESQUEMA;
use crate::varredura::{self, Parada, Progresso, Resumo};
use notify::event::{AccessKind, EventKind, MetadataKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ESPERA: Duration = Duration::from_secs(2);
const ESPERA_MAXIMA: Duration = Duration::from_secs(15);

/// Resultado de uma atualização automática, enviado à tela.
#[derive(Debug, Clone, Serialize)]
pub struct Atualizacao {
    pub pasta: String,
    pub resumo: Option<Resumo>,
    pub erro: Option<String>,
    /// O arquivo de esquema mudou e as fichas foram refeitas.
    pub esquema_relido: bool,
}

enum Pedido {
    Aviso(notify::Result<notify::Event>),
    /// Varrer a pasta vigiada inteira (ao abrir o app).
    Completa(PathBuf),
}

/// O que varrer em cada pasta vigiada.
#[derive(Default)]
struct Pendencia {
    completa: bool,
    partes: HashSet<PathBuf>,
    /// O arquivo de esquema mudou: reler e refazer todas as fichas.
    esquema: bool,
}

pub struct Vigia {
    observador: Mutex<RecommendedWatcher>,
    /// Pasta vigiada → erro do Windows ao vigiá-la (None = vigiando normalmente).
    pastas: Arc<Mutex<HashMap<PathBuf, Option<String>>>>,
    envio: Sender<Pedido>,
}

impl Vigia {
    /// Inicia o vigia. `ao_atualizar` é chamado depois de cada atualização automática, e
    /// `ao_progredir`, durante as varreduras de pastas inteiras (ao abrir o app), que a pessoa
    /// também pode parar por `parada`. As atualizações de só algumas subpastas não param: são
    /// curtas, e o aviso do Windows não se repete.
    pub fn iniciar(
        conn: Arc<Mutex<Connection>>,
        esquemas: Arc<Esquemas>,
        parada: Parada,
        ao_progredir: impl Fn(&Progresso) + Send + 'static,
        ao_atualizar: impl Fn(Atualizacao) + Send + 'static,
    ) -> notify::Result<Self> {
        let (envio, recebimento) = mpsc::channel::<Pedido>();
        let envio_avisos = envio.clone();
        let observador = notify::recommended_watcher(move |aviso| {
            let _ = envio_avisos.send(Pedido::Aviso(aviso));
        })?;
        let pastas: Arc<Mutex<HashMap<PathBuf, Option<String>>>> = Arc::default();

        let pastas_trabalho = pastas.clone();
        std::thread::Builder::new()
            .name("vigia-de-pastas".into())
            .spawn(move || {
                while let Ok(primeiro) = recebimento.recv() {
                    let mut pendencias: HashMap<PathBuf, Pendencia> = HashMap::new();
                    acumular(&pastas_trabalho, &mut pendencias, primeiro);
                    let inicio = Instant::now();
                    while inicio.elapsed() < ESPERA_MAXIMA {
                        match recebimento.recv_timeout(ESPERA) {
                            Ok(p) => acumular(&pastas_trabalho, &mut pendencias, p),
                            Err(RecvTimeoutError::Timeout) => break,
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    // Pastas que deixaram de existir são avisadas à parte; as demais são
                    // varridas juntas, para reconhecer arquivos movidos de uma para outra.
                    let mut pedidos: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
                    // Pastas cujas fichas devem ser refeitas por inteiro (e se o esquema mudou).
                    let mut refazer_tudo: HashMap<PathBuf, bool> = HashMap::new();
                    for (raiz, pendencia) in pendencias {
                        if !raiz.is_dir() {
                            ao_atualizar(Atualizacao {
                                pasta: raiz.display().to_string(),
                                resumo: None,
                                erro: Some(format!("A pasta não existe: {}", raiz.display())),
                                esquema_relido: false,
                            });
                            continue;
                        }
                        if pendencia.completa || pendencia.esquema {
                            refazer_tudo.insert(raiz.clone(), pendencia.esquema);
                        }
                        if !pendencia.completa && pendencia.partes.is_empty() {
                            // Só o esquema mudou: não precisa varrer, só refazer as fichas.
                            if pendencia.esquema {
                                let estado = esquemas.recarregar(&raiz);
                                let erro = match (&estado, conn.lock()) {
                                    (EstadoEsquema::ComErro(e), _) => Some(e.clone()),
                                    (_, Ok(mut c)) => {
                                        gabinete::atualizar_fichas(&mut c, &raiz, &estado, None).err()
                                    }
                                    (_, Err(e)) => Some(e.to_string()),
                                };
                                ao_atualizar(Atualizacao {
                                    pasta: raiz.display().to_string(),
                                    resumo: None,
                                    erro,
                                    esquema_relido: true,
                                });
                            }
                            continue;
                        }
                        let partes = if pendencia.completa {
                            Vec::new()
                        } else {
                            pendencia.partes.into_iter().collect()
                        };
                        pedidos.push((raiz, partes));
                    }
                    if pedidos.is_empty() {
                        continue;
                    }
                    let inteira = pedidos.iter().any(|(_, partes)| partes.is_empty());
                    let pediu_parada = parada.acompanhar();
                    let parar = || inteira && pediu_parada();
                    let progresso = |p: &Progresso| {
                        if inteira {
                            ao_progredir(p);
                        }
                    };
                    let resultado = match conn.lock() {
                        Ok(mut c) => varredura::varrer_varias(&mut c, &pedidos, progresso, &parar).map(
                            |resumos| {
                                for r in &resumos {
                                    let raiz = PathBuf::from(&r.pasta);
                                    let (estado, ids) = match refazer_tudo.get(&raiz) {
                                        Some(true) => (esquemas.recarregar(&raiz), None),
                                        Some(false) => (esquemas.obter(&raiz), None),
                                        None => (esquemas.obter(&raiz), Some(&r.alterados[..])),
                                    };
                                    let _ = gabinete::atualizar_fichas(&mut c, &raiz, &estado, ids);
                                }
                                resumos
                            },
                        ),
                        Err(e) => Err(e.to_string()),
                    };
                    match resultado {
                        Ok(resumos) => {
                            for r in resumos {
                                ao_atualizar(Atualizacao {
                                    pasta: r.pasta.clone(),
                                    resumo: Some(r),
                                    erro: None,
                                    esquema_relido: false,
                                });
                            }
                        }
                        Err(e) => {
                            for (raiz, _) in &pedidos {
                                ao_atualizar(Atualizacao {
                                    pasta: raiz.display().to_string(),
                                    resumo: None,
                                    erro: Some(e.clone()),
                                    esquema_relido: false,
                                });
                            }
                        }
                    }
                }
            })
            .map_err(|e| notify::Error::generic(&e.to_string()))?;

        Ok(Self { observador: Mutex::new(observador), pastas, envio })
    }

    /// Começa a vigiar a pasta (e subpastas). Um erro aqui fica registrado e é devolvido.
    pub fn vigiar(&self, raiz: &Path) -> Result<(), String> {
        let resultado = self
            .observador
            .lock()
            .map_err(|e| e.to_string())?
            .watch(raiz, RecursiveMode::Recursive)
            .map_err(|e| format!("Não foi possível vigiar a pasta: {e}"));
        if let Ok(mut pastas) = self.pastas.lock() {
            pastas.insert(raiz.to_path_buf(), resultado.clone().err());
        }
        resultado
    }

    /// Pede uma varredura completa da pasta em segundo plano.
    pub fn varrer_completa(&self, raiz: &Path) {
        let _ = self.envio.send(Pedido::Completa(raiz.to_path_buf()));
    }

    pub fn parar(&self, raiz: &Path) {
        if let Ok(mut o) = self.observador.lock() {
            let _ = o.unwatch(raiz);
        }
        if let Ok(mut pastas) = self.pastas.lock() {
            pastas.remove(raiz);
        }
    }

    /// Situação da pasta: Some(None) = vigiando; Some(Some(erro)); None = não vigiada.
    pub fn situacao(&self, raiz: &Path) -> Option<Option<String>> {
        self.pastas.lock().ok()?.get(raiz).cloned()
    }
}

fn acumular(
    pastas: &Mutex<HashMap<PathBuf, Option<String>>>,
    pendencias: &mut HashMap<PathBuf, Pendencia>,
    pedido: Pedido,
) {
    let Ok(pastas) = pastas.lock() else { return };
    let raizes: Vec<&PathBuf> = pastas.keys().collect();
    let evento = match pedido {
        Pedido::Completa(raiz) => {
            pendencias.entry(raiz).or_default().completa = true;
            return;
        }
        Pedido::Aviso(Ok(evento)) => evento,
        // Erro do Windows ao entregar avisos: por segurança, varre tudo.
        Pedido::Aviso(Err(_)) => {
            for raiz in raizes {
                pendencias.entry(raiz.clone()).or_default().completa = true;
            }
            return;
        }
    };
    if evento.need_rescan() {
        // Avisos perdidos (muitas mudanças de uma vez): varre tudo.
        for raiz in raizes {
            pendencias.entry(raiz.clone()).or_default().completa = true;
        }
        return;
    }
    if !muda_o_catalogo(&evento.kind) {
        return;
    }
    for caminho in &evento.paths {
        let nome = caminho.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if nome.eq_ignore_ascii_case(ARQUIVO_ESQUEMA) {
            if let Some(raiz) = raizes.iter().find(|r| caminho.parent() == Some(r.as_path())) {
                pendencias.entry((*raiz).clone()).or_default().esquema = true;
            }
            continue;
        }
        if varredura::deve_ignorar(nome) {
            continue; // ex.: o FileCenter regravando o !fcinfo.ini
        }
        let Some(raiz) = raizes.iter().find(|r| caminho.starts_with(r)) else { continue };
        let pendencia = pendencias.entry((*raiz).clone()).or_default();
        match caminho.parent() {
            Some(pai) if pai.starts_with(raiz) && caminho != *raiz => {
                pendencia.partes.insert(pai.to_path_buf());
            }
            _ => pendencia.completa = true,
        }
    }
}

/// Avisos de leitura (inclusive as leituras da própria varredura) não mudam nada.
fn muda_o_catalogo(tipo: &EventKind) -> bool {
    !matches!(
        tipo,
        EventKind::Access(AccessKind::Read | AccessKind::Open(_) | AccessKind::Close(_))
            | EventKind::Access(AccessKind::Any | AccessKind::Other)
            | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::catalogo;
    use std::fs;
    use std::sync::mpsc::Receiver;

    fn esperar(rx: &Receiver<Atualizacao>, condicao: impl Fn(&Resumo) -> bool) -> Resumo {
        let limite = Instant::now() + Duration::from_secs(30);
        while Instant::now() < limite {
            if let Ok(a) = rx.recv_timeout(Duration::from_secs(1)) {
                let Some(r) = a.resumo else { continue };
                if condicao(&r) {
                    return r;
                }
            }
        }
        panic!("o vigia não atualizou o catálogo a tempo");
    }

    #[test]
    fn vigia_cataloga_cria_move_e_apaga() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = std::path::absolute(dir.path()).unwrap();
        let conn = Arc::new(Mutex::new(catalogo::abrir_em_memoria().unwrap()));
        let (tx, rx) = mpsc::channel();
        let vigia = Vigia::iniciar(conn.clone(), Arc::default(), Parada::default(), |_| {}, move |a| {
            let _ = tx.send(a);
        })
        .unwrap();
        vigia.vigiar(&raiz).unwrap();
        assert_eq!(vigia.situacao(&raiz), Some(None));

        // Arquivo novo numa subpasta nova.
        let sub = raiz.join("0002 - EXEMPLO UM");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("cartão.pdf"), "conteudo").unwrap();
        fs::write(sub.join("!fcinfo.ini"), "[FileCenter]").unwrap();
        esperar(&rx, |r| r.novos == 1);
        let id: i64 = conn
            .lock()
            .unwrap()
            .query_row("SELECT id FROM documento", [], |l| l.get(0))
            .unwrap();

        // Movido para outra subpasta: mesmo documento.
        let destino = raiz.join("20_FISCAL");
        fs::create_dir_all(&destino).unwrap();
        fs::rename(sub.join("cartão.pdf"), destino.join("cartão.pdf")).unwrap();
        esperar(&rx, |r| r.movidos == 1);
        let (id_depois, caminho): (i64, String) = conn
            .lock()
            .unwrap()
            .query_row("SELECT id, caminho FROM documento", [], |l| Ok((l.get(0)?, l.get(1)?)))
            .unwrap();
        assert_eq!(id_depois, id);
        assert!(caminho.ends_with("cartão.pdf") && caminho.contains("20_FISCAL"));

        // Apagado: fica ausente no catálogo.
        fs::remove_file(destino.join("cartão.pdf")).unwrap();
        esperar(&rx, |r| r.ausentes == 1);
        assert_eq!(catalogo::total_documentos(&conn.lock().unwrap()).unwrap(), 0);

        vigia.parar(&raiz);
        assert_eq!(vigia.situacao(&raiz), None);
    }
}
