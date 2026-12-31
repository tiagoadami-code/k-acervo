import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, open } from "@tauri-apps/plugin-dialog";
import type { Ficha } from "./Ficha";
import type { Proposta } from "./Renomear";
import { Icone } from "./Icones";
import Previa from "./Previa";

type ArquivoEntrada = {
  id: number;
  nome: string;
  caminho: string;
  tamanho: number;
  modificado_em: number;
  subpasta: string;
  na_nuvem: boolean;
};
type Caixa = {
  raiz: string;
  gabinete: string;
  pasta: string | null;
  sugestao: string;
  pasta_existe: boolean;
  nome_gaveta: string | null;
  gavetas: string[];
  arquivos: ArquivoEntrada[];
  atualizacao: string[];
};
type Aberto = {
  ficha: Ficha;
  gaveta: string | null;
  valores: Record<string, string>;
  pastas: Record<string, string[]>;
  copia_de: string | null;
};
type Conferencia = {
  campos: { codigo: string; obrigatorio: boolean; formato: string | null }[];
  proposta: Proposta | null;
  falta: string | null;
};

const TIPO = "tipo_arquivo";
/** Opção "Novo…": um texto que não serve como nome de pasta no Windows. */
const NOVO = "<novo>";
const DICAS: Record<string, string> = {
  periodo: "AAAA-MM ou AAAA",
  numero: "Número",
  texto: "Texto livre",
};

type Props = { versao: number; onMudou: () => void; onHistorico: () => void };

