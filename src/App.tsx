import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask, message, open } from "@tauri-apps/plugin-dialog";
import TelaCadastro from "./Cadastro";
import TelaGavetas from "./Gavetas";
import TelaFicha from "./Ficha";
import Entrada from "./Entrada";
import Historico from "./Historico";
import TelaBusca, { type BuscaRef } from "./Busca";
import Atualizacao from "./Atualizacao";
import Navegacao, { type Destino } from "./Navegacao";
import { Icone } from "./Icones";
import type { Visao } from "./visoes";
import "./App.css";

type InfoConteudo = {
  lidos: number;
  sem_texto: number;
  protegidos: number;
  erros: number;
  pendentes: number;
};
type InfoCatalogo = {
  arquivo: string;
  total_documentos: number;
  conteudo: InfoConteudo;
  falha_pdf: string | null;
};
type ProgressoConteudo = { pendentes: number; lidos: number; lendo: boolean; falha_pdf: string | null };
type PastaVigiada = {
  caminho: string;
  total_documentos: number;
  situacao: "vigiando" | "erro" | "parada";
  erro: string | null;
  gabinete: string | null;
  nome_gaveta: string | null;
  erro_esquema: string | null;
  aviso_esquema: string | null;
  situacoes: Record<string, number>;
};
type ModeloEsquema = { codigo: string; nome: string };
type Rotulos = { gabinete: string; detalhes: Record<string, string>; tipos: Record<string, string> };
type ValorFicha = { detalhe: string; valor: string; origem: string };
type Progresso = { analisados: number; caminho_atual: string };
type ErroArquivo = { caminho: string; mensagem: string };
type GrupoDuplicado = { hash: string; caminhos: string[] };
type Resumo = {
  pasta: string;
  interrompida: boolean;
  novos: number;
  copias: number;
  movidos: number;
  editados: number;
  inalterados: number;
  ausentes: number;
  ignorados: number;
  somente_nuvem: number;
  erros: ErroArquivo[];
  duplicados: GrupoDuplicado[];
};
type Atualizacao = {
  pasta: string;
  resumo: Resumo | null;
  erro: string | null;
  esquema_relido: boolean;
};
type Atividade = { hora: string; pasta: string; texto: string; erro: boolean };
type Documento = {
  id: number;
  caminho: string;
  hash: string;
  tamanho: number;
  ausente: boolean;
  situacao: string | null;
  motivo: string | null;
  ficha: ValorFicha[];
};

/** Situações perante o esquema, na ordem em que aparecem. */
const SITUACOES: { codigo: string; nome: string; classe: string }[] = [
  { codigo: "no_padrao", nome: "No padrão", classe: "ok" },
  { codigo: "fora_do_padrao", nome: "Fora do padrão", classe: "falha" },
  { codigo: "fora_do_lugar", nome: "Fora do lugar", classe: "alerta" },
  { codigo: "excecao", nome: "Exceção", classe: "" },
];
const nomeSituacao = (c: string | null) => SITUACOES.find((s) => s.codigo === c);

const LIMITE_LISTA = 500;
const LIMITE_ATIVIDADES = 50;

