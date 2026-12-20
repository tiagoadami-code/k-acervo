import { useEffect, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

/** Procura versão nova ao abrir e a cada 6 horas. */
const INTERVALO = 6 * 60 * 60 * 1000;

type Estado =
  | { fase: "nada" }
  | { fase: "procurando" }
  | { fase: "em_dia" }
  | { fase: "disponivel"; atualizacao: Update }
  | { fase: "baixando"; atualizacao: Update; baixado: number; total: number | null }
  | { fase: "erro"; mensagem: string };

/** Aviso de versão nova, no topo da janela. Atualiza só quando a pessoa clica. */
export default function Atualizacao({ versao }: { versao: string }) {
  const [estado, setEstado] = useState<Estado>({ fase: "nada" });
  const [escondido, setEscondido] = useState(false);

  async function procurar(manual: boolean) {
    if (manual) setEstado({ fase: "procurando" });
    try {
      const a = await check();
      if (a) {
        setEstado({ fase: "disponivel", atualizacao: a });
        setEscondido(false);
      } else if (manual) {
        setEstado({ fase: "em_dia" });
        setTimeout(() => setEstado({ fase: "nada" }), 4000);
      }
    } catch (e) {
      // Sem internet ao abrir: não incomoda. Só mostra o erro se a pessoa pediu.
      if (manual) setEstado({ fase: "erro", mensagem: String(e) });
    }
  }

  useEffect(() => {
    procurar(false);
    const t = setInterval(() => procurar(false), INTERVALO);
    return () => clearInterval(t);
  }, []);

  async function atualizar(a: Update) {
    let baixado = 0;
    let total: number | null = null;
    setEstado({ fase: "baixando", atualizacao: a, baixado, total });
    try {
      await a.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? null;
        if (ev.event === "Progress") baixado += ev.data.chunkLength;
        setEstado({ fase: "baixando", atualizacao: a, baixado, total });
      });
      // No Windows o instalador fecha o app sozinho; nos demais, reinicia aqui.
      await relaunch();
    } catch (e) {
      setEstado({ fase: "erro", mensagem: String(e) });
    }
  }

  const botaoVersao = (
    <button
      className="versao versao-botao"
      title="Procurar atualização"
      onClick={() => procurar(true)}
      disabled={estado.fase === "procurando" || estado.fase === "baixando"}
    >
      Versão {versao}
      {estado.fase === "procurando" && " · procurando…"}
      {estado.fase === "em_dia" && " · está atualizada"}
    </button>
  );

  if (escondido || (estado.fase !== "disponivel" && estado.fase !== "baixando" && estado.fase !== "erro")) {
    return botaoVersao;
  }

  return (
    <>
      {botaoVersao}
      <div className="atualizacao" role="status">
        {estado.fase === "disponivel" && (
          <>
            <span>
              <strong>Versão {estado.atualizacao.version} disponível.</strong>
              {estado.atualizacao.body && <span className="notas"> {estado.atualizacao.body}</span>}
            </span>
            <button onClick={() => atualizar(estado.atualizacao)}>Atualizar agora</button>
            <button className="secundario" onClick={() => setEscondido(true)}>
              Depois
            </button>
          </>
        )}
        {estado.fase === "baixando" && (
          <span>
            Baixando a versão {estado.atualizacao.version}…{" "}
            {estado.total
              ? `${Math.round((estado.baixado / estado.total) * 100)}%`
              : `${(estado.baixado / 1024 / 1024).toFixed(1)} MB`}{" "}
            O app vai fechar e abrir de novo sozinho.
          </span>
        )}
        {estado.fase === "erro" && (
          <>
            <span>Não foi possível atualizar: {estado.mensagem}</span>
            <button className="secundario" onClick={() => setEscondido(true)}>
              Fechar
            </button>
          </>
        )}
      </div>
    </>
  );
}
