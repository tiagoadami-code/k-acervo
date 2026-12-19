import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import "./App.css";

type InfoCatalogo = { arquivo: string; total_documentos: number };
type Progresso = { analisados: number; caminho_atual: string };
type ErroArquivo = { caminho: string; mensagem: string };
type GrupoDuplicado = { hash: string; caminhos: string[] };
type Resumo = {
  pasta: string;
  novos: number;
  movidos: number;
  editados: number;
  inalterados: number;
  ausentes: number;
  ignorados: number;
  somente_nuvem: number;
  erros: ErroArquivo[];
  duplicados: GrupoDuplicado[];
};
type Documento = { caminho: string; hash: string; tamanho: number; ausente: boolean };

const LIMITE_LISTA = 500;

function formatarTamanho(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1).replace(".", ",")} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace(".", ",")} MB`;
}

function caminhoRelativo(caminho: string, pasta: string): string {
  return caminho.startsWith(pasta) ? caminho.slice(pasta.length).replace(/^[\\/]/, "") : caminho;
}

function App() {
  const [versao, setVersao] = useState("");
  const [info, setInfo] = useState<InfoCatalogo | null>(null);
  const [pasta, setPasta] = useState<string | null>(null);
  const [varrendo, setVarrendo] = useState(false);
  const [progresso, setProgresso] = useState<Progresso | null>(null);
  const [resumo, setResumo] = useState<Resumo | null>(null);
  const [documentos, setDocumentos] = useState<Documento[]>([]);
  const [erro, setErro] = useState<string | null>(null);

  async function atualizarInfo() {
    try {
      setInfo(await invoke<InfoCatalogo>("info_catalogo"));
    } catch (e) {
      setErro(String(e));
    }
  }

  useEffect(() => {
    invoke<string>("versao_app").then(setVersao).catch(() => setVersao("?"));
    atualizarInfo();
    const parar = listen<Progresso>("varredura-progresso", (ev) => setProgresso(ev.payload));
    return () => {
      parar.then((f) => f());
    };
  }, []);

  async function escolherEVarrer() {
    const escolhida = await open({ directory: true, title: "Escolha a pasta de teste" });
    if (typeof escolhida !== "string") return;
    setPasta(escolhida);
    await varrer(escolhida);
  }

  async function varrer(alvo: string) {
    setErro(null);
    setResumo(null);
    setDocumentos([]);
    setProgresso(null);
    setVarrendo(true);
    try {
      const r = await invoke<Resumo>("varrer_pasta", { pasta: alvo });
      setResumo(r);
      setDocumentos(
        await invoke<Documento[]>("listar_documentos", { pasta: r.pasta, limite: LIMITE_LISTA }),
      );
    } catch (e) {
      setErro(String(e));
    } finally {
      setVarrendo(false);
      atualizarInfo();
    }
  }

  return (
    <div className="app">
      <header className="topo">
        <h1>K-Acervo</h1>
        <span className="versao">Versão {versao}</span>
      </header>

      <main className="conteudo">
        <section className="cartao">
          <h2>Varredura de pasta</h2>
          <p className="aviso">
            Use uma <strong>pasta de teste com cópias</strong> dos documentos. A varredura só lê os
            arquivos: nada é movido, renomeado ou apagado.
          </p>
          <div className="acoes">
            <button onClick={escolherEVarrer} disabled={varrendo}>
              Escolher pasta e varrer…
            </button>
            {pasta && (
              <button className="secundario" onClick={() => varrer(pasta)} disabled={varrendo}>
                Varrer de novo
              </button>
            )}
          </div>
          {pasta && <p className="caminho">{pasta}</p>}
          {varrendo && (
            <p className="andamento">
              Analisando… {progresso ? `${progresso.analisados} arquivos` : ""}
              {progresso && <span className="caminho">{progresso.caminho_atual}</span>}
            </p>
          )}
          {erro && <p className="erro">{erro}</p>}
        </section>

        {resumo && (
          <section className="cartao">
            <h2>Resultado</h2>
            <table className="resumo">
              <tbody>
                <tr><td>Novos no catálogo</td><td>{resumo.novos}</td></tr>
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

        {resumo && documentos.length > 0 && (
          <section className="cartao">
            <h2>
              Documentos nesta pasta
              {documentos.length === LIMITE_LISTA && ` (primeiros ${LIMITE_LISTA})`}
            </h2>
            <table className="documentos">
              <thead>
                <tr><th>Caminho</th><th>Tamanho</th><th>Hash</th></tr>
              </thead>
              <tbody>
                {documentos.map((d) => (
                  <tr key={d.caminho} className={d.ausente ? "ausente" : ""}>
                    <td>
                      {caminhoRelativo(d.caminho, resumo.pasta)}
                      {d.ausente && " (ausente)"}
                    </td>
                    <td className="numero">{formatarTamanho(d.tamanho)}</td>
                    <td className="hash" title={d.hash}>{d.hash.slice(0, 12)}…</td>
                  </tr>
                ))}
              </tbody>
            </table>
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
