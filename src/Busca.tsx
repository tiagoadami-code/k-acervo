import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type ValorFicha = { faceta: string; valor: string; origem: string };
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
  facetas: Record<string, Contagem[]>;
  situacoes: Contagem[];
  pastas: Contagem[];
  formatos: Contagem[];
  leituras: Contagem[];
  rotulos: { facetas: Record<string, string>; tipos: Record<string, string> };
  acervos: Record<string, string>;
  pelo_nome: number;
  pelo_conteudo: number;
};
type Filtros = {
  texto: string;
  pasta: string | null;
  situacao: string | null;
  formato: string | null;
  leitura: string | null;
  facetas: Record<string, string[]>;
};

const SITUACOES: Record<string, { nome: string; classe: string }> = {
  no_padrao: { nome: "No padrão", classe: "ok" },
  fora_do_padrao: { nome: "Fora do padrão", classe: "falha" },
  fora_do_lugar: { nome: "Fora do lugar", classe: "alerta" },
  excecao: { nome: "Exceção", classe: "" },
  sem_esquema: { nome: "Sem esquema", classe: "" },
};

const LEITURAS: Record<string, string> = {
  lido: "Texto lido",
  sem_texto: "Sem texto (imagem)",
  protegido: "Com senha",
  erro: "Erro de leitura",
  pendente: "Na fila para ler",
  nao_lido: "Formato não lido",
};

const LIMITE = 200;
const VALORES_VISIVEIS = 8;
/** Facetas que aparecem primeiro nos filtros. */
const PRIMEIRAS = ["tipo_documento", "dossie"];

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
};

