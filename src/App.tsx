import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask, open } from "@tauri-apps/plugin-dialog";
import "./App.css";

type InfoCatalogo = { arquivo: string; total_documentos: number };
type PastaVigiada = {
  caminho: string;
  total_documentos: number;
  situacao: "vigiando" | "erro" | "parada";
  erro: string | null;
};
type Progresso = { analisados: number; caminho_atual: string };
type ErroArquivo = { caminho: string; mensagem: string };
type GrupoDuplicado = { hash: string; caminhos: string[] };
type Resumo = {
  pasta: string;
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
type Atualizacao = { pasta: string; resumo: Resumo | null; erro: string | null };
type Atividade = { hora: string; pasta: string; texto: string; erro: boolean };
type Documento = { caminho: string; hash: string; tamanho: number; ausente: boolean };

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
  const [resumo, setResumo] = useState<Resumo | null>(null);
  const [documentos, setDocumentos] = useState<Documento[]>([]);
  const [atividades, setAtividades] = useState<Atividade[]>([]);
  const [erro, setErro] = useState<string | null>(null);

  // A pasta selecionada também é lida dentro do aviso do vigia.
  const selecionadaRef = useRef<string | null>(null);
  selecionadaRef.current = selecionada;

  async function atualizarListas() {
    try {
      setInfo(await invoke<InfoCatalogo>("info_catalogo"));
      setPastas(await invoke<PastaVigiada[]>("listar_pastas_vigiadas"));
    } catch (e) {
      setErro(String(e));
    }
  }

  async function carregarDocumentos(pasta: string) {
    setDocumentos(await invoke<Documento[]>("listar_documentos", { pasta, limite: LIMITE_LISTA }));
  }

  useEffect(() => {
    invoke<string>("versao_app").then(setVersao).catch(() => setVersao("?"));
    atualizarListas();
    const pararProgresso = listen<Progresso>("varredura-progresso", (ev) =>
      setProgresso(ev.payload),
    );
    const pararVigia = listen<Atualizacao>("catalogo-atualizado", (ev) => {
      const { pasta, resumo: r, erro: falha } = ev.payload;
      const texto = falha ?? (r && descreverMudancas(r));
      if (texto) {
        const hora = new Date().toLocaleTimeString("pt-BR");
        setAtividades((lista) =>
          [{ hora, pasta, texto, erro: Boolean(falha) }, ...lista].slice(0, LIMITE_ATIVIDADES),
        );
      }
      atualizarListas();
      if (selecionadaRef.current === pasta) carregarDocumentos(pasta);
    });
    return () => {
      pararProgresso.then((f) => f());
      pararVigia.then((f) => f());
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

  async function verDocumentos(pasta: string) {
    setSelecionada(pasta);
    setResumo(null);
    await carregarDocumentos(pasta);
  }

  return (
    <div className="app">
      <header className="topo">
        <h1>K-Acervo</h1>
        <span className="versao">Versão {versao}</span>
      </header>

      <main className="conteudo">
        <section className="cartao">
          <div className="titulo-linha">
            <h2>Pastas vigiadas</h2>
            <button onClick={adicionarPasta} disabled={varrendo}>
              Adicionar pasta…
            </button>
          </div>
          <p className="aviso">
            Use uma <strong>pasta de teste com cópias</strong> dos documentos. O app só lê os
            arquivos: nada é movido, renomeado ou apagado. Mudanças nas pastas vigiadas entram no
            catálogo sozinhas, poucos segundos depois.
          </p>

          {pastas.length === 0 ? (
            <p className="vazio">Nenhuma pasta vigiada ainda.</p>
          ) : (
            <table className="pastas">
              <thead>
                <tr><th>Pasta</th><th>Documentos</th><th>Situação</th><th></th></tr>
              </thead>
              <tbody>
                {pastas.map((p) => (
                  <tr key={p.caminho} className={p.caminho === selecionada ? "selecionada" : ""}>
                    <td className="caminho">{p.caminho}</td>
                    <td className="numero">{p.total_documentos}</td>
                    <td>
                      {p.situacao === "vigiando" && <span className="selo ok">● Vigiando</span>}
                      {p.situacao === "erro" && (
                        <span className="selo falha" title={p.erro ?? ""}>⚠ Não vigiada</span>
                      )}
                      {p.situacao === "parada" && <span className="selo">Parada</span>}
                    </td>
                    <td className="botoes">
                      <button className="secundario" onClick={() => verDocumentos(p.caminho)}>
                        Ver documentos
                      </button>
                      <button
                        className="secundario"
                        onClick={() => executarVarredura("varrer_pasta", p.caminho)}
                        disabled={varrendo}
                      >
                        Varrer de novo
                      </button>
                      <button className="discreto" onClick={() => pararDeVigiar(p.caminho)}>
                        Parar de vigiar
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}

          {varrendo && (
            <p className="andamento">
              Analisando… {progresso ? `${progresso.analisados} arquivos` : ""}
              {progresso && <span className="caminho">{progresso.caminho_atual}</span>}
            </p>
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
            <h2>Resultado da varredura</h2>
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
            <h2>
              Documentos em {selecionada}
              {documentos.length === LIMITE_LISTA && ` (primeiros ${LIMITE_LISTA})`}
            </h2>
            {documentos.length === 0 ? (
              <p className="vazio">Nenhum documento catalogado nesta pasta.</p>
            ) : (
              <table className="documentos">
                <thead>
                  <tr><th>Caminho</th><th>Tamanho</th><th>Hash</th></tr>
                </thead>
                <tbody>
                  {documentos.map((d) => (
                    <tr key={d.caminho} className={d.ausente ? "ausente" : ""}>
                      <td>
                        {caminhoRelativo(d.caminho, selecionada)}
                        {d.ausente && " (ausente)"}
                      </td>
                      <td className="numero">{formatarTamanho(d.tamanho)}</td>
                      <td className="hash" title={d.hash}>{d.hash.slice(0, 12)}…</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>
        )}
      </main>

      <footer className="rodape">
        {info
          ? `Catálogo: ${info.arquivo} · ${info.total_documentos} documentos`
          : "Abrindo catálogo…"}
      </footer>
    </div>
  );
}

export default App;
