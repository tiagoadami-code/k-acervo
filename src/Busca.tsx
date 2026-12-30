import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Icone } from "./Icones";
import {
  completar,
  FILTROS_VAZIOS,
  LEITURAS_CURTAS as LEITURAS,
  mesmosFiltros,
  SITUACOES,
  type Filtros,
  type Visao,
  type VisaoComTotal,
} from "./visoes";

type ValorFicha = { detalhe: string; valor: string; origem: string };
type Encontrado = {
  id: number;
  caminho: string;
  tamanho: number;
  ausente: boolean;
  situacao: string | null;
  motivo: string | null;
  ficha: ValorFicha[];
  pasta: string;
  trecho: string | null;
  pagina: number | null;
  paginas_achadas: number;
};
type Contagem = { valor: string; quantidade: number };
type Resultado = {
  total: number;
  documentos: Encontrado[];
  detalhes: Record<string, Contagem[]>;
  situacoes: Contagem[];
  pastas: Contagem[];
  formatos: Contagem[];
  leituras: Contagem[];
  rotulos: { detalhes: Record<string, string>; tipos: Record<string, string> };
  gabinetes: Record<string, string>;
  pelo_nome: number;
  pelo_conteudo: number;
  /** O que a tolerância acrescentou: abreviações e palavras parecidas. */
  tolerancia: string[];
};
const LIMITE = 200;
const VALORES_VISIVEIS = 8;
/** Detalhes que aparecem primeiro nos filtros. */
const PRIMEIRAS = ["tipo_arquivo", "gaveta"];

/** Trecho do conteúdo, com as palavras achadas (entre \u0001 e \u0002) destacadas. */
function Trecho({ texto }: { texto: string }) {
  const partes = texto.replace(/\s+/g, " ").split(/(\u0001[^\u0002]*\u0002)/);
  return (
    <>
      {partes.map((p, i) =>
        p.startsWith("\u0001") ? <mark key={i}>{p.slice(1, -1)}</mark> : <span key={i}>{p}</span>,
      )}
    </>
  );
}

function separar(caminho: string, pasta: string) {
  const relativo = caminho.startsWith(pasta)
    ? caminho.slice(pasta.length).replace(/^[\\/]/, "")
    : caminho;
  const i = Math.max(relativo.lastIndexOf("\\"), relativo.lastIndexOf("/"));
  return { nome: relativo.slice(i + 1), pastas: i >= 0 ? relativo.slice(0, i) : "" };
}

export type BuscaRef = { focar: () => void };
type Props = {
  onFicha: (id: number) => void;
  onFechar: () => void;
  onIrPara: (d: { raiz: string; caminho: string; documentoId: number; pagina: number | null }) => void;
  versao: number;
  /** Visão para abrir na busca (vinda da navegação, para editar). */
  visaoInicial: Visao | null;
  /** Avisa que uma visão foi criada, alterada ou excluída. */
  onVisoesMudaram: () => void;
};