const TelaBusca = forwardRef<BuscaRef, Props>(function TelaBusca({ onFicha, onFechar, onIrPara, versao }, ref) {
  const [filtros, setFiltros] = useState<Filtros>({
    texto: "",
    pasta: null,
    situacao: null,
    formato: null,
    leitura: null,
    facetas: {},
  });
  const [resultado, setResultado] = useState<Resultado | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [selecionado, setSelecionado] = useState(0);
  const [abertas, setAbertas] = useState<string[]>([]);
  const entrada = useRef<HTMLInputElement>(null);
  const lista = useRef<HTMLTableSectionElement>(null);

  useImperativeHandle(ref, () => ({
    focar: () => {
      entrada.current?.focus();
      entrada.current?.select();
    },
  }));

  // Busca 200 ms depois da última tecla.
  useEffect(() => {
    const t = setTimeout(() => {
      invoke<Resultado>("buscar", { filtros, limite: LIMITE })
        .then((r) => {
          setResultado(r);
          setSelecionado(0);
          setErro(null);
        })
        .catch((e) => setErro(String(e)));
    }, 200);
    return () => clearTimeout(t);
  }, [filtros, versao]);

  useEffect(() => {
    entrada.current?.focus();
  }, []);

  useEffect(() => {
    lista.current?.children[selecionado]?.scrollIntoView({ block: "nearest" });
  }, [selecionado]);

  const rotuloFaceta = (f: string) => resultado?.rotulos.facetas[f] ?? f;
  const temFiltro =
    filtros.pasta !== null ||
    filtros.situacao !== null ||
    filtros.formato !== null ||
    filtros.leitura !== null ||
    Object.keys(filtros.facetas).length > 0;

  function alternarValor(faceta: string, valor: string) {
    setFiltros((f) => {
      const atuais = f.facetas[faceta] ?? [];
      const novos = atuais.includes(valor) ? atuais.filter((v) => v !== valor) : [...atuais, valor];
      const facetas = { ...f.facetas };
      if (novos.length) facetas[faceta] = novos;
      else delete facetas[faceta];
      return { ...f, facetas };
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
      if (filtros.texto) setFiltros((f) => ({ ...f, texto: "" }));
      else onFechar();
    }
  }

  const facetasOrdenadas = resultado
    ? Object.keys(resultado.facetas).sort((a, b) => {
        const pa = PRIMEIRAS.indexOf(a);
        const pb = PRIMEIRAS.indexOf(b);
        if (pa >= 0 || pb >= 0) return (pa < 0 ? 99 : pa) - (pb < 0 ? 99 : pb);
        return rotuloFaceta(a).localeCompare(rotuloFaceta(b), "pt-BR");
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
              <span className="caixa">{marcado(c.valor) ? "☑" : "☐"}</span>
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
          placeholder="Buscar por nome, cliente, tipo de documento, competência ou texto do documento… (Ctrl + K)"
          value={filtros.texto}
          onChange={(e) => setFiltros((f) => ({ ...f, texto: e.target.value }))}
          onKeyDown={teclas}
        />
        <button className="discreto" onClick={onFechar}>Fechar busca</button>
      </div>

      {temFiltro && (
        <div className="filtros-ativos">
          {filtros.pasta !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, pasta: null }))}>
              Acervo: {resultado?.acervos[filtros.pasta] ?? filtros.pasta} ✕
            </span>
          )}
          {filtros.situacao !== null && (
            <span
              className="filtro-ativo"
              onClick={() => setFiltros((f) => ({ ...f, situacao: null }))}
            >
              Situação: {SITUACOES[filtros.situacao]?.nome ?? filtros.situacao} ✕
            </span>
          )}
          {filtros.formato !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, formato: null }))}>
              Formato: {filtros.formato.toUpperCase()} ✕
            </span>
          )}
          {filtros.leitura !== null && (
            <span className="filtro-ativo" onClick={() => setFiltros((f) => ({ ...f, leitura: null }))}>
              Conteúdo: {LEITURAS[filtros.leitura] ?? filtros.leitura} ✕
            </span>
          )}
          {Object.entries(filtros.facetas).flatMap(([faceta, valores]) =>
            valores.map((v) => (
              <span key={faceta + v} className="filtro-ativo" onClick={() => alternarValor(faceta, v)}>
                {rotuloFaceta(faceta)}: {v} ✕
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
                facetas: {},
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
                  "Acervo",
                  "pasta",
                  resultado.pastas,
                  (v) => filtros.pasta === v,
                  (v) => setFiltros((f) => ({ ...f, pasta: f.pasta === v ? null : v })),
                  (v) => resultado.acervos[v] ?? v.split(/[\\/]/).pop() ?? v,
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
            {facetasOrdenadas.map((faceta) =>
              grupo(
                rotuloFaceta(faceta),
                faceta,
                resultado.facetas[faceta],
                (v) => (filtros.facetas[faceta] ?? []).includes(v),
                (v) => alternarValor(faceta, v),
                (v) => v,
                (v) => (faceta === "tipo_documento" ? resultado.rotulos.tipos[v] ?? "" : ""),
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
            {resultado.documentos.length > 0 && (
              <table className="resultados">
                <tbody ref={lista}>
                  {resultado.documentos.map((d, i) => {
                    const { nome, pastas } = separar(d.caminho, d.pasta);
                    const sit = SITUACOES[d.situacao ?? "sem_esquema"];
                    return (
                      <tr
                        key={d.id}
                        className={i === selecionado ? "selecionada" : ""}
                        onClick={() => setSelecionado(i)}
                        onDoubleClick={() => executar("abrir_documento", d.id)}
                      >
                        <td className="nome-resultado">
                          <strong>{nome}</strong>
                          <span className="caminho" title={d.caminho}>
                            {resultado.acervos[d.pasta] ? `${resultado.acervos[d.pasta]} · ` : ""}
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
                              .filter((v) => v.faceta !== "dossie")
                              .map((v) => (
                                <span
                                  key={v.faceta + v.valor}
                                  className={`valor ${v.origem === "manual" ? "manual" : ""}`}
                                  title={
                                    v.faceta === "tipo_documento"
                                      ? resultado.rotulos.tipos[v.valor] ?? ""
                                      : ""
                                  }
                                >
                                  <small>{rotuloFaceta(v.faceta)}</small> {v.valor}
                                </span>
                              ))}
                          </div>
                        </td>
                        <td>
                          {sit && (
                            <span className={`selo ${sit.classe}`} title={d.motivo ?? ""}>
                              {sit.nome}
                            </span>
                          )}
                        </td>
                        <td className="botoes">
                          <button className="pequeno" onClick={() => executar("abrir_documento", d.id)}>
                            Abrir
                          </button>
                          <button
                            className="secundario pequeno"
                            onClick={() => executar("mostrar_na_pasta", d.id)}
                          >
                            Mostrar na pasta
                          </button>
                          <button
                            className="secundario pequeno"
                            title="Mostrar o documento na navegação (dossiê, pasta e arquivo)"
                            onClick={() => onIrPara({ raiz: d.pasta, caminho: d.caminho, documentoId: d.id, pagina: d.pagina })}
                          >
                            Ir para
                          </button>
                          {d.situacao && (
                            <button className="secundario pequeno" onClick={() => onFicha(d.id)}>
                              Ficha…
                            </button>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </section>
  );
});

export default TelaBusca;