/** Caixa de entrada: arquivos novos à espera de gaveta, tipo e nome. Só move com confirmação. */
export default function Entrada({ versao, onMudou, onHistorico }: Props) {
  const [caixas, setCaixas] = useState<Caixa[] | null>(null);
  const [selecionado, setSelecionado] = useState<number | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [mensagem, setMensagem] = useState<string | null>(null);
  const [adicionados, setAdicionados] = useState(0);

  const carregar = useCallback(async () => {
    try {
      setCaixas(await invoke<Caixa[]>("listar_entradas"));
    } catch (e) {
      setErro(String(e));
    }
  }, []);
  useEffect(() => {
    carregar();
  }, [carregar, versao]);

  const todos = (caixas ?? []).flatMap((c) => c.arquivos.map((arquivo) => ({ caixa: c, arquivo })));
  const atual = todos.find((t) => t.arquivo.id === selecionado) ?? todos[0];

  function arquivado(id: number, destino: string) {
    // Segue para o próximo da lista.
    const i = todos.findIndex((t) => t.arquivo.id === id);
    setSelecionado((todos[i + 1] ?? todos[i - 1])?.arquivo.id ?? null);
    setMensagem(destino);
    setAdicionados(0);
    carregar();
    onMudou();
  }

  function mover(passo: number) {
    const i = todos.findIndex((t) => t.arquivo.id === atual?.arquivo.id);
    const alvo = todos[Math.min(todos.length - 1, Math.max(0, i + passo))];
    if (alvo) setSelecionado(alvo.arquivo.id);
  }

  const abrir = (id: number) =>
    invoke("abrir_documento", { documentoId: id }).catch((e) => setErro(String(e)));

  if (!caixas) return erro ? <p className="erro">{erro}</p> : <p className="vazio">Abrindo…</p>;

  async function adicionar(c: Caixa) {
    try {
      const arquivos = await open({
        multiple: true,
        title: `Adicionar arquivos à caixa de entrada de ${c.gabinete}`,
      });
      if (!arquivos?.length) return;
      const r = await invoke<{ copiados: number; falhas: string[] }>("adicionar_entrada", {
        raiz: c.raiz,
        arquivos,
      });
      setErro(r.falhas.length ? `Não foi possível adicionar: ${r.falhas.join("; ")}` : null);
      setAdicionados(r.copiados);
      setMensagem(null);
    } catch (e) {
      setErro(String(e));
    }
  }

  const semCaixa = caixas.filter((c) => !c.pasta || !c.pasta_existe);
  const prontas = caixas.filter((c) => c.pasta && c.pasta_existe);
  return (
    <div className="navegacao">
      {erro && (
        <p className="erro entrada-aviso" onClick={() => setErro(null)} title="Clique para fechar">
          {erro} <Icone nome="fechar" tamanho={12} />
        </p>
      )}
      {mensagem && (
        <p className="entrada-feito" role="status">
          <Icone nome="certo" tamanho={14} />
          <span className="caminho">{mensagem}</span>
          <button className="discreto pequeno" onClick={onHistorico}>
            Ver no Histórico
          </button>
        </p>
      )}
      {prontas.length > 0 && (
        <div className="entrada-adicionar">
          {prontas.map((c) => (
            <button
              key={c.raiz}
              className="secundario pequeno"
              onClick={() => adicionar(c)}
              title={`Copia os arquivos escolhidos para ${c.pasta}. Os originais ficam onde estão.`}
            >
              Adicionar arquivos{prontas.length > 1 ? ` a ${c.gabinete}` : ""}…
            </button>
          ))}
          {adicionados > 0 && (
            <small role="status">
              {adicionados === 1 ? "1 arquivo copiado" : `${adicionados} arquivos copiados`} para a
              caixa. A lista se atualiza em poucos segundos; os originais continuam onde estavam.
            </small>
          )}
        </div>
      )}
      {caixas.length === 0 && (
        <section className="cartao">
          <p className="vazio">Vigie uma pasta com esquema para usar a caixa de entrada.</p>
        </section>
      )}
      {caixas
        .filter((c) => c.atualizacao.length > 0)
        .map((c) => (
          <AtualizarEsquema key={c.raiz} caixa={c} onFeito={() => (carregar(), onMudou())} onErro={setErro} />
        ))}
      {semCaixa.map((c) => (
        <DefinirCaixa key={c.raiz} caixa={c} onDefinida={() => (carregar(), onMudou())} onErro={setErro} />
      ))}
      {caixas.length > semCaixa.length && todos.length === 0 && (
        <section className="cartao">
          <h2>Nada para arquivar</h2>
          {prontas.map((c) => (
            <p key={c.raiz} className="dica">
              Os arquivos colocados em <strong>{c.pasta}</strong> ({c.gabinete}) aparecem aqui
              poucos segundos depois.
            </p>
          ))}
        </section>
      )}
      {atual && (
        <div className="nav-areas entrada-areas">
          <div className="nav-area">
            <div className="nav-cabeca">
              <h3>Caixa de entrada</h3>
              <span className="contagem">
                {todos.length} {todos.length === 1 ? "arquivo" : "arquivos"}
              </span>
            </div>
            <div
              className="nav-lista"
              tabIndex={0}
              onKeyDown={(e) => {
                if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
                e.preventDefault();
                mover(e.key === "ArrowDown" ? 1 : -1);
              }}
            >
              {todos.map(({ caixa, arquivo: a }, i) => (
                <div key={a.id}>
                  {caixas.length > 1 && todos[i - 1]?.caixa !== caixa && (
                    <div className="nav-grupo">{caixa.gabinete}</div>
                  )}
                  <div
                    className={`nav-item duas-linhas ${a.id === atual.arquivo.id ? "escolhido" : ""}`}
                    onClick={() => setSelecionado(a.id)}
                    onDoubleClick={() => abrir(a.id)}
                    title={a.caminho}
                  >
                    <Icone nome="documento" className="icone" cheio={a.id === atual.arquivo.id} />
                    <span className="nome">
                      <span className="nome-texto">{a.nome}</span>
                      <small className="local">
                        {[a.subpasta, new Date(a.modificado_em).toLocaleDateString("pt-BR"), a.na_nuvem && "só na nuvem"]
                          .filter(Boolean)
                          .join(" · ")}
                      </small>
                    </span>
                  </div>
                </div>
              ))}
            </div>
          </div>
          <Formulario
            key={`${atual.arquivo.id} ${atual.caixa.atualizacao.length}`}
            caixa={atual.caixa}
            arquivo={atual.arquivo}
            onArquivado={(destino) => arquivado(atual.arquivo.id, destino)}
          />
          <div className="nav-area">
            <Previa
              documentoId={atual.arquivo.id}
              versaoArquivo={`${atual.arquivo.modificado_em}-${atual.arquivo.tamanho}`}
              pagina={null}
              onAbrir={() => abrir(atual.arquivo.id)}
            />
          </div>
        </div>
      )}
    </div>
  );
}

