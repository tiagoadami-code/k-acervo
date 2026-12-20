import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import Previa from "./Previa";
import { descrever, type Visao, type VisaoComTotal } from "./visoes";

type ValorFicha = { faceta: string; valor: string; origem: string };
type Entrada = {
  nome: string;
  caminho: string;
  documentos: number;
  tem_subpastas: boolean;
  tipo: "dossie" | "especial" | "outra" | "pasta";
};
type Raiz = {
  pasta: string;
  acervo: string | null;
  nome_dossie: string | null;
  documentos: number;
  documentos_na_raiz: number;
  dossies: Entrada[];
};
type Arquivo = {
  id: number;
  caminho: string;
  tamanho: number;
  situacao: string | null;
  motivo: string | null;
  ficha: ValorFicha[];
  nome: string;
  modificado_em: number;
  leitura: string;
  paginas: number | null;
  /** Numa visão: a página em que as palavras foram achadas. */
  pagina: number | null;
};
type Rotulos = { acervo: string; facetas: Record<string, string>; tipos: Record<string, string> };

/** Onde ir, vindo da busca: a pasta vigiada, o caminho do documento e a página achada. */
export type Destino = { raiz: string; caminho: string; documentoId: number; pagina: number | null };

const SITUACOES: Record<string, { nome: string; classe: string }> = {
  no_padrao: { nome: "No padrão", classe: "ok" },
  fora_do_padrao: { nome: "Fora do padrão", classe: "falha" },
  fora_do_lugar: { nome: "Fora do lugar", classe: "alerta" },
  excecao: { nome: "Exceção", classe: "" },
};
const LEITURAS: Record<string, string> = {
  lido: "Texto lido",
  sem_texto: "Sem texto (imagem: OCR na Fase 2)",
  protegido: "Com senha",
  erro: "Erro de leitura",
  pendente: "Na fila para ler",
  nao_lido: "Formato não lido",
};
const ICONES_LEITURA: Record<string, string> = {
  lido: "📄",
  sem_texto: "🖼",
  protegido: "🔒",
  erro: "⚠",
  pendente: "⏳",
  nao_lido: "",
};

const CHAVE_LARGURAS = "kacervo.navegacao.larguras";
const CHAVE_ABA = "kacervo.navegacao.aba";
const LARGURAS_PADRAO = [240, 260, 0, 480]; // a 3ª (arquivos) ocupa o resto
const MINIMO = 160;
/** Menor largura de cada área quando a janela fica estreita (a 3ª usa MINIMO_ARQUIVOS). */
const MINIMOS = [120, 120, 0, 220];
const MINIMO_ARQUIVOS = 180;
const DIVISORIAS = 3 * 5;

/** Larguras que cabem na janela: se as guardadas não cabem, encolhe as áreas 1, 2 e 4
 *  na mesma proporção (sem passar dos mínimos), para nenhuma área ficar fora da tela. */
export function ajustarLarguras(l: number[], disponivel: number): number[] {
  if (!disponivel) return l;
  const fixas = l[0] + l[1] + l[3];
  const cabe = disponivel - DIVISORIAS - MINIMO_ARQUIVOS;
  if (fixas <= cabe) return l;
  const f = Math.max(0, cabe) / fixas;
  return l.map((w, i) => (i === 2 ? w : Math.max(MINIMOS[i], Math.floor(w * f))));
}