function formatarTamanho(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1).replace(".", ",")} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace(".", ",")} MB`;
}

function caminhoRelativo(caminho: string, pasta: string): string {
  return caminho.startsWith(pasta) ? caminho.slice(pasta.length).replace(/^[\\/]/, "") : caminho;
}

function plural(n: number, singular: string, varios: string): string {
  return `${n} ${n === 1 ? singular : varios}`;
}

/** Frase curta com o que mudou, ou null se nada mudou. */
function descreverMudancas(r: Resumo): string | null {
  const partes = [
    r.novos - r.copias && plural(r.novos - r.copias, "novo", "novos"),
    r.copias &&
      plural(r.copias, "cópia de documento já catalogado", "cópias de documentos já catalogados"),
    r.movidos && plural(r.movidos, "movido", "movidos"),
    r.editados && plural(r.editados, "editado", "editados"),
    r.ausentes && plural(r.ausentes, "ausente", "ausentes"),
    r.erros.length && plural(r.erros.length, "erro", "erros"),
  ].filter(Boolean);
  return partes.length ? partes.join(", ") : null;
}

function App() {
  const [versao, setVersao] = useState("");
  const [info, setInfo] = useState<InfoCatalogo | null>(null);
  const [pastas, setPastas] = useState<PastaVigiada[]>([]);
  const [selecionada, setSelecionada] = useState<string | null>(null);
  const [varrendo, setVarrendo] = useState(false);
  const [progresso, setProgresso] = useState<Progresso | null>(null);
  // Varredura que o app faz sozinho ao abrir (null = nenhuma em andamento).
  const [automatica, setAutomatica] = useState<Progresso | null>(null);
  const [parando, setParando] = useState(false);
  const [resumo, setResumo] = useState<Resumo | null>(null);
  const [documentos, setDocumentos] = useState<Documento[]>([]);
  const [atividades, setAtividades] = useState<Atividade[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [modelos, setModelos] = useState<ModeloEsquema[]>([]);
  const [aplicandoEm, setAplicandoEm] = useState<string | null>(null);
  const [modeloEscolhido, setModeloEscolhido] = useState("");
  const [filtroSituacao, setFiltroSituacao] = useState<string>("");
  const [rotulos, setRotulos] = useState<Rotulos | null>(null);
  const [cadastroDe, setCadastroDe] = useState<string | null>(null);
  const [gavetasDe, setGavetasDe] = useState<string | null>(null);
  const [fichaDe, setFichaDe] = useState<number | null>(null);
  const [buscaAberta, setBuscaAberta] = useState(false);
  const [tela, setTela] = useState<"navegar" | "entrada" | "pastas" | "historico">("navegar");
  const [destino, setDestino] = useState<Destino | null>(null);
  // Visão aberta na busca para editar; e um contador que muda quando as visões mudam.
  const [visaoNaBusca, setVisaoNaBusca] = useState<Visao | null>(null);
  const [versaoVisoes, setVersaoVisoes] = useState(0);
  const [erroNavegacao, setErroNavegacao] = useState<string | null>(null);
  const mostrarErroNavegacao = useCallback((e: string) => setErroNavegacao(e), []);
  // Muda quando o catálogo muda, para a busca refazer a consulta.
  const [versaoCatalogo, setVersaoCatalogo] = useState(0);
  const busca = useRef<BuscaRef>(null);
  // Lugar no topo onde a Navegar mostra o caminho ativo.
  const [slotCaminho, setSlotCaminho] = useState<HTMLDivElement | null>(null);
  // Documentos que faltam ler (null = leitura parada).
  const [lendo, setLendo] = useState<number | null>(null);

  // A pasta e o filtro selecionados também são lidos dentro do aviso do vigia.
  const selecionadaRef = useRef<string | null>(null);
  selecionadaRef.current = selecionada;
  const filtroRef = useRef("");
  filtroRef.current = filtroSituacao;

  async function atualizarListas() {
    try {
      setInfo(await invoke<InfoCatalogo>("info_catalogo"));
      setPastas(await invoke<PastaVigiada[]>("listar_pastas_vigiadas"));
    } catch (e) {
      setErro(String(e));
    }
  }

  async function carregarDocumentos(pasta: string, situacao: string = filtroRef.current) {
    setRotulos(await invoke<Rotulos | null>("rotulos_esquema", { pasta }));
    setDocumentos(
      await invoke<Documento[]>("listar_documentos", {
        pasta,
        situacao: situacao || null,
        limite: LIMITE_LISTA,
      }),
    );
  }

  useEffect(() => {
    invoke<string>("versao_app").then(setVersao).catch(() => setVersao("?"));
    invoke<ModeloEsquema[]>("modelos_esquema").then((m) => {
      setModelos(m);
      if (m.length) setModeloEscolhido(m[0].codigo);
    });
    atualizarListas();
    const pararProgresso = listen<Progresso>("varredura-progresso", (ev) =>
      setProgresso(ev.payload),
    );
    const pararAutomatica = listen<Progresso>("varredura-automatica", (ev) =>
      setAutomatica(ev.payload),
    );
    const pararVigia = listen<Atualizacao>("catalogo-atualizado", (ev) => {
      const { pasta, resumo: r, erro: falha, esquema_relido } = ev.payload;
      setAutomatica(null);
      const mudancas = r && descreverMudancas(r);
      const texto =
        falha ??
        (esquema_relido
          ? "Esquema alterado: fichas refeitas"
          : r?.interrompida
            ? `Varredura parada antes do fim${mudancas ? `: ${mudancas}` : ""}`
            : mudancas);
      if (texto) {
        const hora = new Date().toLocaleTimeString("pt-BR");
        setAtividades((lista) =>
          [{ hora, pasta, texto, erro: Boolean(falha) }, ...lista].slice(0, LIMITE_ATIVIDADES),
        );
      }
      atualizarListas();
      setVersaoCatalogo((v) => v + 1);
      if (selecionadaRef.current === pasta) carregarDocumentos(pasta);
    });
    // Leitura do conteúdo em segundo plano: ao terminar uma rodada, a busca é refeita.
    const pararConteudo = listen<ProgressoConteudo>("conteudo-progresso", (ev) => {
      setLendo(ev.payload.lendo ? ev.payload.pendentes : null);
      if (!ev.payload.lendo) {
        atualizarListas();
        if (ev.payload.lidos > 0) setVersaoCatalogo((v) => v + 1);
      }
    });
    // Ctrl + K abre a busca de qualquer lugar.
    function atalho(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setBuscaAberta(true);
        setTimeout(() => busca.current?.focar(), 0);
      }
    }
    window.addEventListener("keydown", atalho);
    return () => {
      pararProgresso.then((f) => f());
      pararAutomatica.then((f) => f());
      pararVigia.then((f) => f());
      pararConteudo.then((f) => f());
      window.removeEventListener("keydown", atalho);
    };
  }, []);

  async function executarVarredura(comando: "adicionar_pasta" | "varrer_pasta", pasta: string) {
    setErro(null);
    setResumo(null);
    setProgresso(null);
    setVarrendo(true);
    try {
      const r = await invoke<Resumo>(comando, { pasta });
      setResumo(r);
      setSelecionada(r.pasta);
      await carregarDocumentos(r.pasta);
    } catch (e) {
      setErro(String(e));
    } finally {
      setVarrendo(false);
      atualizarListas();
    }
  }

  // Não há varredura em andamento: o próximo "Parar varredura" começa do zero.
  const emVarredura = varrendo || automatica !== null;
  useEffect(() => {
    if (!emVarredura) setParando(false);
  }, [emVarredura]);

  async function pararVarredura() {
    setParando(true);
    try {
      await invoke("parar_varredura");
    } catch (e) {
      setParando(false);
      setErro(String(e));
    }
  }

  async function adicionarPasta() {
    const escolhida = await open({ directory: true, title: "Escolha a pasta a vigiar" });
    if (typeof escolhida === "string") await executarVarredura("adicionar_pasta", escolhida);
  }

  async function pararDeVigiar(pasta: string) {
    const confirmou = await ask(
      `Parar de vigiar esta pasta?\n\n${pasta}\n\nOs arquivos não são alterados e os documentos continuam no catálogo.`,
      { title: "K-Acervo", kind: "warning", okLabel: "Parar de vigiar", cancelLabel: "Cancelar" },
    );
    if (!confirmou) return;
    try {
      await invoke("remover_pasta", { pasta });
      if (selecionada === pasta) {
        setSelecionada(null);
        setDocumentos([]);
        setResumo(null);
      }
    } catch (e) {
      setErro(String(e));
    }
    atualizarListas();
  }

  async function verDocumentos(pasta: string, situacao = "") {
    setSelecionada(pasta);
    setFiltroSituacao(situacao);
    setResumo(null);
    await carregarDocumentos(pasta, situacao);
  }

  async function criarEsquema(pasta: string) {
    const modelo = modelos.find((m) => m.codigo === modeloEscolhido);
    if (!modelo) return;
    const aviso = await invoke<string | null>("aviso_modelo_esquema", {
      pasta,
      modelo: modelo.codigo,
    }).catch(() => null);
    const confirmou = await ask(
      (aviso ? `ATENÇÃO: ${aviso}\n\n` : "") +
        `Criar o esquema "${modelo.nome}" nesta pasta?\n\n${pasta}\n\n` +
        "Será criado o arquivo k-acervo.esquema.toml dentro dela. Nenhum documento é movido, " +
        "renomeado ou alterado.",
      {
        title: "K-Acervo",
        kind: aviso ? "warning" : "info",
        okLabel: aviso ? "Criar mesmo assim" : "Criar esquema",
        cancelLabel: "Cancelar",
      },
    );
    if (!confirmou) return;
    setErro(null);
    try {
      await invoke("aplicar_modelo_esquema", { pasta, modelo: modelo.codigo });
      setAplicandoEm(null);
      await verDocumentos(pasta);
    } catch (e) {
      setErro(String(e));
    }
    atualizarListas();
  }

  async function vigiarPastaAcima(pasta: string) {
    const partes = pasta.split(/[\\/]/);
    const nome = partes.pop();
    const acima = partes.join("\\");
    const confirmou = await ask(
      `Trocar a pasta vigiada pela pasta acima dela?\n\n` +
        `Hoje: ${pasta}\nPassa a ser: ${acima}\n\n` +
        `• O arquivo k-acervo.esquema.toml sai de "${nome}" e vai para a pasta acima ` +
        "(se a pasta acima já tiver um, o dela é mantido).\n" +
        "• Todas as gavetas da pasta acima passam a ser vigiadas.\n" +
        "• Nenhum documento é movido ou renomeado, e as fichas são mantidas.",
      { title: "K-Acervo", kind: "info", okLabel: "Trocar", cancelLabel: "Cancelar" },
    );
    if (!confirmou) return;
    setErro(null);
    try {
      const [novaPasta, aviso] = await invoke<[string, string | null]>(
        "trocar_pela_pasta_acima",
        { pasta },
      );
      if (aviso) await message(aviso, { title: "K-Acervo", kind: "info" });
      await executarVarredura("adicionar_pasta", novaPasta);
    } catch (e) {
      setErro(String(e));
      atualizarListas();
    }
  }

  async function relerEsquema(pasta: string) {
    setErro(null);
    try {
      await invoke("reler_esquema", { pasta });
      if (selecionada === pasta) await carregarDocumentos(pasta);
    } catch (e) {
      setErro(String(e));
    }
    atualizarListas();
  }

  const andamento = varrendo ? progresso : automatica;

  function rotuloDetalhe(detalhe: string): string {
    return rotulos?.detalhes[detalhe] ?? detalhe;
  }

  return (
    <div className="app">
      <header className="topo">
        <h1>
          <span className="marca" aria-hidden="true">K</span>
          K-Acervo
        </h1>
        <nav className="abas-topo">
          <button className={tela === "navegar" ? "ativa" : ""} onClick={() => setTela("navegar")}>
            Navegar
          </button>
          <button className={tela === "entrada" ? "ativa" : ""} onClick={() => setTela("entrada")}>
            Caixa de entrada
          </button>
          <button className={tela === "pastas" ? "ativa" : ""} onClick={() => setTela("pastas")}>
            Pastas vigiadas
          </button>
          <button className={tela === "historico" ? "ativa" : ""} onClick={() => setTela("historico")}>
            Histórico
          </button>
        </nav>
        {/* Caminho ativo da Navegar (Gabinete › Gaveta › pasta), desenhado pela própria Navegar. */}
        <div className="topo-caminho" ref={setSlotCaminho} />
        <button
          className="abrir-busca"
          onClick={() => {
            setBuscaAberta(true);
            setTimeout(() => busca.current?.focar(), 0);
          }}
        >
          <Icone nome="lupa" />
          <span className="abrir-busca-texto">Buscar…</span>
          <span className="atalho">
            <kbd>Ctrl</kbd> + <kbd>K</kbd>
          </span>
        </button>
        <Atualizacao versao={versao} />
      </header>

      <main className={`conteudo ${tela === "navegar" || tela === "entrada" ? "navegar" : ""}`}>
        {buscaAberta && (
          <TelaBusca
            ref={busca}
            versao={versaoCatalogo}
            onFicha={setFichaDe}
            onFechar={() => (setBuscaAberta(false), setVisaoNaBusca(null))}
            visaoInicial={visaoNaBusca}
            onVisoesMudaram={() => setVersaoVisoes((v) => v + 1)}
            onIrPara={(d) => {
              setDestino(d);
              setTela("navegar");
              setBuscaAberta(false);
            }}
          />
        )}

        {tela === "navegar" && (
          <>
            {erroNavegacao && (
              <p className="erro" onClick={() => setErroNavegacao(null)} title="Clique para fechar">
                {erroNavegacao} <Icone nome="fechar" tamanho={12} />
              </p>
            )}
            <Navegacao
              versao={versaoCatalogo}
              destino={destino}
              versaoVisoes={versaoVisoes}
              onEditarVisao={(v) => {
                setVisaoNaBusca(v);
                setBuscaAberta(true);
              }}
              onVisoesMudaram={() => setVersaoVisoes((v) => v + 1)}
              onFicha={setFichaDe}
              onErro={mostrarErroNavegacao}
              slotCaminho={slotCaminho}
            />
          </>
        )}

        {tela === "entrada" && (
          <Entrada
            versao={versaoCatalogo}
            onMudou={() => {
              setVersaoCatalogo((v) => v + 1);
              atualizarListas();
            }}
            onHistorico={() => setTela("historico")}
          />
        )}

        {tela === "historico" && (
          <Historico
            versao={versaoCatalogo}
            onMudou={() => {
              setVersaoCatalogo((v) => v + 1);
              atualizarListas();
              if (selecionadaRef.current) carregarDocumentos(selecionadaRef.current);
            }}
          />
        )}

        {tela === "pastas" && (
        <>
        <section className="cartao">
          <div className="titulo-linha">
            <h2>Pastas vigiadas</h2>
            <button onClick={adicionarPasta} disabled={varrendo}>
              <Icone nome="mais" tamanho={14} /> Adicionar pasta…
            </button>
          </div>
          <p className="aviso">
            O app só lê os arquivos destas pastas. Um documento só é renomeado ou movido pela ficha
            dele ou pela Caixa de entrada, <strong>com a sua confirmação</strong>, e nenhum é apagado. Mudanças nas pastas
            vigiadas entram no catálogo sozinhas, poucos segundos depois.
          </p>
          {info && <LinhaConteudo info={info} lendo={lendo} />}

          {pastas.length === 0 ? (
            <p className="vazio">Nenhuma pasta vigiada ainda.</p>
          ) : (
            <div className="pastas-lista">
              {pastas.map((p) => (
                <article
                  key={p.caminho}
                  className={`pasta-cartao ${p.caminho === selecionada ? "selecionada" : ""}`}
                >
                  <div className="pasta-cartao-icone" aria-hidden="true">
                    <Icone nome="gabinete" tamanho={18} />
                  </div>
                  <div className="pasta-cartao-texto">
                    <div className="pasta-cartao-titulo">
                      <h3>{p.gabinete ?? p.caminho.split(/[\\/]/).pop()}</h3>
                      {p.situacao === "vigiando" && (
                        <span className="selo ok">
                          <span className="ponto" aria-hidden="true" /> Vigiando
                        </span>
                      )}
                      {p.situacao === "erro" && (
                        <span className="selo falha" title={p.erro ?? ""}>
                          <Icone nome="alerta" tamanho={12} /> Não vigiada
                        </span>
                      )}
                      {p.situacao === "parada" && <span className="selo">Parada</span>}
                      <span className="pasta-cartao-total">
                        {p.total_documentos.toLocaleString("pt-BR")} documento{p.total_documentos === 1 ? "" : "s"}
                      </span>
                    </div>
                    <span className="caminho">{p.caminho}</span>
                    {p.gabinete && (
                      <div className="contagens">
                        {SITUACOES.filter((s) => p.situacoes[s.codigo]).map((s) => (
                          <button
                            key={s.codigo}
                            className={`selo ${s.classe} clicavel`}
                            title={`Ver só "${s.nome}"`}
                            onClick={() => verDocumentos(p.caminho, s.codigo)}
                          >
                            {p.situacoes[s.codigo]} {s.nome.toLowerCase()}
                          </button>
                        ))}
                      </div>
                    )}
                    {p.aviso_esquema && (
                      <div className="aviso-esquema">
                        <Icone nome="alerta" tamanho={13} /> {p.aviso_esquema}
                        <div>
                          <button
                            className="secundario pequeno"
                            disabled={varrendo}
                            onClick={() => vigiarPastaAcima(p.caminho)}
                          >
                            Vigiar a pasta acima…
                          </button>
                        </div>
                      </div>
                    )}
                    {p.erro_esquema && (
                      <div className="erro-esquema">
                        <span className="selo falha" title={p.erro_esquema}>
                          <Icone nome="alerta" tamanho={12} /> Esquema com erro
                        </span>
                        <pre>{p.erro_esquema}</pre>
                        <button className="secundario" onClick={() => relerEsquema(p.caminho)}>
                          <Icone nome="atualizar" tamanho={14} /> Reler esquema
                        </button>
                      </div>
                    )}
                    {aplicandoEm === p.caminho && (
                      <div className="aplicar">
                        <select
                          value={modeloEscolhido}
                          onChange={(e) => setModeloEscolhido(e.target.value)}
                        >
                          {modelos.map((m) => (
                            <option key={m.codigo} value={m.codigo}>{m.nome}</option>
                          ))}
                        </select>
                        <button onClick={() => criarEsquema(p.caminho)}>Criar</button>
                        <button className="discreto" onClick={() => setAplicandoEm(null)}>
                          Cancelar
                        </button>
                      </div>
                    )}
                  </div>
                  <div className="pasta-cartao-acoes">
                    {p.gabinete && (
                      <button
                        className="secundario"
                        title="Detalhes e tipos de arquivo deste gabinete"
                        onClick={() => setCadastroDe(p.caminho)}
                      >
                        <Icone nome="ajustes" tamanho={14} /> Cadastro do esquema…
                      </button>
                    )}
                    {p.nome_gaveta && (
                      <button
                        className="secundario"
                        title="CNPJ, CPF ou outro identificador de cada gaveta"
                        onClick={() => setGavetasDe(p.caminho)}
                      >
                        <Icone nome="etiqueta" tamanho={14} /> Cadastro das gavetas…
                      </button>
                    )}
                    {!p.gabinete && !p.erro_esquema && aplicandoEm !== p.caminho && (
                      <button className="secundario" onClick={() => setAplicandoEm(p.caminho)}>
                        <Icone nome="ajustes" tamanho={14} /> Aplicar esquema…
                      </button>
                    )}
                    <button className="secundario" onClick={() => verDocumentos(p.caminho)}>
                      <Icone nome="olho" tamanho={14} /> Ver documentos
                    </button>
                    <button
                      className="secundario"
                      onClick={() => executarVarredura("varrer_pasta", p.caminho)}
                      disabled={varrendo}
                    >
                      <Icone nome="atualizar" tamanho={14} /> Varrer de novo
                    </button>
                    <button
                      className="discreto"
                      onClick={() => pararDeVigiar(p.caminho)}
                      disabled={emVarredura}
                    >
                      Parar de vigiar
                    </button>
                  </div>
                </article>
              ))}
            </div>
          )}

          {emVarredura && (
            <div className="andamento">
              <div className="andamento-texto" role="status">
                {parando ? "Parando…" : "Analisando…"}{" "}
                {andamento && plural(andamento.analisados, "arquivo", "arquivos")}
                {andamento && <span className="caminho">{andamento.caminho_atual}</span>}
              </div>
              <button
                className="secundario"
                onClick={pararVarredura}
                disabled={parando}
                title="O que já foi analisado fica no catálogo"
              >
                <Icone nome="fechar" tamanho={14} /> Parar varredura
              </button>
            </div>
          )}
          {erro && <p className="erro">{erro}</p>}
        </section>

        <section className="cartao">
          <h2>Atividade recente</h2>
          {atividades.length === 0 ? (
            <p className="vazio">
              Nenhuma mudança percebida desde que o app abriu. Copie, mova ou apague um arquivo
              numa pasta vigiada para ver o vigia funcionando.
            </p>
          ) : (
            <ul className="atividades">
              {atividades.map((a, i) => (
                <li key={i} className={a.erro ? "erro" : ""}>
                  <span className="hora">{a.hora}</span> {a.texto}
                  <span className="caminho">{a.pasta}</span>
                </li>
              ))}
            </ul>
          )}
        </section>

        {resumo && (
          <section className="cartao">
            <h2>{resumo.interrompida ? "Varredura parada antes do fim" : "Resultado da varredura"}</h2>
            {resumo.interrompida && (
              <p className="aviso">
                O que já foi analisado está no catálogo. Para continuar, use{" "}
                <strong>Varrer de novo</strong>: esses arquivos não são relidos.
              </p>
            )}
            <table className="resumo">
              <tbody>
                <tr><td>Novos no catálogo</td><td>{resumo.novos - resumo.copias}</td></tr>
                <tr><td>Cópias de documentos já catalogados</td><td>{resumo.copias}</td></tr>
                <tr><td>Movidos (reencontrados pelo hash)</td><td>{resumo.movidos}</td></tr>
                <tr><td>Editados</td><td>{resumo.editados}</td></tr>
                <tr><td>Sem alteração</td><td>{resumo.inalterados}</td></tr>
                <tr><td>Ausentes (não encontrados)</td><td>{resumo.ausentes}</td></tr>
                <tr><td>Ignorados (ex.: !fcinfo.ini)</td><td>{resumo.ignorados}</td></tr>
                <tr><td>Só na nuvem (não baixados)</td><td>{resumo.somente_nuvem}</td></tr>
                <tr><td>Com erro</td><td>{resumo.erros.length}</td></tr>
              </tbody>
            </table>

            {resumo.duplicados.length > 0 && (
              <>
                <h3>Duplicados ({resumo.duplicados.length})</h3>
                <p className="aviso">Mesmo conteúdo em caminhos diferentes. Nada foi alterado.</p>
                {resumo.duplicados.map((g) => (
                  <ul key={g.hash} className="grupo">
                    {g.caminhos.map((c) => (
                      <li key={c} className="caminho">{c}</li>
                    ))}
                  </ul>
                ))}
              </>
            )}

            {resumo.erros.length > 0 && (
              <>
                <h3>Erros</h3>
                <ul className="grupo">
                  {resumo.erros.map((e, i) => (
                    <li key={i}>
                      <span className="caminho">{e.caminho}</span> — {e.mensagem}
                    </li>
                  ))}
                </ul>
              </>
            )}
          </section>
        )}

        {selecionada && (
          <section className="cartao">
            <div className="titulo-linha">
              <h2>
                Documentos em {selecionada}
                {documentos.length === LIMITE_LISTA && ` (primeiros ${LIMITE_LISTA})`}
              </h2>
              {rotulos && (
                <select
                  value={filtroSituacao}
                  onChange={(e) => {
                    setFiltroSituacao(e.target.value);
                    carregarDocumentos(selecionada, e.target.value);
                  }}
                >
                  <option value="">Todas as situações</option>
                  {SITUACOES.map((s) => (
                    <option key={s.codigo} value={s.codigo}>{s.nome}</option>
                  ))}
                </select>
              )}
            </div>
            {documentos.length === 0 ? (
              <p className="vazio">Nenhum documento nesta lista.</p>
            ) : (
              <table className="documentos">
                <thead>
                  <tr>
                    <th>Caminho</th>
                    {rotulos && <th>Ficha</th>}
                    {rotulos && <th>Situação</th>}
                    <th>Tamanho</th>
                    {rotulos && <th></th>}
                  </tr>
                </thead>
                <tbody>
                  {documentos.map((d) => {
                    const sit = nomeSituacao(d.situacao);
                    return (
                      <tr key={d.caminho} className={d.ausente ? "ausente" : ""}>
                        <td title={`Hash: ${d.hash}`}>
                          {caminhoRelativo(d.caminho, selecionada)}
                          {d.ausente && " (ausente)"}
                        </td>
                        {rotulos && (
                          <td>
                            <div className="ficha">
                            {d.ficha
                              .filter((v) => v.detalhe !== "gaveta")
                              .map((v) => (
                                <span
                                  key={v.detalhe + v.valor}
                                  className={`valor ${v.origem === "manual" ? "manual" : ""}`}
                                  title={
                                    (v.detalhe === "tipo_arquivo"
                                      ? rotulos.tipos[v.valor] ?? ""
                                      : rotuloDetalhe(v.detalhe)) +
                                    (v.origem === "manual" ? " (manual)" : "")
                                  }
                                >
                                  <small>{rotuloDetalhe(v.detalhe)}</small> {v.valor}
                                </span>
                              ))}
                            </div>
                          </td>
                        )}
                        {rotulos && (
                          <td>
                            {sit && (
                              <span className={`selo ${sit.classe}`} title={d.motivo ?? ""}>
                                {sit.nome}
                              </span>
                            )}
                            {d.motivo && <div className="motivo">{d.motivo}</div>}
                          </td>
                        )}
                        <td className="numero">{formatarTamanho(d.tamanho)}</td>
                        {rotulos && (
                          <td>
                            <button
                              className="secundario pequeno"
                              disabled={d.ausente}
                              onClick={() => setFichaDe(d.id)}
                            >
                              Ficha…
                            </button>
                          </td>
                        )}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            )}
          </section>
        )}
        </>
        )}
      </main>

      {gavetasDe && <TelaGavetas raiz={gavetasDe} onFechar={() => setGavetasDe(null)} />}

      {cadastroDe && (
        <TelaCadastro
          pasta={cadastroDe}
          onFechar={() => setCadastroDe(null)}
          onSalvo={() => {
            atualizarListas();
            setVersaoCatalogo((v) => v + 1);
            if (selecionadaRef.current === cadastroDe) carregarDocumentos(cadastroDe);
          }}
        />
      )}

      {fichaDe !== null && (
        <TelaFicha
          documentoId={fichaDe}
          onFechar={() => setFichaDe(null)}
          onSalvo={() => {
            setVersaoCatalogo((v) => v + 1);
            if (selecionadaRef.current) carregarDocumentos(selecionadaRef.current);
          }}
        />
      )}

      <footer className="rodape">
        {info
          ? `Catálogo: ${info.arquivo} · ${info.total_documentos} documentos`
          : "Abrindo catálogo…"}
      </footer>
    </div>
  );
}

/** Situação da leitura do texto dos documentos (para a busca no conteúdo). */
function LinhaConteudo({ info, lendo }: { info: InfoCatalogo; lendo: number | null }) {
  const c = info.conteudo;
  const total = c.lidos + c.sem_texto + c.protegidos + c.erros + c.pendentes;
  if (total === 0) return null;
  const partes: string[] = [`${c.lidos} com texto lido`];
  if (c.sem_texto) partes.push(`${c.sem_texto} sem texto (imagem: precisam de OCR, previsto para a Fase 2)`);
  if (c.protegidos) partes.push(`${c.protegidos} com senha`);
  if (c.erros) partes.push(`${c.erros} com erro de leitura`);
  const faltam = lendo ?? c.pendentes;
  return (
    <p className={`linha-conteudo ${info.falha_pdf ? "erro" : ""}`}>
      <strong>Conteúdo:</strong> {partes.join(" · ")}
      {faltam > 0 && (lendo !== null ? ` · lendo… faltam ${faltam}` : ` · ${faltam} na fila`)}
      {info.falha_pdf && (
        <>
          <br />O leitor de PDF não carregou, então o texto dos PDFs não será lido: {info.falha_pdf}
        </>
      )}
    </p>
  );
}

export default App;