type PropsForm = { caixa: Caixa; arquivo: ArquivoEntrada; onArquivado: (destino: string) => void };

function Formulario({ caixa, arquivo, onArquivado }: PropsForm) {
  const [aberto, setAberto] = useState<Aberto | null>(null);
  const [gaveta, setGaveta] = useState("");
  const [valores, setValores] = useState<Record<string, string>>({});
  const [conferencia, setConferencia] = useState<Conferencia | null>(null);
  /** A proposta na tela corresponde ao que está preenchido? Só então dá para confirmar. */
  const [emDia, setEmDia] = useState(false);
  const [destino, setDestino] = useState("");
  const [fazendo, setFazendo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  /** Detalhes de pasta (ex.: Tema) em que a pessoa está digitando um nome novo. */
  const [novos, setNovos] = useState<Record<string, boolean>>({});
  const pedido = useRef(0);

  useEffect(() => {
    invoke<Aberto>("abrir_entrada", { documentoId: arquivo.id })
      .then((a) => {
        setGaveta(a.gaveta ?? "");
        setValores(a.valores);
        setAberto(a);
      })
      .catch((e) => setErro(String(e)));
  }, [arquivo.id]);

  // Confere 200 ms depois da última mudança. Só vale a resposta mais recente.
  useEffect(() => {
    if (!aberto) return;
    const n = ++pedido.current;
    setEmDia(false);
    const t = setTimeout(() => {
      invoke<Conferencia>("conferir_entrada", { documentoId: arquivo.id, escolha: { gaveta, valores } })
        .then((c) => {
          if (n !== pedido.current) return;
          setErro(null);
          setConferencia(c);
          setDestino((d) => {
            const opcoes = c.proposta?.opcoes ?? [];
            if (opcoes.length === 1) return opcoes[0].caminho;
            return opcoes.some((o) => o.caminho === d) ? d : "";
          });
          setEmDia(true);
        })
        .catch((e) => n === pedido.current && setErro(String(e)));
    }, 200);
    return () => clearTimeout(t);
  }, [aberto, arquivo.id, gaveta, valores]);

  const definir = (codigo: string, valor: string) => setValores((v) => ({ ...v, [codigo]: valor }));
  const detalhe = (codigo: string) => aberto?.ficha.detalhes.find((d) => d.codigo === codigo);
  const proposta = conferencia?.proposta ?? null;
  const opcao = proposta?.opcoes.find((o) => o.caminho === destino);
  /** Pasta nova num gabinete sem gavetas (ex.: tema novo): só com o clique no botão. */
  const soNoBotao = !caixa.nome_gaveta && !!opcao?.pasta_nova;
  const pronto = emDia && !fazendo && !!opcao && !opcao.impedimento;

  async function arquivar(e: React.FormEvent) {
    e.preventDefault();
    if (!pronto || !proposta || !opcao) return;
    setFazendo(true);
    setErro(null);
    try {
      await invoke("arquivar_entrada", {
        documentoId: arquivo.id,
        escolha: { gaveta, valores },
        caminhoAntes: proposta.caminho_antes,
        destino: opcao.caminho,
      });
      onArquivado(opcao.caminho);
    } catch (falha) {
      setErro(String(falha));
      setFazendo(false);
    }
  }

  function campo(codigo: string, formato?: string | null) {
    const d = detalhe(codigo);
    const valor = valores[codigo] ?? "";
    // Detalhe que dá nome à pasta do primeiro nível: as que existem, ou uma nova.
    const pastas = aberto?.pastas[codigo];
    if (d && pastas) {
      const naLista = pastas.find((p) => p.localeCompare(valor, "pt-BR", { sensitivity: "base" }) === 0);
      const digitando = novos[codigo] || (!!valor && !naLista);
      return (
        <>
          <select
            value={digitando ? NOVO : (naLista ?? "")}
            onChange={(e) => {
              const novo = e.target.value === NOVO;
              setNovos((n) => ({ ...n, [codigo]: novo }));
              definir(codigo, novo ? "" : e.target.value);
            }}
          >
            <option value="">— escolha —</option>
            {pastas.map((p) => (
              <option key={p}>{p}</option>
            ))}
            <option value={NOVO}>Novo…</option>
          </select>
          {digitando && (
            <input
              autoFocus={novos[codigo]}
              aria-label={`${d.nome}: nome novo`}
              placeholder="Nome novo"
              value={valor}
              onChange={(e) => definir(codigo, e.target.value)}
            />
          )}
        </>
      );
    }
    if (d && d.opcoes.length > 0 && !d.aceita_novos) {
      return (
        <select value={valor} onChange={(e) => definir(codigo, e.target.value)}>
          <option value="">— escolha —</option>
          {d.opcoes.map((o) => (
            <option key={o.valor} value={o.valor}>
              {o.rotulo ? `${o.valor} — ${o.rotulo}` : o.valor}
            </option>
          ))}
        </select>
      );
    }
    // Uma data lida do nome pode ter só ano e mês: aí o campo é de texto.
    if (d?.tipo === "data" && (valor === "" || valor.length === 10)) {
      return <input type="date" value={valor} onChange={(e) => definir(codigo, e.target.value)} />;
    }
    return (
      <>
        <input
          value={valor}
          placeholder={formato ?? DICAS[d?.tipo ?? "texto"] ?? "Digite ou escolha"}
          list={d?.opcoes.length ? `opcoes-${codigo}` : undefined}
          onChange={(e) => definir(codigo, e.target.value)}
        />
        {!!d?.opcoes.length && (
          <datalist id={`opcoes-${codigo}`}>
            {d.opcoes.map((o) => (
              <option key={o.valor} value={o.valor} />
            ))}
          </datalist>
        )}
      </>
    );
  }

  return (
    <form
      className="nav-area entrada-form"
      onSubmit={arquivar}
      onKeyDown={(e) => {
        if (e.key === "Enter" && soNoBotao && !(e.target instanceof HTMLButtonElement)) e.preventDefault();
      }}
    >
      <div className="nav-cabeca">
        <h3>Arquivar</h3>
      </div>
      <div className="nav-ativa">
        <small>Nome atual</small>
        <strong title={arquivo.nome}>{arquivo.nome}</strong>
      </div>
      <div className="entrada-campos">
        {aberto?.copia_de && (
          <p className="entrada-copia">
            <Icone nome="alerta" tamanho={13} /> Já existe um documento com o mesmo conteúdo:
            <span className="caminho">{aberto.copia_de}</span>
          </p>
        )}
        {aberto && (
          <>
            {caixa.nome_gaveta && (
              <label>
                <span>{caixa.nome_gaveta} *</span>
                <select autoFocus value={gaveta} onChange={(e) => setGaveta(e.target.value)}>
                  <option value="">— escolha —</option>
                  {caixa.gavetas.map((g) => (
                    <option key={g}>{g}</option>
                  ))}
                </select>
              </label>
            )}
            <label>
              <span>{detalhe(TIPO)?.nome ?? "Tipo de arquivo"} *</span>
              {campo(TIPO)}
            </label>
            {conferencia?.campos.map((c) => (
              <label key={c.codigo}>
                <span>
                  {detalhe(c.codigo)?.nome ?? c.codigo}
                  {c.obrigatorio ? " *" : <small> (opcional)</small>}
                </span>
                {campo(c.codigo, c.formato)}
              </label>
            ))}
          </>
        )}
      </div>
      <div className="entrada-proposta">
        {proposta ? (
          <dl>
            <dt>Nome novo</dt>
            <dd>{proposta.nome_depois}</dd>
            <dt>Pasta</dt>
            <dd>
              {proposta.opcoes.length > 1 ? (
                <select aria-label="Pasta de destino" value={destino} onChange={(e) => setDestino(e.target.value)}>
                  <option value="">— escolha a pasta —</option>
                  {proposta.opcoes.map((o) => (
                    <option key={o.caminho} value={o.caminho}>
                      {o.pasta}
                    </option>
                  ))}
                </select>
              ) : (
                opcao?.pasta
              )}
              {opcao?.pasta_nova && <small className="dica"> (será criada{soNoBotao && "; confirme no botão"})</small>}
            </dd>
          </dl>
        ) : (
          <p className="dica">{conferencia?.falta ?? "Conferindo…"}</p>
        )}
        {opcao?.impedimento && <p className="erro">{opcao.impedimento}</p>}
        {erro && <p className="erro">{erro}</p>}
        <button type="submit" disabled={!pronto} title={`Renomear e mover o arquivo${soNoBotao ? "" : " (Enter)"}`}>
          <Icone nome="certo" tamanho={14} /> {fazendo ? "Arquivando…" : "Confirmar e arquivar"}
        </button>
      </div>
    </form>
  );
}

type PropsAtualizar = { caixa: Caixa; onFeito: () => void; onErro: (e: string) => void };

/** O modelo do app tem pastas novas para este gabinete: mostra o que muda e pede confirmação. */
function AtualizarEsquema({ caixa, onFeito, onErro }: PropsAtualizar) {
  async function atualizar() {
    const ok = await ask(
      `Atualizar o esquema de ${caixa.gabinete}?\n\n` +
        "• O arquivo k-acervo.esquema.toml recebe as mudanças listadas na tela (dá para desfazer no Cadastro do esquema).\n" +
        "• Nenhum documento é movido e nenhuma pasta é criada agora.\n\n" +
        "Se outros computadores usam este gabinete, atualize antes o K-Acervo neles.",
      { title: "Atualizar o esquema?", kind: "warning", okLabel: "Atualizar", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    try {
      await invoke("atualizar_esquema", { raiz: caixa.raiz, mudancas: caixa.atualizacao });
      onFeito();
    } catch (e) {
      onErro(String(e));
    }
  }
  return (
    <section className="cartao entrada-definir entrada-atualizar">
      <h2>{caixa.gabinete}: há uma atualização do esquema</h2>
      <details>
        <summary>Ver o que muda ({caixa.atualizacao.length})</summary>
        <ul>
          {caixa.atualizacao.map((m) => (
            <li key={m}>{m}</li>
          ))}
        </ul>
      </details>
      <div>
        <button onClick={atualizar}>Atualizar o esquema…</button>
      </div>
    </section>
  );
}

type PropsDefinir = { caixa: Caixa; onDefinida: () => void; onErro: (e: string) => void };

/** Gabinete sem caixa de entrada no esquema (ou com a pasta apagada). */
function DefinirCaixa({ caixa, onDefinida, onErro }: PropsDefinir) {
  const [pasta, setPasta] = useState(caixa.pasta ?? caixa.sugestao);

  async function definir() {
    const nome = pasta.trim();
    const ok = await ask(
      `Caixa de entrada de ${caixa.gabinete}:\n${caixa.raiz}\\${nome}\n\n` +
        "• O local é escrito no arquivo k-acervo.esquema.toml (dá para desfazer no Cadastro do esquema).\n" +
        "• A pasta é criada, se ainda não existir. Nenhum documento é movido.\n\n" +
        "Se outros computadores usam este gabinete, atualize antes o K-Acervo neles: versões " +
        "anteriores à 0.21.0 não leem o esquema com a caixa de entrada.",
      { title: "Definir a caixa de entrada?", kind: "warning", okLabel: "Definir", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    try {
      await invoke("definir_caixa_entrada", { raiz: caixa.raiz, pasta: nome });
      onDefinida();
    } catch (e) {
      onErro(String(e));
    }
  }

  return (
    <section className="cartao entrada-definir">
      <h2>{caixa.gabinete}: {caixa.pasta ? "a pasta da caixa de entrada não existe" : "definir a caixa de entrada"}</h2>
      <p className="dica">
        É a pasta deste gabinete onde chegam os arquivos novos. Eles aparecem nesta tela para você
        escolher {caixa.nome_gaveta ? `${caixa.nome_gaveta.toLowerCase()}, ` : ""}tipo e nome.
      </p>
      <div>
        <input aria-label="Pasta da caixa de entrada" value={pasta} onChange={(e) => setPasta(e.target.value)} />
        <button onClick={definir} disabled={!pasta.trim()}>
          Definir…
        </button>
      </div>
    </section>
  );
}