const TelaBusca = forwardRef<BuscaRef, Props>(function TelaBusca(
  { onFicha, onFechar, onIrPara, versao, visaoInicial, onVisoesMudaram },
  ref,
) {
  const [filtros, setFiltros] = useState<Filtros>(() => completar(visaoInicial?.filtros ?? FILTROS_VAZIOS));
  const [visoes, setVisoes] = useState<VisaoComTotal[]>([]);
  // A visão aberta na busca (para atualizar em vez de criar outra).
  const [visaoAtual, setVisaoAtual] = useState<Visao | null>(visaoInicial);
  // Nome sendo digitado ao salvar (null = formulário fechado).
  const [nomeVisao, setNomeVisao] = useState<string | null>(null);
  const [comoNova, setComoNova] = useState(false);
  const [resultado, setResultado] = useState<Resultado | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [selecionado, setSelecionado] = useState(0);
  const [abertas, setAbertas] = useState<string[]>([]);
  const entrada = useRef<HTMLInputElement>(null);
  const lista = useRef<HTMLDivElement>(null);

  useImperativeHandle(ref, () => ({
    focar: () => {
      entrada.current?.focus();
      entrada.current?.select();
    },
  }));

  // Busca 200 ms depois da última tecla.
  useEffect(() => {
    // Só vale a resposta da busca mais recente (elas podem chegar fora de ordem).
    let atual = true;
    const t = setTimeout(() => {
      invoke<Resultado>("buscar", { filtros, limite: LIMITE })
        .then((r) => {
          if (!atual) return;
          setResultado(r);
          setSelecionado(0);
          setErro(null);
        })
        .catch((e) => atual && setErro(String(e)));
    }, 200);
    return () => {
      atual = false;
      clearTimeout(t);
    };
  }, [filtros, versao]);

  useEffect(() => {
    entrada.current?.focus();
  }, []);

  // Vindo da navegação com outra visão para editar.
  useEffect(() => {
    if (visaoInicial) {
      setFiltros(completar(visaoInicial.filtros));
      setVisaoAtual(visaoInicial);
      setNomeVisao(null);
    }
  }, [visaoInicial]);

  function carregarVisoes() {
    invoke<VisaoComTotal[]>("listar_visoes")
      .then((l) => setVisoes(l ?? []))
      .catch((e) => setErro(String(e)));
  }
  useEffect(carregarVisoes, [versao]);

  function abrirVisao(v: Visao) {
    setFiltros(completar(v.filtros));
    setVisaoAtual(v);
    setNomeVisao(null);
    entrada.current?.focus();
  }

  async function salvarVisao() {
    if (nomeVisao === null) return;
    const id = visaoAtual && !comoNova ? visaoAtual.id : null;
    try {
      const novoId = await invoke<number>("salvar_visao", { id, nome: nomeVisao, filtros });
      setVisaoAtual({ id: novoId, nome: nomeVisao.trim().replace(/\s+/g, " "), filtros });
      setNomeVisao(null);
      setErro(null);
      carregarVisoes();
      onVisoesMudaram();
    } catch (e) {
      setErro(String(e));
    }
  }

  async function excluirVisao(v: Visao) {
    const ok = await ask(
      `Excluir a visão "${v.nome}"?\n\nSó a busca salva é excluída: nenhum documento é alterado.`,
      { title: "Excluir visão", kind: "warning", okLabel: "Excluir", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    try {
      await invoke("excluir_visao", { id: v.id });
      if (visaoAtual?.id === v.id) setVisaoAtual(null);
      carregarVisoes();
      onVisoesMudaram();
    } catch (e) {
      setErro(String(e));
    }
  }

  useEffect(() => {
    lista.current?.children[selecionado]?.scrollIntoView({ block: "nearest" });
  }, [selecionado]);

  const rotuloDetalhe = (f: string) => resultado?.rotulos.detalhes[f] ?? f;
  const temFiltro =
    filtros.pasta !== null ||
    filtros.situacao !== null ||
    filtros.formato !== null ||
    filtros.leitura !== null ||
    Object.keys(filtros.detalhes).length > 0;

  function alternarValor(detalhe: string, valor: string) {
    setFiltros((f) => {
      const atuais = f.detalhes[detalhe] ?? [];
      const novos = atuais.includes(valor) ? atuais.filter((v) => v !== valor) : [...atuais, valor];
      const detalhes = { ...f.detalhes };
      if (novos.length) detalhes[detalhe] = novos;
      else delete detalhes[detalhe];
      return { ...f, detalhes };
    });
  }

  async function executar(comando: "abrir_documento" | "mostrar_na_pasta", id: number) {
    try {
      await invoke(comando, { documentoId: id });
    } catch (e) {
      setErro(String(e));
    }
  }

  function teclas(e: React.KeyboardEvent) {
    const docs = resultado?.documentos ?? [];
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelecionado((i) => Math.min(i + 1, docs.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelecionado((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter" && docs[selecionado]) {
      e.preventDefault();
      executar(e.ctrlKey ? "mostrar_na_pasta" : "abrir_documento", docs[selecionado].id);
    } else if (e.key === "Escape") {
      if (nomeVisao !== null) setNomeVisao(null);
      else if (filtros.texto) setFiltros((f) => ({ ...f, texto: "" }));
      else onFechar();
    }
  }

  const detalhesOrdenadas = resultado
    ? Object.keys(resultado.detalhes).sort((a, b) => {
        const pa = PRIMEIRAS.indexOf(a);
        const pb = PRIMEIRAS.indexOf(b);
        if (pa >= 0 || pb >= 0) return (pa < 0 ? 99 : pa) - (pb < 0 ? 99 : pb);
        return rotuloDetalhe(a).localeCompare(rotuloDetalhe(b), "pt-BR");
      })
    : [];

  function grupo(
    titulo: string,
    chave: string,
    valores: Contagem[],
    marcado: (v: string) => boolean,
    aoClicar: (v: string) => void,
    rotulo: (v: string) => string = (v) => v,
    dica: (v: string) => string = () => "",
  ) {
    if (!valores.length) return null;
    const aberta = abertas.includes(chave);
    const visiveis = aberta ? valores : valores.slice(0, VALORES_VISIVEIS);
    return (
      <div className="grupo-filtro" key={chave}>
        <h4>{titulo}</h4>
        <ul>
          {visiveis.map((c) => (
            <li
              key={c.valor}
              className={marcado(c.valor) ? "marcado" : ""}
              title={dica(c.valor)}
              onClick={() => aoClicar(c.valor)}
            >
              <span className="caixa" aria-hidden="true">
                {marcado(c.valor) && <Icone nome="certo" tamanho={11} />}
              </span>
              <span className="rotulo">{rotulo(c.valor)}</span>
              <span className="qtd">{c.quantidade}</span>
            </li>
          ))}
        </ul>
        {valores.length > VALORES_VISIVEIS && (
          <button
            className="discreto pequeno"
            onClick={() =>
              setAbertas((l) => (aberta ? l.filter((x) => x !== chave) : [...l, chave]))
            }
          >
            {aberta ? "Ver menos" : `Ver todos (${valores.length})`}
          </button>
        )}
      </div>
    );
  }

  return (
    <section className="cartao busca">
      <div className="busca-topo">
        <input
          ref={entrada}
          className="busca-entrada"
          placeholder="Buscar por nome, cliente, tipo de arquivo, competência ou texto do documento… (Ctrl + K)"
          value={filtros.texto}
          onChange={(e) => setFiltros((f) => ({ ...f, texto: e.target.value }))}
          onKeyDown={teclas}
        />
        <button className="secundario" onClick={onFechar} title="Fechar a busca (Esc com a caixa vazia)">
          <Icone nome="fechar" tamanho={14} /> Fechar busca
        </button>
      </div>

      <div className="visoes-linha">
        {visoes.length > 0 && <span className="visoes-titulo">Visões:</span>}
        {visoes.map((v) => (
          <span
            key={v.id}
            className={`visao-chip ${visaoAtual?.id === v.id ? "atual" : ""}`}
            title={`Abrir a visão "${v.nome}"`}
          >
            <button className="visao-abrir" onClick={() => abrirVisao(v)}>
              <Icone nome="visao" tamanho={12} /> {v.nome} <span className="qtd">{v.total}</span>
            </button>
            <button
              className="visao-excluir"
              title="Excluir esta visão"
              aria-label={`Excluir a visão ${v.nome}`}
              onClick={() => excluirVisao(v)}
            >
              <Icone nome="fechar" tamanho={12} />
            </button>
          </span>
        ))}
        <span className="visoes-acoes">
          {nomeVisao === null ? (
            visaoAtual && mesmosFiltros(visaoAtual.filtros, filtros) ? (
              <span className="dica">Visão aberta: {visaoAtual.nome}</span>
            ) : visaoAtual ? (
              <>
                <button className="pequeno" onClick={() => (setComoNova(false), setNomeVisao(visaoAtual.nome))}>
                  Atualizar visão “{visaoAtual.nome}”
                </button>
                <button className="secundario pequeno" onClick={() => (setComoNova(true), setNomeVisao(""))}>
                  Salvar como nova visão…
                </button>
              </>
            ) : (
              (filtros.texto.trim() !== "" || temFiltro) && (
                <button className="secundario pequeno" onClick={() => (setComoNova(true), setNomeVisao(""))}>
                  <Icone nome="visao" tamanho={12} /> Salvar como visão…
                </button>
              )
            )
          ) : (
            <form
              className="visao-form"
              onSubmit={(e) => {
                e.preventDefault();
                salvarVisao();
              }}
            >
              <input
                autoFocus
                placeholder="Nome da visão (ex.: DAS 2026 – fora do padrão)"
                value={nomeVisao}
                maxLength={80}
                onChange={(e) => setNomeVisao(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), setNomeVisao(null))}
              />
              <button className="pequeno" type="submit" disabled={!nomeVisao.trim()}>
                {visaoAtual && !comoNova ? "Atualizar" : "Salvar"}
              </button>
              <button className="discreto pequeno" type="button" onClick={() => setNomeVisao(null)}>
                Cancelar
              </button>
            </form>
          )}
        </span>
      </div>

      {temFiltro && (
        <div className="filtros-ativos">
          {filtros.pasta !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, pasta: null }))}>
              Gabinete: {resultado?.gabinetes[filtros.pasta] ?? filtros.pasta} <Icone nome="fechar" tamanho={11} />
            </span>
          )}
          {filtros.situacao !== null && (
            <span
              className="filtro-ativo"
              onClick={() => setFiltros((f) => ({ ...f, situacao: null }))}
            >
              Situação: {SITUACOES[filtros.situacao]?.nome ?? filtros.situacao} <Icone nome="fechar" tamanho={11} />
            </span>
          )}
          {filtros.formato !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, formato: null }))}>
              Formato: {filtros.formato.toUpperCase()} <Icone nome="fechar" tamanho={11} />
            </span>
          )}
          {filtros.leitura !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, leitura: null }))}>
              Conteúdo: {LEITURAS[filtros.leitura] ?? filtros.leitura} <Icone nome="fechar" tamanho={11} />
            </span>
          )}
          {Object.entries(filtros.detalhes).flatMap(([detalhe, valores]) =>
            valores.map((v) => (
              <span key={detalhe + v} className="filtro-ativo" onClick={() => alternarValor(detalhe, v)}>
                {rotuloDetalhe(detalhe)}: {v} <Icone nome="fechar" tamanho={11} />
              </span>
            )),
          )}
          <button
            className="discreto pequeno"
            onClick={() =>
              setFiltros((f) => ({
                ...f,
                pasta: null,
                situacao: null,
                formato: null,
                leitura: null,
                detalhes: {},
              }))
            }
          >
            Limpar filtros
          </button>
        </div>
      )}

      {erro && <p className="erro">{erro}</p>}

      {resultado && (
        <div className="busca-grade">
          <aside className="busca-filtros">
            {resultado.pastas.length > 1 || filtros.pasta !== null
              ? grupo(
                  "Gabinete",
                  "pasta",
                  resultado.pastas,
                  (v) => filtros.pasta === v,
                  (v) => setFiltros((f) => ({ ...f, pasta: f.pasta === v ? null : v })),
                  (v) => resultado.gabinetes[v] ?? v.split(/[\\/]/).pop() ?? v,
                  (v) => v,
                )
              : null}
            {grupo(
              "Situação",
              "situacao",
              resultado.situacoes,
              (v) => filtros.situacao === v,
              (v) => setFiltros((f) => ({ ...f, situacao: f.situacao === v ? null : v })),
              (v) => SITUACOES[v]?.nome ?? v,
            )}
            {grupo(
              "Formato",
              "formato",
              resultado.formatos.filter((c) => c.valor !== ""),
              (v) => filtros.formato === v,
              (v) => setFiltros((f) => ({ ...f, formato: f.formato === v ? null : v })),
              (v) => v.toUpperCase(),
            )}
            {grupo(
              "Conteúdo",
              "leitura",
              resultado.leituras,
              (v) => filtros.leitura === v,
              (v) => setFiltros((f) => ({ ...f, leitura: f.leitura === v ? null : v })),
              (v) => LEITURAS[v] ?? v,
            )}
            {detalhesOrdenadas.map((detalhe) =>
              grupo(
                rotuloDetalhe(detalhe),
                detalhe,
                resultado.detalhes[detalhe],
                (v) => (filtros.detalhes[detalhe] ?? []).includes(v),
                (v) => alternarValor(detalhe, v),
                (v) => v,
                (v) => (detalhe === "tipo_arquivo" ? resultado.rotulos.tipos[v] ?? "" : ""),
              ),
            )}
          </aside>

          <div className="busca-resultados">
            <p className="dica">
              {resultado.total === 0
                ? "Nenhum documento encontrado."
                : resultado.total === 1
                  ? "1 documento"
                  : `${resultado.total} documentos` +
                    (resultado.total > LIMITE ? ` (mostrando os ${LIMITE} primeiros)` : "")}
              {resultado.pelo_conteudo > 0 &&
                ` · ${resultado.pelo_nome} pelo nome ou ficha, ${resultado.pelo_conteudo} só pelo conteúdo`}
              {resultado.total > 0 &&
                " · ↑ ↓ para escolher · Enter abre · Ctrl + Enter mostra na pasta"}
            </p>
            {resultado.tolerancia?.length > 0 && (
              <p className="tolerancia" title="Abreviações cadastradas no esquema e palavras parecidas (erros de digitação)">
                Também procurado: {resultado.tolerancia.join(" · ")}
              </p>
            )}
            {resultado.documentos.length > 0 && (
              <div className="resultados" ref={lista} role="listbox" aria-label="Documentos encontrados">
                {resultado.documentos.map((d, i) => {
                  const { nome, pastas } = separar(d.caminho, d.pasta);
                  const sit = SITUACOES[d.situacao ?? "sem_esquema"];
                  return (
                    <div
                      key={d.id}
                      role="option"
                      aria-selected={i === selecionado}
                      className={`resultado ${i === selecionado ? "selecionada" : ""}`}
                      onClick={() => setSelecionado(i)}
                      onDoubleClick={() => executar("abrir_documento", d.id)}
                    >
                      <Icone nome="documento" className="resultado-icone" cheio={i === selecionado} />
                      <div className="nome-resultado">
                        <div className="resultado-titulo">
                          <strong>{nome}</strong>
                          {sit && (
                            <span className={`selo ${sit.classe}`} title={d.motivo ?? ""}>
                              {sit.nome}
                            </span>
                          )}
                        </div>
                        <span className="caminho" title={d.caminho}>
                          {resultado.gabinetes[d.pasta] ? `${resultado.gabinetes[d.pasta]} · ` : ""}
                          {pastas}
                        </span>
                        {d.trecho && (
                          <div className="trecho">
                            {d.pagina ? (
                              <span className="pagina">
                                p. {d.pagina}
                                {d.paginas_achadas > 1 && ` (+${d.paginas_achadas - 1})`}
                              </span>
                            ) : null}
                            <Trecho texto={d.trecho} />
                          </div>
                        )}
                        <div className="ficha">
                          {d.ficha
                            .filter((v) => v.detalhe !== "gaveta")
                            .map((v) => (
                              <span
                                key={v.detalhe + v.valor}
                                className={`valor ${v.origem === "manual" ? "manual" : ""}`}
                                title={
                                  v.detalhe === "tipo_arquivo"
                                    ? resultado.rotulos.tipos[v.valor] ?? ""
                                    : ""
                                }
                              >
                                <small>{rotuloDetalhe(v.detalhe)}</small> {v.valor}
                              </span>
                            ))}
                        </div>
                      </div>
                      <div className="botoes">
                        <button className="pequeno" onClick={() => executar("abrir_documento", d.id)}>
                          <Icone nome="abrir" tamanho={13} /> Abrir
                        </button>
                        <button
                          className="secundario pequeno"
                          onClick={() => executar("mostrar_na_pasta", d.id)}
                        >
                          <Icone nome="pasta" tamanho={13} /> Mostrar na pasta
                        </button>
                        <button
                          className="secundario pequeno"
                          title="Mostrar o documento na navegação (gaveta, pasta e arquivo)"
                          onClick={() => onIrPara({ raiz: d.pasta, caminho: d.caminho, documentoId: d.id, pagina: d.pagina })}
                        >
                          <Icone nome="ir" tamanho={13} /> Ir para
                        </button>
                        {d.situacao && (
                          <button className="secundario pequeno" onClick={() => onFicha(d.id)}>
                            <Icone nome="etiqueta" tamanho={13} /> Ficha…
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </section>
  );
});

export default TelaBusca;
