import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Ficha } from "./Ficha";
import { Icone } from "./Icones";

type Opcao = { caminho: string; pasta: string; pasta_nova: boolean; impedimento: string | null };
export type Proposta = {
  caminho_antes: string;
  nome_antes: string;
  pasta_antes: string;
  nome_depois: string;
  opcoes: Opcao[];
  escolher_pasta: boolean;
  sem_mudanca: boolean;
};

type Props = { documentoId: number; onFechar: () => void; onFeito: (ficha: Ficha) => void };

/** Mostra o nome e a pasta de antes e de depois. O arquivo só muda no botão de confirmar. */
export default function Renomear({ documentoId, onFechar, onFeito }: Props) {
  const [proposta, setProposta] = useState<Proposta | null>(null);
  const [escolhida, setEscolhida] = useState("");
  const [fazendo, setFazendo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    invoke<Proposta>("propor_arquivo", { documentoId })
      .then((p) => {
        setProposta(p);
        if (p.opcoes.length === 1 && !p.escolher_pasta) setEscolhida(p.opcoes[0].caminho);
      })
      .catch((e) => setErro(String(e)));
  }, [documentoId]);

  const opcao = proposta?.opcoes.find((o) => o.caminho === escolhida);

  async function confirmar() {
    if (!proposta || !opcao) return;
    setFazendo(true);
    setErro(null);
    try {
      onFeito(
        await invoke<Ficha>("renomear_e_mover", {
          documentoId,
          caminhoAntes: proposta.caminho_antes,
          destino: opcao.caminho,
        }),
      );
    } catch (e) {
      setErro(String(e));
      setFazendo(false);
    }
  }

  return (
    <section className="cartao renomear" aria-label="Renomear e mover">
      <h3>Renomear e mover</h3>
      {!proposta && !erro && <p className="vazio">Conferindo a ficha…</p>}
      {proposta?.sem_mudanca && (
        <p className="ok-texto">O documento já está com o nome e na pasta que a ficha indica.</p>
      )}
      {proposta && !proposta.sem_mudanca && (
        <table className="tabela-renomear">
          <thead>
            <tr>
              <th />
              <th>Antes</th>
              <th>Depois</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <th>Nome</th>
              <td>{proposta.nome_antes}</td>
              <td className={proposta.nome_antes !== proposta.nome_depois ? "mudou" : ""}>
                {proposta.nome_depois}
              </td>
            </tr>
            <tr>
              <th>Pasta</th>
              <td>{proposta.pasta_antes}</td>
              <td className={opcao && opcao.pasta !== proposta.pasta_antes ? "mudou" : ""}>
                {proposta.opcoes.length > 1 || proposta.escolher_pasta ? (
                  <select
                    aria-label="Pasta de destino"
                    value={escolhida}
                    onChange={(e) => setEscolhida(e.target.value)}
                  >
                    <option value="">— escolha a pasta —</option>
                    {proposta.opcoes.map((o) => (
                      <option key={o.caminho} value={o.caminho}>
                        {proposta.escolher_pasta && o.pasta_nova ? `Criar a pasta ${o.pasta}` : o.pasta}
                      </option>
                    ))}
                  </select>
                ) : (
                  opcao?.pasta
                )}
                {opcao?.pasta_nova && <small className="dica"> (será criada)</small>}
              </td>
            </tr>
          </tbody>
        </table>
      )}
      {opcao?.impedimento && !proposta?.sem_mudanca && <p className="erro">{opcao.impedimento}</p>}
      {erro && <p className="erro">{erro}</p>}
      <div className="renomear-acoes">
        <button className="secundario" onClick={onFechar} disabled={fazendo}>
          {proposta && !proposta.sem_mudanca ? "Cancelar" : "Fechar"}
        </button>
        {proposta && !proposta.sem_mudanca && (
          <button onClick={confirmar} disabled={!opcao || !!opcao.impedimento || fazendo}>
            <Icone nome="certo" tamanho={14} /> {fazendo ? "Movendo…" : "Confirmar"}
          </button>
        )}
      </div>
    </section>
  );
}