function semAcento(s: string) {
  return s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
}
function casa(nome: string, filtro: string) {
  return !filtro || semAcento(nome).includes(semAcento(filtro));
}
function separador(caminho: string) {
  return caminho.includes("\\") ? "\\" : "/";
}
function pai(caminho: string) {
  const i = caminho.lastIndexOf(separador(caminho));
  return i > 0 ? caminho.slice(0, i) : caminho;
}
function tamanho(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace(".", ",")} MB`;
}
function data(ms: number) {
  return ms ? new Date(ms).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" }) : "";
}

type Props = {
  versao: number;
  /** Muda quando uma visão é criada, alterada ou excluída. */
  versaoVisoes: number;
  destino: Destino | null;
  /** Abre a visão na busca, para mudar o texto ou os filtros. */
  onEditarVisao: (v: Visao) => void;
  onVisoesMudaram: () => void;
  onFicha: (id: number) => void;
  onErro: (e: string) => void;
};

export default function Navegacao({
  versao,
  versaoVisoes,
  destino,
  onEditarVisao,
  onVisoesMudaram,
  onFicha,
  onErro,
}: Props) {
  const [raizes, setRaizes] = useState<Raiz[]>([]);
  const [rotulos, setRotulos] = useState<Record<string, Rotulos | null>>({});
  const [dossie, setDossie] = useState<{ raiz: string; caminho: string } | null>(null);
  const [filhos, setFilhos] = useState<Record<string, Entrada[]>>({});
  const [abertos, setAbertos] = useState<Set<string>>(new Set());
  const [pasta, setPasta] = useState<string | null>(null);
  const [arquivos, setArquivos] = useState<Arquivo[]>([]);
  const [arquivoSel, setArquivoSel] = useState<number | null>(null);
  const [filtroDossie, setFiltroDossie] = useState("");
  const [filtroPasta, setFiltroPasta] = useState("");
  const [filtroArquivo, setFiltroArquivo] = useState("");
  const [foco, setFoco] = useState<string | null>(null); // caminho mostrado no rodapé
  const [aba, setAba] = useState<"previa" | "detalhes">(() =>
    localStorage.getItem(CHAVE_ABA) === "detalhes" ? "detalhes" : "previa",
  );
  const [paginaInicial, setPaginaInicial] = useState<number | null>(null);
  const [visoes, setVisoes] = useState<VisaoComTotal[]>([]);
  const [visaoSel, setVisaoSel] = useState<number | null>(null);
  const [totalVisao, setTotalVisao] = useState(0);
  const [renomeando, setRenomeando] = useState<string | null>(null);
  const [larguras, setLarguras] = useState<number[]>(() => {
    try {
      const l = JSON.parse(localStorage.getItem(CHAVE_LARGURAS) ?? "");
      if (Array.isArray(l) && l.length === 4) return l;
    } catch {
      /* usa o padrão */
    }
    return LARGURAS_PADRAO;
  });
  const areas = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)];
  // Largura disponível: muda ao redimensionar a janela ou levá-la para outro monitor.
  const [disponivel, setDisponivel] = useState(0);
  const observador = useRef<ResizeObserver | null>(null);
  const medirAreas = useCallback((el: HTMLDivElement | null) => {
    observador.current?.disconnect();
    observador.current = null;
    if (!el) return;
    const obs = new ResizeObserver(() => setDisponivel(el.clientWidth));
    obs.observe(el);
    observador.current = obs;
    setDisponivel(el.clientWidth);
  }, []);
  const efetivas = ajustarLarguras(larguras, disponivel);

  const carregarFilhos = useCallback(
    async (caminho: string) => {
      try {
        const lista = await invoke<Entrada[]>("navegar_subpastas", { pasta: caminho });
        setFilhos((f) => ({ ...f, [caminho]: lista }));
        return lista;
      } catch (e) {
        onErro(String(e));
        return [];
      }
    },
    [onErro],
  );

  const carregarArquivos = useCallback(
    async (caminho: string) => {
      try {
        setArquivos(await invoke<Arquivo[]>("navegar_arquivos", { pasta: caminho }));
      } catch (e) {
        onErro(String(e));
        setArquivos([]);
      }
    },
    [onErro],
  );

  // Raízes (e os nomes das facetas de cada acervo).
  useEffect(() => {
    invoke<Raiz[]>("navegar_raizes")
      .then(async (r) => {
        r = r ?? [];
        setRaizes(r);
        const rot: Record<string, Rotulos | null> = {};
        for (const x of r) rot[x.pasta] = await invoke<Rotulos | null>("rotulos_esquema", { pasta: x.pasta });
        setRotulos(rot);
      })
      .catch((e) => onErro(String(e)));
  }, [versao, onErro]);

  // Visões (com a contagem atual de cada uma).
  useEffect(() => {
    invoke<VisaoComTotal[]>("listar_visoes")
      .then((l) => setVisoes(l ?? []))
      .catch((e) => onErro(String(e)));
  }, [versao, versaoVisoes, onErro]);

  async function carregarVisao(id: number) {
    try {
      const r = await invoke<{ visao: Visao; total: number; arquivos: Arquivo[] }>("navegar_visao", { id });
      setArquivos(r.arquivos);
      setTotalVisao(r.total);
    } catch (e) {
      onErro(String(e));
      setVisaoSel(null);
      setArquivos([]);
    }
  }

  // Visão alterada (na busca) ou o catálogo mudou: refaz a lista.
  useEffect(() => {
    if (visaoSel !== null) {
      if (visoes.some((v) => v.id === visaoSel)) carregarVisao(visaoSel);
      else (setVisaoSel(null), setArquivos([]), setArquivoSel(null));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visoes]);

  function escolherVisao(id: number) {
    setVisaoSel(id);
    setDossie(null);
    setPasta(null);
    setArquivoSel(null);
    setFiltroArquivo("");
    setRenomeando(null);
    setFoco(null);
    carregarVisao(id);
  }

  async function excluirVisao(v: Visao) {
    const ok = await ask(
      `Excluir a visão "${v.nome}"?\n\nSó a busca salva é excluída: nenhum documento é alterado.`,
      { title: "Excluir visão", kind: "warning", okLabel: "Excluir", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    try {
      await invoke("excluir_visao", { id: v.id });
      onVisoesMudaram();
    } catch (e) {
      onErro(String(e));
    }
  }

  async function renomearVisao(v: Visao) {
    if (renomeando === null || !renomeando.trim()) return;
    try {
      await invoke("salvar_visao", { id: v.id, nome: renomeando, filtros: v.filtros });
      setRenomeando(null);
      onVisoesMudaram();
    } catch (e) {
      onErro(String(e));
    }
  }

  // Quando o catálogo muda: recarrega o que está aberto.
  useEffect(() => {
    if (dossie) carregarFilhos(dossie.caminho);
    abertos.forEach((c) => carregarFilhos(c));
    if (pasta) carregarArquivos(pasta);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [versao]);

  function escolherDossie(raiz: string, caminho: string) {
    setVisaoSel(null);
    setDossie({ raiz, caminho });
    setAbertos(new Set());
    setFiltroPasta("");
    setPasta(caminho);
    setArquivoSel(null);
    setFoco(caminho);
    carregarFilhos(caminho);
    carregarArquivos(caminho);
  }

  function escolherPasta(caminho: string) {
    setPasta(caminho);
    setArquivoSel(null);
    setFoco(caminho);
    carregarArquivos(caminho);
  }

  function alternar(caminho: string, abrir?: boolean) {
    setAbertos((a) => {
      const n = new Set(a);
      const deve = abrir ?? !n.has(caminho);
      if (deve) {
        n.add(caminho);
        if (!filhos[caminho]) carregarFilhos(caminho);
      } else n.delete(caminho);
      return n;
    });
  }

  // Abre o dossiê, as pastas do caminho e seleciona o documento.
  async function irPara(destino: Destino) {
    {
      setVisaoSel(null);
      const sep = separador(destino.caminho);
      const relativo = destino.caminho.slice(destino.raiz.length + 1);
      const partes = relativo.split(sep);
      partes.pop(); // o nome do arquivo
      const caminhoDossie = partes.length ? destino.raiz + sep + partes[0] : destino.raiz;
      setDossie({ raiz: destino.raiz, caminho: caminhoDossie });
      setFiltroDossie("");
      setFiltroPasta("");
      setFiltroArquivo("");
      await carregarFilhos(caminhoDossie);
      const novos = new Set<string>();
      let atual = caminhoDossie;
      for (const p of partes.slice(1, -1)) {
        atual = atual + sep + p;
        novos.add(atual);
        await carregarFilhos(atual);
      }
      setAbertos(novos);
      const destinoPasta = pai(destino.caminho);
      setPasta(destinoPasta);
      await carregarArquivos(destinoPasta);
      setArquivoSel(destino.documentoId);
      setPaginaInicial(destino.pagina);
      if (destino.pagina) setAba("previa");
      setFoco(destino.caminho);
      areas[2].current?.focus();
    }
  }

  // Vindo da busca.
  useEffect(() => {
    if (destino) irPara(destino);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [destino]);

  // Divisórias ajustáveis.
  function arrastar(indice: number, e: React.MouseEvent) {
    e.preventDefault();
    const inicio = e.clientX;
    const original = [...efetivas];
    function mover(ev: MouseEvent) {
      const d = ev.clientX - inicio;
      const l = [...original];
      if (indice === 2) l[3] = Math.max(MINIMO, original[3] - d);
      else l[indice] = Math.max(MINIMO, original[indice] + d);
      setLarguras(l);
    }
    function soltar() {
      window.removeEventListener("mousemove", mover);
      window.removeEventListener("mouseup", soltar);
      setLarguras((l) => {
        localStorage.setItem(CHAVE_LARGURAS, JSON.stringify(l));
        return l;
      });
    }
    window.addEventListener("mousemove", mover);
    window.addEventListener("mouseup", soltar);
  }

  // Lista de dossiês (com "Todo o acervo" no início de cada pasta vigiada).
  type ItemDossie = { raiz: Raiz; entrada: Entrada | null; grupo: string | null };
  const itensDossie: ItemDossie[] = useMemo(() => {
    const itens: ItemDossie[] = [];
    for (const r of raizes) {
      itens.push({ raiz: r, entrada: null, grupo: null });
      let grupoAnterior = "";
      for (const e of r.dossies) {
        if (!casa(e.nome, filtroDossie)) continue;
        const grupo =
          e.tipo === "especial" ? "Especiais" : e.tipo === "outra" ? "Outras pastas" : (r.nome_dossie ?? "Pastas");
        itens.push({ raiz: r, entrada: e, grupo: grupo !== grupoAnterior ? grupo : null });
        grupoAnterior = grupo;
      }
    }
    return itens;
  }, [raizes, filtroDossie]);

  // Árvore de pastas, achatada na ordem da tela.
  type ItemPasta = { entrada: Entrada; nivel: number };
  const itensPasta: ItemPasta[] = useMemo(() => {
    if (!dossie) return [];
    const nomeDossie = dossie.caminho.slice(pai(dossie.caminho).length + 1) || dossie.caminho;
    const raizItem: Entrada = {
      nome: dossie.caminho === dossie.raiz ? "Todo o acervo" : nomeDossie,
      caminho: dossie.caminho,
      documentos: 0,
      tem_subpastas: true,
      tipo: "pasta",
    };
    const itens: ItemPasta[] = [{ entrada: raizItem, nivel: 0 }];
    // Com filtro: mostra as pastas (já carregadas) cujo nome casa, e o caminho até elas.
    const temCasamento = (c: string): boolean =>
      (filhos[c] ?? []).some((f) => casa(f.nome, filtroPasta) || temCasamento(f.caminho));
    function descer(caminho: string, nivel: number) {
      for (const f of filhos[caminho] ?? []) {
        const visivel = !filtroPasta || casa(f.nome, filtroPasta) || temCasamento(f.caminho);
        if (!visivel) continue;
        itens.push({ entrada: f, nivel });
        if (abertos.has(f.caminho) || (filtroPasta && temCasamento(f.caminho))) descer(f.caminho, nivel + 1);
      }
    }
    descer(dossie.caminho, 1);
    return itens;
  }, [dossie, filhos, abertos, filtroPasta]);

  const arquivosVisiveis = useMemo(
    () => arquivos.filter((a) => casa(a.nome, filtroArquivo)),
    [arquivos, filtroArquivo],
  );
  const arquivo = arquivos.find((a) => a.id === arquivoSel) ?? null;
  const raizDe = (caminho: string) =>
    raizes.find((r) => caminho.startsWith(r.pasta + separador(r.pasta)))?.pasta ?? null;
  const raizArquivo = arquivo ? raizDe(arquivo.caminho) : null;
  const rot = dossie ? rotulos[dossie.raiz] : raizArquivo ? rotulos[raizArquivo] : null;
  const visao = visoes.find((v) => v.id === visaoSel) ?? null;
  // Onde o documento está, a partir da pasta vigiada (para as listas das visões).
  const localDe = (caminho: string) => {
    const r = raizDe(caminho);
    const p = pai(caminho);
    return r ? p.slice(r.length + 1) || (rotulos[r]?.acervo ?? "") : p;
  };
  const visoesVisiveis = visoes.filter((v) => casa(v.nome, filtroDossie));
  const rotuloFaceta = (f: string) => {
    for (const r of Object.values(rotulos)) if (r?.facetas[f]) return r.facetas[f];
    return f;
  };
  const nomeAcervo = (p: string) => rotulos[p]?.acervo ?? p.split(/[\\/]/).pop() ?? p;

  async function executar(comando: "abrir_documento" | "mostrar_na_pasta", id: number) {
    try {
      await invoke(comando, { documentoId: id });
    } catch (e) {
      onErro(String(e));
    }
  }

  // Teclado: ↑ ↓ escolhem, → e Enter avançam, ← volta.
  function teclasDossie(e: React.KeyboardEvent) {
    // Primeiro as visões, depois os dossiês.
    const nv = visoesVisiveis.length;
    const i =
      visaoSel !== null
        ? visoesVisiveis.findIndex((v) => v.id === visaoSel)
        : nv + itensDossie.findIndex((x) => (x.entrada?.caminho ?? x.raiz.pasta) === dossie?.caminho);
    const ir = (j: number) => {
      j = Math.max(0, Math.min(nv + itensDossie.length - 1, j));
      if (j < nv) return escolherVisao(visoesVisiveis[j].id);
      const x = itensDossie[j - nv];
      if (x) escolherDossie(x.raiz.pasta, x.entrada?.caminho ?? x.raiz.pasta);
    };
    if (e.key === "ArrowDown") (e.preventDefault(), ir(i + 1));
    else if (e.key === "ArrowUp") (e.preventDefault(), ir(i - 1));
    else if (e.key === "ArrowRight" || e.key === "Enter") (e.preventDefault(), areas[1].current?.focus());
  }
  function teclasPasta(e: React.KeyboardEvent) {
    const i = itensPasta.findIndex((x) => x.entrada.caminho === pasta);
    const atual = itensPasta[i];
    const ir = (j: number) => {
      const x = itensPasta[Math.max(0, Math.min(itensPasta.length - 1, j))];
      if (x) escolherPasta(x.entrada.caminho);
    };
    if (e.key === "ArrowDown") (e.preventDefault(), ir(i + 1));
    else if (e.key === "ArrowUp") (e.preventDefault(), ir(i - 1));
    else if (e.key === "ArrowRight") {
      e.preventDefault();
      if (atual && atual.nivel > 0 && atual.entrada.tem_subpastas && !abertos.has(atual.entrada.caminho))
        alternar(atual.entrada.caminho, true);
      else areas[2].current?.focus();
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (atual && abertos.has(atual.entrada.caminho)) alternar(atual.entrada.caminho, false);
      else if (atual && atual.nivel > 1) escolherPasta(pai(atual.entrada.caminho));
      else areas[0].current?.focus();
    } else if (e.key === "Enter") (e.preventDefault(), areas[2].current?.focus());
  }
  function teclasArquivo(e: React.KeyboardEvent) {
    const i = arquivosVisiveis.findIndex((a) => a.id === arquivoSel);
    const ir = (j: number) => {
      const a = arquivosVisiveis[Math.max(0, Math.min(arquivosVisiveis.length - 1, j))];
      if (a) (setArquivoSel(a.id), setPaginaInicial(a.pagina ?? null), setFoco(a.caminho));
    };
    if (e.key === "ArrowDown") (e.preventDefault(), ir(i + 1));
    else if (e.key === "ArrowUp") (e.preventDefault(), ir(i - 1));
    else if (e.key === "ArrowLeft") (e.preventDefault(), areas[1].current?.focus());
    else if (e.key === "Enter" && arquivo) {
      e.preventDefault();
      executar(e.ctrlKey ? "mostrar_na_pasta" : "abrir_documento", arquivo.id);
    }
  }

  // Mantém o item escolhido visível ao andar pelo teclado.
  useEffect(() => {
    for (const a of areas) a.current?.querySelector(".escolhido")?.scrollIntoView({ block: "nearest" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dossie, pasta, arquivoSel, visaoSel]);

  if (raizes.length === 0) {
    return (
      <section className="cartao">
        <p className="vazio">
          Nenhuma pasta vigiada ainda. Use a aba <strong>Pastas vigiadas</strong> para adicionar uma.
        </p>
      </section>
    );
  }

  const colunas = `${efetivas[0]}px 5px ${efetivas[1]}px 5px minmax(${MINIMO}px, 1fr) 5px ${efetivas[3]}px`;

  return (
    <section className="navegacao">
      <div className="nav-areas" ref={medirAreas} style={{ gridTemplateColumns: colunas }}>
        {/* 1. Dossiês */}
        <div className="nav-area">
          <h3>{raizes.length === 1 && raizes[0].nome_dossie ? `${raizes[0].nome_dossie}s` : "Dossiês"}</h3>
          <input
            className="nav-filtro"
            placeholder="Filtrar…"
            value={filtroDossie}
            onChange={(e) => setFiltroDossie(e.target.value)}
          />
          <div className="nav-lista" tabIndex={0} ref={areas[0]} onKeyDown={teclasDossie}>
            {visoesVisiveis.length > 0 && <div className="nav-grupo raiz">Visões</div>}
            {visoesVisiveis.map((v) => (
              <div
                key={`visao-${v.id}`}
                className={`nav-item visao ${visaoSel === v.id ? "escolhido" : ""}`}
                onClick={() => escolherVisao(v.id)}
                title={descrever(v.filtros, rotuloFaceta, nomeAcervo).join(" · ")}
              >
                <span className="nome">◆ {v.nome}</span>
                <span className="qtd">{v.total}</span>
              </div>
            ))}
            {itensDossie.map((x) => {
              const caminho = x.entrada?.caminho ?? x.raiz.pasta;
              const escolhido = dossie?.caminho === caminho;
              return (
                <div key={caminho}>
                  {x.entrada === null && (
                    <div className="nav-grupo raiz" title={x.raiz.pasta}>
                      {x.raiz.acervo ?? x.raiz.pasta.split(/[\\/]/).pop()}
                    </div>
                  )}
                  {x.grupo && <div className="nav-grupo">{x.grupo}</div>}
                  <div
                    className={`nav-item ${escolhido ? "escolhido" : ""} ${x.entrada?.tipo ?? "todo"}`}
                    onClick={() => escolherDossie(x.raiz.pasta, caminho)}
                    title={caminho}
                  >
                    <span className="nome">{x.entrada ? x.entrada.nome : "Todo o acervo"}</span>
                    <span className="qtd">{x.entrada ? x.entrada.documentos : x.raiz.documentos}</span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
        <div className="divisoria" onMouseDown={(e) => arrastar(0, e)} />

        {/* 2. Pastas */}
        <div className="nav-area">
          <h3>{visao ? "Visão" : "Pastas"}</h3>
          <input
            className="nav-filtro"
            placeholder="Filtrar pastas abertas…"
            value={filtroPasta}
            onChange={(e) => setFiltroPasta(e.target.value)}
            disabled={!dossie}
            hidden={!!visao}
          />
          <div className="nav-lista" tabIndex={0} ref={areas[1]} onKeyDown={teclasPasta}>
            {visao && (
              <div className="nav-visao">
                {renomeando === null ? (
                  <strong className="nome-visao">◆ {visao.nome}</strong>
                ) : (
                  <form
                    className="visao-form"
                    onSubmit={(e) => {
                      e.preventDefault();
                      renomearVisao(visao);
                    }}
                  >
                    <input
                      autoFocus
                      value={renomeando}
                      maxLength={80}
                      onChange={(e) => setRenomeando(e.target.value)}
                      onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), setRenomeando(null))}
                    />
                    <button className="pequeno" type="submit" disabled={!renomeando.trim()}>
                      Salvar
                    </button>
                  </form>
                )}
                <p className="dica">Busca salva: os documentos aparecem onde estiverem, em qualquer pasta.</p>
                <ul className="visao-descricao">
                  {descrever(visao.filtros, rotuloFaceta, nomeAcervo).map((d) => (
                    <li key={d}>{d}</li>
                  ))}
                  {descrever(visao.filtros, rotuloFaceta, nomeAcervo).length === 0 && <li>Todos os documentos</li>}
                </ul>
                <p>
                  <strong>{totalVisao}</strong> documento{totalVisao === 1 ? "" : "s"}
                </p>
                <div className="botoes-detalhe">
                  <button className="pequeno" onClick={() => onEditarVisao(visao)}>
                    Editar na busca
                  </button>
                  <button className="secundario pequeno" onClick={() => setRenomeando(visao.nome)}>
                    Renomear
                  </button>
                  <button className="secundario pequeno" onClick={() => excluirVisao(visao)}>
                    Excluir
                  </button>
                </div>
              </div>
            )}
            {!dossie && !visao && <p className="vazio">Escolha um dossiê.</p>}
            {itensPasta.map(({ entrada: e, nivel }) => (
              <div
                key={e.caminho}
                className={`nav-item pasta ${pasta === e.caminho ? "escolhido" : ""}`}
                style={{ paddingLeft: `${0.4 + nivel * 0.9}rem` }}
                onClick={() => escolherPasta(e.caminho)}
                onDoubleClick={() => nivel > 0 && alternar(e.caminho)}
                title={e.caminho}
              >
                <span
                  className="seta"
                  onClick={(ev) => {
                    ev.stopPropagation();
                    if (nivel > 0 && e.tem_subpastas) alternar(e.caminho);
                  }}
                >
                  {nivel === 0 ? "▾" : e.tem_subpastas ? (abertos.has(e.caminho) ? "▾" : "▸") : ""}
                </span>
                <span className="nome">📁 {e.nome}</span>
                {nivel > 0 && <span className="qtd">{e.documentos || ""}</span>}
              </div>
            ))}
          </div>
        </div>
        <div className="divisoria" onMouseDown={(e) => arrastar(1, e)} />

        {/* 3. Arquivos */}
        <div className="nav-area">
          <h3>
            Arquivos{" "}
            {(pasta || visao) && <span className="contagem">{arquivosVisiveis.length}</span>}
          </h3>
          <input
            className="nav-filtro"
            placeholder="Filtrar arquivos…"
            value={filtroArquivo}
            onChange={(e) => setFiltroArquivo(e.target.value)}
            disabled={!pasta && !visao}
          />
          <div className="nav-lista" tabIndex={0} ref={areas[2]} onKeyDown={teclasArquivo}>
            {visao && totalVisao > arquivos.length && (
              <p className="dica nav-aviso">
                Mostrando os {arquivos.length} primeiros de {totalVisao}. Afunile a visão na busca para ver os demais.
              </p>
            )}
            {visao && arquivosVisiveis.length === 0 && (
              <p className="vazio">{arquivos.length ? "Nenhum arquivo com esse nome." : "A visão não encontra nenhum documento agora."}</p>
            )}
            {pasta && arquivosVisiveis.length === 0 && (
              <p className="vazio">
                {arquivos.length ? "Nenhum arquivo com esse nome." : "Nenhum documento direto nesta pasta."}
              </p>
            )}
            {arquivosVisiveis.map((a) => {
              const sit = a.situacao ? SITUACOES[a.situacao] : null;
              return (
                <div
                  key={a.id}
                  className={`nav-item arquivo ${arquivoSel === a.id ? "escolhido" : ""}`}
                  onClick={() => (setArquivoSel(a.id), setPaginaInicial(a.pagina ?? null), setFoco(a.caminho))}
                  onDoubleClick={() => executar("abrir_documento", a.id)}
                  title={a.caminho}
                >
                  <span className="icone" title={LEITURAS[a.leitura]}>
                    {ICONES_LEITURA[a.leitura] ?? ""}
                  </span>
                  <span className="nome">
                    {a.nome}
                    {visao && <small className="local">{localDe(a.caminho)}</small>}
                  </span>
                  {visao && a.pagina ? <span className="pagina-achada">p. {a.pagina}</span> : null}
                  {sit && <span className={`selo ${sit.classe}`}>{sit.nome}</span>}
                </div>
              );
            })}
          </div>
        </div>
        <div className="divisoria" onMouseDown={(e) => arrastar(2, e)} />

        {/* 4. Pré-visualização e detalhes */}
        <div className="nav-area detalhes">
          <div className="nav-abas" role="tablist">
            {(["previa", "detalhes"] as const).map((a) => (
              <button
                key={a}
                role="tab"
                aria-selected={aba === a}
                className={aba === a ? "ativa" : ""}
                onClick={() => (setAba(a), localStorage.setItem(CHAVE_ABA, a))}
              >
                {a === "previa" ? "Pré-visualização" : "Detalhes"}
              </button>
            ))}
          </div>
          {!arquivo ? (
            <p className="vazio">Escolha um arquivo.</p>
          ) : aba === "previa" ? (
            <Previa
              documentoId={arquivo.id}
              versaoArquivo={`${arquivo.modificado_em}-${arquivo.tamanho}`}
              pagina={paginaInicial}
              onAbrir={() => executar("abrir_documento", arquivo.id)}
            />
          ) : (
            <div className="nav-detalhes">
              <strong className="nome-detalhe">{arquivo.nome}</strong>
              <div className="botoes-detalhe">
                <button onClick={() => executar("abrir_documento", arquivo.id)}>Abrir</button>
                <button className="secundario" onClick={() => executar("mostrar_na_pasta", arquivo.id)}>
                  Mostrar na pasta
                </button>
                {visao && raizArquivo && (
                  <button
                    className="secundario"
                    title="Abre a pasta do documento na navegação"
                    onClick={() => irPara({ raiz: raizArquivo, caminho: arquivo.caminho, documentoId: arquivo.id, pagina: null })}
                  >
                    Ir para a pasta
                  </button>
                )}
                {arquivo.situacao && (
                  <button className="secundario" onClick={() => onFicha(arquivo.id)}>
                    Ficha…
                  </button>
                )}
              </div>
              {arquivo.situacao && SITUACOES[arquivo.situacao] && (
                <p>
                  <span className={`selo ${SITUACOES[arquivo.situacao].classe}`}>
                    {SITUACOES[arquivo.situacao].nome}
                  </span>
                  {arquivo.motivo && <span className="motivo"> {arquivo.motivo}</span>}
                </p>
              )}
              <table className="tabela-detalhe">
                <tbody>
                  {arquivo.ficha.map((v) => (
                    <tr key={v.faceta + v.valor}>
                      <th>{rot?.facetas[v.faceta] ?? v.faceta}</th>
                      <td>
                        <span className={`valor ${v.origem === "manual" ? "manual" : ""}`}>{v.valor}</span>
                        {v.faceta === "tipo_documento" && rot?.tipos[v.valor] && (
                          <small> {rot.tipos[v.valor]}</small>
                        )}
                      </td>
                    </tr>
                  ))}
                  <tr>
                    <th>Conteúdo</th>
                    <td>
                      {LEITURAS[arquivo.leitura] ?? arquivo.leitura}
                      {arquivo.paginas ? ` · ${arquivo.paginas} página${arquivo.paginas > 1 ? "s" : ""}` : ""}
                    </td>
                  </tr>
                  <tr>
                    <th>Tamanho</th>
                    <td>{tamanho(arquivo.tamanho)}</td>
                  </tr>
                  <tr>
                    <th>Modificado</th>
                    <td>{data(arquivo.modificado_em)}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>
      <div className="nav-rodape" title={foco ?? ""}>
        {foco ?? "Escolha um dossiê, uma pasta e um arquivo. Teclado: ↑ ↓ escolhem, → avança, ← volta, Enter abre."}
        {foco && pasta && (
          <button className="discreto pequeno" onClick={() => invoke("abrir_pasta", { pasta }).catch((e) => onErro(String(e)))}>
            Abrir pasta no Explorador
          </button>
        )}
      </div>
    </section>
  );
}
