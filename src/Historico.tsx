import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Icone } from "./Icones";

type Operacao = {
  id: number;
  caminho_antes: string;
  caminho_depois: string;
  situacao: string;
  feita_em: string;
  desfeita_em: string | null;
  pode_desfazer: boolean;
};

const LIMITE = 500;

/** "2026-12-30 14:05:00" → "30/12/2026 14:05". */
function dataHora(s: string): string {
  const [data, hora = ""] = s.split(" ");
  return `${data.split("-").reverse().join("/")} ${hora.slice(0, 5)}`;
}

type Props = { versao: number; onMudou: () => void };

/** Operações com arquivos (renomear e mover), com desfazer. */
export default function Historico({ versao, onMudou }: Props) {
  const [operacoes, setOperacoes] = useState<Operacao[] | null>(null);
  const [desfazendo, setDesfazendo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  const carregar = useCallback(async () => {
    try {
      setOperacoes(await invoke<Operacao[]>("listar_operacoes", { limite: LIMITE }));
    } catch (e) {
      setErro(String(e));
    }
  }, []);

  useEffect(() => {
    carregar();
  }, [carregar, versao]);

  async function desfazer(o: Operacao) {
    setErro(null);
    const ok = await ask(
      `O arquivo volta ao nome e à pasta de antes:\n\n${o.caminho_antes}\n\nA ficha é mantida.`,
      { title: "Desfazer a operação?", kind: "warning", okLabel: "Desfazer", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    setDesfazendo(true);
    try {
      await invoke("desfazer_operacao", { operacaoId: o.id });
      onMudou();
    } catch (e) {
      setErro(String(e));
    }
    await carregar();
    setDesfazendo(false);
  }

  return (
    <section className="cartao">
      <h2>Histórico</h2>
      <p className="aviso">
        Documentos renomeados e movidos pelo app <strong>neste computador</strong>, do mais recente
        para o mais antigo.
        {operacoes?.length === LIMITE && ` São mostradas as últimas ${LIMITE} operações.`}
      </p>
      {erro && <p className="erro">{erro}</p>}
      {operacoes?.length === 0 && <p className="vazio">Nenhum documento foi renomeado ou movido ainda.</p>}
      {operacoes && operacoes.length > 0 && (
        <table className="tabela-historico">
          <thead>
            <tr>
              <th>Quando</th>
              <th>Antes e depois</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {operacoes.map((o) => (
              <tr key={o.id}>
                <td>{dataHora(o.feita_em)}</td>
                <td>
                  <span className="caminho">{o.caminho_antes}</span>
                  <span className="caminho depois">
                    <Icone nome="ir" tamanho={12} titulo="passou a ser" /> {o.caminho_depois}
                  </span>
                </td>
                <td className="botoes">
                  {o.situacao === "desfeita" && o.desfeita_em ? (
                    <span className="selo">Desfeita em {dataHora(o.desfeita_em)}</span>
                  ) : o.situacao !== "feita" ? (
                    <span className="selo alerta">Interrompida</span>
                  ) : (
                    <button
                      className="secundario pequeno"
                      onClick={() => desfazer(o)}
                      disabled={!o.pode_desfazer || desfazendo}
                      title={
                        o.pode_desfazer
                          ? "Voltar ao nome e à pasta de antes"
                          : "O documento não está mais onde esta operação o deixou"
                      }
                    >
                      <Icone nome="desfazer" tamanho={12} /> Desfazer
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
