import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { Icone } from "./Icones";

type Gaveta = { gaveta: string; pasta: string; identificadores: string[] };
type Cadastro = {
  gabinete: string;
  nome_gaveta: string;
  identificador: "cnpj" | "cpf" | "outro" | null;
  versao: string;
  gavetas: Gaveta[];
};
type Linha = { gaveta: string; nome: string; identificador: string; problema: string | null };

const NOMES = { cnpj: "CNPJ", cpf: "CPF", outro: "Identificador" };
/** Só letras e números, para comparar com ou sem pontuação. */
const limpo = (s: string) => s.replace(/[^0-9a-z]/gi, "").toUpperCase();
/** Um campo por gaveta, com os valores separados por vírgula. */
const paraTexto = (g: Gaveta) => g.identificadores.join(", ");
const paraLista = (t: string) => t.split(/[,;\n]+/).map((v) => v.trim()).filter(Boolean);

type Props = { raiz: string; onFechar: () => void };

/** Cadastro das gavetas: o CNPJ, CPF ou outro identificador que diz de quem é um documento. */
export default function TelaGavetas({ raiz, onFechar }: Props) {
  const [cadastro, setCadastro] = useState<Cadastro | null>(null);
  const [textos, setTextos] = useState<Record<string, string>>({});
  const [recusadas, setRecusadas] = useState<Linha[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [mensagem, setMensagem] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);

  async function carregar() {
    try {
      const c = await invoke<Cadastro>("ler_gavetas", { raiz });
      setCadastro(c);
      setTextos(Object.fromEntries(c.gavetas.map((g) => [g.gaveta, paraTexto(g)])));
    } catch (e) {
      setErro(String(e));
    }
  }
  useEffect(() => {
    carregar();
  }, [raiz]);

  const nome = NOMES[cadastro?.identificador ?? "outro"];
  const mudou = (g: Gaveta) => (textos[g.gaveta] ?? "") !== paraTexto(g);
  const alteradas = cadastro?.gavetas.filter(mudou) ?? [];
  const faltando = cadastro?.gavetas.filter((g) => g.pasta && !textos[g.gaveta]?.trim()).length ?? 0;

  async function importar() {
    setErro(null);
    setMensagem(null);
    try {
      const arquivo = await open({
        title: "Lista com código e " + nome,
        filters: [{ name: "Lista (CSV)", extensions: ["csv", "txt"] }],
      });
      if (!arquivo) return;
      const linhas = await invoke<Linha[]>("importar_gavetas", { raiz, arquivo });
      const novos = { ...textos };
      let incluidos = 0;
      for (const l of linhas.filter((l) => !l.problema)) {
        const atuais = paraLista(novos[l.gaveta] ?? "");
        if (atuais.some((a) => limpo(a) === limpo(l.identificador))) continue;
        novos[l.gaveta] = [...atuais, l.identificador].join(", ");
        incluidos++;
      }
      setTextos(novos);
      setRecusadas(linhas.filter((l) => l.problema));
      setMensagem(
        incluidos === 0
          ? "A lista não trouxe nada de novo."
          : `${incluidos} ${incluidos === 1 ? "incluído" : "incluídos"} pela lista. Confira e clique em Salvar.`,
      );
    } catch (e) {
      setErro(String(e));
    }
  }

  async function salvar() {
    if (!cadastro) return;
    const ok = await ask(
      `Gravar o cadastro das gavetas de ${cadastro.gabinete}?\n\n` +
        alteradas.slice(0, 12).map((g) => `• ${g.pasta || g.gaveta}: ${textos[g.gaveta] || "(vazio)"}`).join("\n") +
        (alteradas.length > 12 ? `\n… e mais ${alteradas.length - 12}` : "") +
        "\n\nOs dados ficam no arquivo k-acervo.gavetas.toml, na raiz do gabinete, visíveis para quem tem " +
        "acesso à pasta. Nenhum documento é alterado.",
      { title: "Salvar?", kind: "info", okLabel: "Salvar", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    setErro(null);
    setOcupado(true);
    try {
      const gavetas = cadastro.gavetas.map((g) => ({
        gaveta: g.gaveta,
        identificadores: paraLista(textos[g.gaveta] ?? ""),
      }));
      await invoke("salvar_gavetas", { raiz, versao: cadastro.versao, gavetas });
      setMensagem("Cadastro das gavetas salvo.");
      await carregar();
    } catch (e) {
      setMensagem(null);
      setErro(String(e));
    } finally {
      setOcupado(false);
    }
  }

  async function fechar() {
    if (alteradas.length > 0) {
      const ok = await ask("Há alterações não salvas. Fechar e descartá-las?", {
        title: "K-Acervo",
        kind: "warning",
        okLabel: "Fechar sem salvar",
        cancelLabel: "Continuar editando",
      });
      if (!ok) return;
    }
    onFechar();
  }

  return (
    <div className="cadastro-fundo">
      <div className="cadastro">
        <header className="cadastro-topo">
          <div>
            <h2>Cadastro das gavetas{cadastro ? ` — ${cadastro.gabinete}` : ""}</h2>
            <span className="caminho">{raiz}</span>
          </div>
          <div className="cadastro-topo-acoes">
            {cadastro?.identificador && (
              <button className="secundario" onClick={importar} disabled={ocupado}>
                Importar lista…
              </button>
            )}
            <button className="secundario" onClick={fechar}>
              Fechar
            </button>
            <button onClick={salvar} disabled={alteradas.length === 0 || ocupado}>
              <Icone nome="salvar" tamanho={14} /> Salvar…
            </button>
          </div>
        </header>

        <div className="cadastro-corpo">
          {!cadastro && !erro && <p className="vazio">Lendo o cadastro…</p>}
          {cadastro && !cadastro.identificador && (
            <section className="secao-cartao">
              <p>
                O esquema deste gabinete ainda não diz o que identifica cada gaveta. Atualize o
                esquema pelo aviso na tela <strong>Caixa de entrada</strong> e volte aqui.
              </p>
            </section>
          )}
          {cadastro?.identificador && (
            <section className="secao-cartao">
              <div className="secao-cabeca">
                <h3>
                  {nome} de cada {cadastro.nome_gaveta.toLowerCase()}
                </h3>
                <p className="dica">
                  Quando o {nome} aparece no texto de um documento, o app sabe de quem ele é. Para
                  mais de um (filiais), separe por vírgula.
                  {faltando > 0 && ` Sem ${nome}: ${faltando}.`}
                </p>
              </div>
              <table className="tabela-tipos tabela-gavetas">
                <thead>
                  <tr>
                    <th>{cadastro.nome_gaveta}</th>
                    <th>{nome}</th>
                  </tr>
                </thead>
                <tbody>
                  {cadastro.gavetas.map((g) => (
                    <tr key={g.gaveta}>
                      <td>
                        {g.pasta || g.gaveta}
                        {!g.pasta && <small className="dica"> (sem pasta no gabinete)</small>}
                        {mudou(g) && <small className="ok-texto"> alterada</small>}
                      </td>
                      <td>
                        <input
                          aria-label={`${nome} de ${g.pasta || g.gaveta}`}
                          value={textos[g.gaveta] ?? ""}
                          onChange={(e) => setTextos({ ...textos, [g.gaveta]: e.target.value })}
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {recusadas.length > 0 && (
                <details>
                  <summary>Linhas da lista que não entraram ({recusadas.length})</summary>
                  <ul>
                    {recusadas.map((l, i) => (
                      <li key={i}>
                        {l.gaveta} {l.nome}: {l.problema}
                      </li>
                    ))}
                  </ul>
                </details>
              )}
            </section>
          )}
        </div>

        <footer className="cadastro-rodape">
          <div className="mensagens">
            {erro && <pre className="erro">{erro}</pre>}
            {!erro && mensagem && <span className="ok-texto">{mensagem}</span>}
          </div>
        </footer>
      </div>
    </div>
  );
}
