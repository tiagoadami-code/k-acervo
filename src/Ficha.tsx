import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Icone } from "./Icones";
import Renomear from "./Renomear";

type Opcao = { valor: string; rotulo: string };
type DetalheFicha = {
  codigo: string;
  nome: string;
  tipo: string;
  multipla: boolean;
  aceita_novos: boolean;
  opcoes: Opcao[];
  automaticos: string[];
  manuais: string[];
  editavel: boolean;
};
export type Ficha = { documento_id: number; caminho: string; gabinete: string; detalhes: DetalheFicha[] };
type Alteracao = { detalhe: string; valores: string[] | null };

const DICAS: Record<string, string> = {
  data: "AAAA-MM-DD",
  periodo: "AAAA-MM ou AAAA",
  numero: "Número",
  texto: "Texto livre",
};

/** Opção da lista que abre o campo de texto. */
const OUTRO = "\u0000outro";

const efetivos = (f: DetalheFicha) => (f.manuais.length ? f.manuais : f.automaticos);

type Props = { documentoId: number; onFechar: () => void; onSalvo: () => void };

export default function TelaFicha({ documentoId, onFechar, onSalvo }: Props) {
  const [ficha, setFicha] = useState<Ficha | null>(null);
  /** Detalhes em edição → valores digitados. */
  const [edicao, setEdicao] = useState<Record<string, string[]>>({});
  /** Detalhes que voltam ao automático ao salvar. */
  const [voltar, setVoltar] = useState<string[]>([]);
  /** Campos (detalhe:posição) em que se escolheu "Outro valor…". */
  const [outros, setOutros] = useState<string[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [mensagem, setMensagem] = useState<string | null>(null);
  const [renomeando, setRenomeando] = useState(false);

  useEffect(() => {
    invoke<Ficha>("ler_ficha", { documentoId }).then(setFicha).catch((e) => setErro(String(e)));
  }, [documentoId]);

  const alterado = Object.keys(edicao).length > 0 || voltar.length > 0;

  function editar(f: DetalheFicha) {
    setMensagem(null);
    setRenomeando(false); // a proposta vale para a ficha salva
    setVoltar((l) => l.filter((c) => c !== f.codigo));
    const atuais = efetivos(f);
    setEdicao((e) => ({ ...e, [f.codigo]: atuais.length ? [...atuais] : [""] }));
  }

  function cancelar(codigo: string) {
    setEdicao((e) => {
      const { [codigo]: _, ...resto } = e;
      return resto;
    });
    setVoltar((l) => l.filter((c) => c !== codigo));
  }

  function mudar(codigo: string, i: number, valor: string) {
    setEdicao((e) => ({ ...e, [codigo]: e[codigo].map((v, j) => (j === i ? valor : v)) }));
  }

  async function salvar() {
    if (!ficha) return;
    const alteracoes: Alteracao[] = [
      ...Object.entries(edicao).map(([detalhe, valores]) => ({
        detalhe,
        valores: valores.map((v) => v.trim()).filter(Boolean),
      })),
      ...voltar.map((detalhe) => ({ detalhe, valores: null })),
    ];
    setErro(null);
    try {
      const nova = await invoke<Ficha>("salvar_ficha", { documentoId, alteracoes });
      setFicha(nova);
      setEdicao({});
      setVoltar([]);
      setOutros([]);
      setMensagem("Ficha salva. Nenhum arquivo foi alterado.");
      onSalvo();
    } catch (e) {
      setErro(String(e));
    }
  }

  async function fechar() {
    if (alterado) {
      const ok = await ask("Há alterações na ficha que não foram salvas. Fechar e descartá-las?", {
        title: "K-Acervo",
        kind: "warning",
        okLabel: "Fechar sem salvar",
        cancelLabel: "Continuar editando",
      });
      if (!ok) return;
    }
    onFechar();
  }

  function campo(f: DetalheFicha, valor: string, i: number) {
    const aoMudar = (v: string) => mudar(f.codigo, i, v);
    const chave = `${f.codigo}:${i}`;
    if (f.opcoes.length > 0) {
      // Lista de escolha; "Outro valor…" abre um campo de texto (se o detalhe aceitar).
      const naLista = f.opcoes.some((o) => o.valor === valor);
      const outro = f.aceita_novos && (outros.includes(chave) || (valor !== "" && !naLista));
      return (
        <>
          <select
            value={outro ? OUTRO : valor}
            onChange={(e) => {
              if (e.target.value === OUTRO) {
                setOutros((l) => [...l, chave]);
                aoMudar("");
              } else {
                setOutros((l) => l.filter((c) => c !== chave));
                aoMudar(e.target.value);
              }
            }}
          >
            <option value="">— escolha —</option>
            {f.opcoes.map((o) => (
              <option key={o.valor} value={o.valor}>
                {o.rotulo ? `${o.valor} — ${o.rotulo}` : o.valor}
              </option>
            ))}
            {f.aceita_novos && <option value={OUTRO}>Outro valor…</option>}
          </select>
          {outro && (
            <input
              autoFocus
              className="outro-valor"
              placeholder="Digite o valor"
              value={valor}
              onChange={(e) => aoMudar(e.target.value)}
            />
          )}
        </>
      );
    }
    if (f.tipo === "data") {
      return <input type="date" value={valor} onChange={(e) => aoMudar(e.target.value)} />;
    }
    return (
      <input
        placeholder={
          DICAS[f.tipo] ??
          (f.tipo === "hierarquica" ? "Ex.: Tributário > Consumo" : "Digite o valor")
        }
        value={valor}
        onChange={(e) => aoMudar(e.target.value)}
      />
    );
  }

  return (
    <div className="cadastro-fundo">
      <div className="cadastro ficha-tela">
        <header className="cadastro-topo">
          <div>
            <h2>Ficha do documento{ficha ? ` — ${ficha.gabinete}` : ""}</h2>
            {ficha && <span className="caminho">{ficha.caminho}</span>}
          </div>
          {/* Salvar e Cancelar no cabeçalho, como no Stitch. Cancelar descarta (com confirmação) e fecha. */}
          <div className="cadastro-topo-acoes">
            <button className="secundario" onClick={fechar} title={alterado ? "Descartar as alterações e fechar" : "Fechar a ficha"}>
              {alterado ? "Cancelar" : "Fechar"}
            </button>
            <button
              className="secundario"
              onClick={() => (setMensagem(null), setErro(null), setRenomeando(true))}
              disabled={!ficha || alterado || renomeando}
              title={
                alterado
                  ? "Salve a ficha antes: o nome e a pasta vêm dela"
                  : "Ver o nome e a pasta que a ficha indica; nada muda sem a sua confirmação"
              }
            >
              <Icone nome="ir" tamanho={14} /> Renomear e mover…
            </button>
            <button onClick={salvar} disabled={!alterado}>
              <Icone nome="salvar" tamanho={14} /> Salvar ficha
            </button>
          </div>
        </header>

        <div className="cadastro-corpo">
          {renomeando && (
            <Renomear
              documentoId={documentoId}
              onFechar={() => setRenomeando(false)}
              onFeito={(nova) => {
                setFicha(nova);
                setRenomeando(false);
                setMensagem("Arquivo renomeado e movido. Para voltar atrás, use a aba Histórico.");
                onSalvo();
              }}
            />
          )}
          <p className="dica">
            Valores <strong>automáticos</strong> são lidos da pasta e do nome do arquivo. Um valor{" "}
            <strong>manual</strong> toma o lugar do automático e nunca é sobrescrito pelo app. A
            ficha fica no catálogo: salvá-la não altera o arquivo. Para o nome e a pasta seguirem a
            ficha, use <strong>Renomear e mover</strong>.
          </p>
          {!ficha && !erro && <p className="vazio">Lendo a ficha…</p>}
          {ficha && (
            <table className="tabela-ficha">
              <tbody>
                {ficha.detalhes.map((f) => {
                  const emEdicao = edicao[f.codigo];
                  const volta = voltar.includes(f.codigo);
                  const valores = efetivos(f);
                  return (
                    <tr key={f.codigo}>
                      <th>{f.nome}</th>
                      <td>
                        {emEdicao ? (
                          <div className="edicao">
                            {emEdicao.map((v, i) => (
                              <div key={i} className="linha-valor">
                                {campo(f, v, i)}
                                {f.multipla && emEdicao.length > 1 && (
                                  <button
                                    className="discreto"
                                    onClick={() =>
                                      setEdicao((e) => ({
                                        ...e,
                                        [f.codigo]: e[f.codigo].filter((_, j) => j !== i),
                                      }))
                                    }
                                  >
                                    Tirar
                                  </button>
                                )}
                              </div>
                            ))}
                            {f.multipla && (
                              <button
                                className="discreto"
                                onClick={() =>
                                  setEdicao((e) => ({ ...e, [f.codigo]: [...e[f.codigo], ""] }))
                                }
                              >
                                + Outro valor
                              </button>
                            )}
                          </div>
                        ) : volta ? (
                          <span className="dica">Volta ao automático ao salvar</span>
                        ) : valores.length ? (
                          <div className="ficha">
                            {valores.map((v) => (
                              <span key={v} className={`valor ${f.manuais.length ? "manual" : ""}`}>
                                {v}
                                {f.tipo === "tipo_arquivo" && (
                                  <small> {f.opcoes.find((o) => o.valor === v)?.rotulo}</small>
                                )}
                              </span>
                            ))}
                            <small className="origem">
                              {f.manuais.length ? "manual" : "automático"}
                            </small>
                          </div>
                        ) : (
                          <span className="vazio">—</span>
                        )}
                      </td>
                      <td className="botoes">
                        {f.editavel && !emEdicao && !volta && (
                          <button className="secundario pequeno" onClick={() => editar(f)}>
                            {valores.length ? "Editar" : "Preencher"}
                          </button>
                        )}
                        {f.editavel && f.manuais.length > 0 && !emEdicao && !volta && (
                          <button
                            className="discreto pequeno"
                            title={
                              f.automaticos.length
                                ? ""
                                : "Sem valor automático: o detalhe ficará vazio"
                            }
                            onClick={() => (setRenomeando(false), setVoltar((l) => [...l, f.codigo]))}
                          >
                            Voltar ao automático
                          </button>
                        )}
                        {(emEdicao || volta) && (
                          <button className="discreto pequeno" onClick={() => cancelar(f.codigo)}>
                            Cancelar
                          </button>
                        )}
                        {!f.editavel && <span className="dica">vem da pasta</span>}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>

        <footer className="cadastro-rodape">
          <div className="mensagens">
            {erro && <pre className="erro">{erro}</pre>}
            {!erro && mensagem && <span className="ok-texto">{mensagem}</span>}
            {!erro && !mensagem && alterado && <span>Há alterações não salvas.</span>}
          </div>
        </footer>
      </div>
    </div>
  );
}
