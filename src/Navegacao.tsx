import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import Previa from "./Previa";
import { Icone, type NomeIcone } from "./Icones";
import { descrever, type Visao, type VisaoComTotal } from "./visoes";

type ValorFicha = { detalhe: string; valor: string; origem: string };
type Entrada = {
  nome: string;
  caminho: string;
  documentos: number;
  tem_subpastas: boolean;
  tipo: "gaveta" | "especial" | "outra" | "pasta";
};
type Raiz = {
  pasta: string;
  gabinete: string | null;
  nome_gaveta: string | null;
  documentos: number;
  documentos_na_raiz: number;
  gavetas: Entrada[];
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
  /** Só na nuvem (sem cópia no computador). */
  na_nuvem: boolean;
};
type Rotulos = { gabinete: string; detalhes: Record<string, string>; tipos: Record<string, string> };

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
/** "1 gaveta", "12 gavetas". */
const contar = (n: number, um: string, varios: string) => `${n.toLocaleString("pt-BR")} ${n === 1 ? um : varios}`;

/** Tamanho do arquivo: "850 B", "248 KB", "1,2 MB". */
function tamanhoLegivel(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} MB`;
}

/** Segunda linha do arquivo: "248 KB · 2 págs · 15/12/2015". */
function resumoArquivo(a: Arquivo): string {
  const partes = [tamanhoLegivel(a.tamanho)];
  if (a.paginas) partes.push(a.paginas === 1 ? "1 pág" : `${a.paginas} págs`);
  if (a.modificado_em > 0) partes.push(new Date(a.modificado_em).toLocaleDateString("pt-BR"));
  return partes.join(" · ");
}

const CHAVE_SOMENTE_PDF = "kacervo.navegacao.somente_pdf";
/** Gabinete escolhido na barra de gabinetes (a pasta vigiada; vazio = todos). */
const CHAVE_GABINETE = "kacervo.navegacao.gabinete";

const ICONES_LEITURA: Record<string, NomeIcone> = {
  lido: "documento",
  sem_texto: "imagem",
  protegido: "cadeado",
  erro: "alerta",
  pendente: "relogio",
  nao_lido: "arquivo",
};

// v3: a pré-visualização (4ª área) ocupa o resto; as larguras guardadas são das áreas 1, 2 e 3.
// (v3 = larguras para as fontes do Stitch, mais largas: as guardadas antes são descartadas uma vez.)
const CHAVE_LARGURAS = "kacervo.navegacao.larguras.v3";
const CHAVE_ABA = "kacervo.navegacao.aba";
const LARGURAS_PADRAO = [225, 215, 290, 0];
const MINIMO = 120;
/** Menor largura das áreas 1, 2 e 3 quando a janela fica estreita. */
const MINIMOS = [120, 120, 180, 0];
/** A pré-visualização nunca fica mais estreita que isto (é a área que mais precisa de espaço). */
const MINIMO_PREVIA = 300;
const DIVISORIA = 6;
const DIVISORIAS = 3 * DIVISORIA;

/** Larguras que cabem na janela: se as guardadas não deixam espaço para a pré-visualização,
 *  encolhe as áreas 1, 2 e 3 na mesma proporção (sem passar dos mínimos). */
export function ajustarLarguras(l: number[], disponivel: number): number[] {
  if (!disponivel) return l;
  const fixas = l[0] + l[1] + l[2];
  const cabe = disponivel - DIVISORIAS - MINIMO_PREVIA;
  if (fixas <= cabe) return l;
  const f = Math.max(0, cabe) / fixas;
  return l.map((w, i) => (i === 3 ? w : Math.max(MINIMOS[i], Math.floor(w * f))));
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
  /** Lugar no topo da janela onde aparece o caminho ativo (Gabinete › Gaveta › pasta). */
  slotCaminho?: HTMLElement | null;
};

export default function Navegacao({
  versao,
  versaoVisoes,
  destino,
  onEditarVisao,
  onVisoesMudaram,
  onFicha,
  onErro,
  slotCaminho,
}: Props) {
  const [raizes, setRaizes] = useState<Raiz[]>([]);
  const [rotulos, setRotulos] = useState<Record<string, Rotulos | null>>({});
  const [gaveta, setGaveta] = useState<{ raiz: string; caminho: string } | null>(null);
  const [filhos, setFilhos] = useState<Record<string, Entrada[]>>({});
  const [abertos, setAbertos] = useState<Set<string>>(new Set());
  const [pasta, setPasta] = useState<string | null>(null);
  const [arquivos, setArquivos] = useState<Arquivo[]>([]);
  const [arquivoSel, setArquivoSel] = useState<number | null>(null);
  const [filtroGaveta, setFiltroGaveta] = useState("");
  const [filtroPasta, setFiltroPasta] = useState("");
  const [filtroArquivo, setFiltroArquivo] = useState("");
  const [somentePdf, setSomentePdf] = useState(() => localStorage.getItem(CHAVE_SOMENTE_PDF) === "1");
  const [gabinete, setGabinete] = useState(() => localStorage.getItem(CHAVE_GABINETE) ?? "");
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

  // Só vale a resposta do último pedido de arquivos (elas podem chegar fora de ordem).
  const pedidoArquivos = useRef(0);

  const carregarArquivos = useCallback(
    async (caminho: string) => {
      const pedido = ++pedidoArquivos.current;
      try {
        const lista = await invoke<Arquivo[]>("navegar_arquivos", { pasta: caminho });
        if (pedido === pedidoArquivos.current) setArquivos(lista);
      } catch (e) {
        if (pedido !== pedidoArquivos.current) return;
        onErro(String(e));
        setArquivos([]);
      }
    },
    [onErro],
  );

  // Raízes (e os nomes dos detalhes de cada gabinete).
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
    const pedido = ++pedidoArquivos.current;
    try {
      const r = await invoke<{ visao: Visao; total: number; arquivos: Arquivo[] }>("navegar_visao", { id });
      if (pedido !== pedidoArquivos.current) return;
      setArquivos(r.arquivos);
      setTotalVisao(r.total);
    } catch (e) {
      if (pedido !== pedidoArquivos.current) return;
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
    setGaveta(null);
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
    if (gaveta) carregarFilhos(gaveta.caminho);
    abertos.forEach((c) => carregarFilhos(c));
    if (pasta) carregarArquivos(pasta);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [versao]);

  function escolherGaveta(raiz: string, caminho: string) {
    setVisaoSel(null);
    setGaveta({ raiz, caminho });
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

  // Abre a gaveta, as pastas do caminho e seleciona o documento.
  async function irPara(destino: Destino) {
    {
      setVisaoSel(null);
      const sep = separador(destino.caminho);
      const relativo = destino.caminho.slice(destino.raiz.length + 1);
      const partes = relativo.split(sep);
      partes.pop(); // o nome do arquivo
      const caminhoGaveta = partes.length ? destino.raiz + sep + partes[0] : destino.raiz;
      setGaveta({ raiz: destino.raiz, caminho: caminhoGaveta });
      setFiltroGaveta("");
      setFiltroPasta("");
      setFiltroArquivo("");
      await carregarFilhos(caminhoGaveta);
      const novos = new Set<string>();
      let atual = caminhoGaveta;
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
      // Não deixa a área crescer a ponto de apertar a pré-visualização abaixo do mínimo.
      const outras = original[0] + original[1] + original[2] - original[indice];
      const maximo = Math.max(MINIMO, disponivel - DIVISORIAS - MINIMO_PREVIA - outras);
      l[indice] = Math.min(maximo, Math.max(MINIMO, original[indice] + d));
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

  // Lista de gavetas (com "Todo o gabinete" no início de cada pasta vigiada).
  type ItemGaveta = { raiz: Raiz; entrada: Entrada | null; grupo: string | null };
  const itensGaveta: ItemGaveta[] = useMemo(() => {
    const itens: ItemGaveta[] = [];
    const algum = raizes.some((r) => r.pasta === gabinete);
    for (const r of raizes) {
      if (algum && r.pasta !== gabinete) continue;
      itens.push({ raiz: r, entrada: null, grupo: null });
      let grupoAnterior = "";
      for (const e of r.gavetas) {
        if (!casa(e.nome, filtroGaveta)) continue;
        const grupo =
          e.tipo === "especial" ? "Especiais" : e.tipo === "outra" ? "Outras pastas" : (r.nome_gaveta ?? "Pastas");
        itens.push({ raiz: r, entrada: e, grupo: grupo !== grupoAnterior ? grupo : null });
        grupoAnterior = grupo;
      }
    }
    return itens;
  }, [raizes, filtroGaveta, gabinete]);

  // Árvore de pastas, achatada na ordem da tela.
  type ItemPasta = { entrada: Entrada; nivel: number };
  const itensPasta: ItemPasta[] = useMemo(() => {
    if (!gaveta) return [];
    const nomeGaveta = gaveta.caminho.slice(pai(gaveta.caminho).length + 1) || gaveta.caminho;
    const raizItem: Entrada = {
      nome: gaveta.caminho === gaveta.raiz ? "Todo o gabinete" : nomeGaveta,
      caminho: gaveta.caminho,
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
    descer(gaveta.caminho, 1);
    return itens;
  }, [gaveta, filhos, abertos, filtroPasta]);

  const arquivosVisiveis = useMemo(
    () => arquivos.filter((a) => casa(a.nome, filtroArquivo) && (!somentePdf || /\.pdf$/i.test(a.nome))),
    [arquivos, filtroArquivo, somentePdf],
  );
  const arquivo = arquivos.find((a) => a.id === arquivoSel) ?? null;
  const raizDe = (caminho: string) =>
    raizes.find((r) => caminho.startsWith(r.pasta + separador(r.pasta)))?.pasta ?? null;
  const raizArquivo = arquivo ? raizDe(arquivo.caminho) : null;
  const rot = gaveta ? rotulos[gaveta.raiz] : raizArquivo ? rotulos[raizArquivo] : null;
  const visao = visoes.find((v) => v.id === visaoSel) ?? null;
  // Onde o documento está, a partir da pasta vigiada (para as listas das visões).
  const localDe = (caminho: string) => {
    const r = raizDe(caminho);
    const p = pai(caminho);
    return r ? p.slice(r.length + 1) || (rotulos[r]?.gabinete ?? "") : p;
  };
  const visoesVisiveis = visoes.filter((v) => casa(v.nome, filtroGaveta));
  const rotuloDetalhe = (f: string) => {
    for (const r of Object.values(rotulos)) if (r?.detalhes[f]) return r.detalhes[f];
    return f;
  };
  const nomeGabinete = (p: string) => rotulos[p]?.gabinete ?? p.split(/[\\/]/).pop() ?? p;

  async function executar(comando: "abrir_documento" | "mostrar_na_pasta", id: number) {
    try {
      await invoke(comando, { documentoId: id });
    } catch (e) {
      onErro(String(e));
    }
  }

  // Teclado: ↑ ↓ escolhem, → e Enter avançam, ← volta.
  function teclasGaveta(e: React.KeyboardEvent) {
    // Primeiro as visões, depois as gavetas.
    const nv = visoesVisiveis.length;
    const i =
      visaoSel !== null
        ? visoesVisiveis.findIndex((v) => v.id === visaoSel)
        : nv + itensGaveta.findIndex((x) => (x.entrada?.caminho ?? x.raiz.pasta) === gaveta?.caminho);
    const ir = (j: number) => {
      j = Math.max(0, Math.min(nv + itensGaveta.length - 1, j));
      if (j < nv) return escolherVisao(visoesVisiveis[j].id);
      const x = itensGaveta[j - nv];
      if (x) escolherGaveta(x.raiz.pasta, x.entrada?.caminho ?? x.raiz.pasta);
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
  }, [gaveta, pasta, arquivoSel, visaoSel]);

  // Barra de gabinetes: escolher um mostra só as gavetas dele (a escolha fica guardada).
  const gabineteValido = raizes.some((r) => r.pasta === gabinete);
  function escolherGabinete(p: string) {
    setGabinete(p);
    localStorage.setItem(CHAVE_GABINETE, p);
    setFiltroGaveta("");
    if (p && gaveta?.raiz !== p && visaoSel === null) escolherGaveta(p, p);
  }

  // Caminho ativo no topo da janela: Gabinete › Gaveta › pastas, cada trecho clicável.
  type Trecho = { nome: string; titulo?: string; classe?: string; acao?: () => void };
  const trechos: Trecho[] = [];
  if (visao) {
    trechos.push({ nome: "Visões" }, { nome: visao.nome, classe: "longo" });
  } else if (gaveta) {
    const { raiz, caminho: cg } = gaveta;
    const sep = separador(raiz);
    trechos.push({ nome: nomeGabinete(raiz), titulo: raiz, acao: () => escolherGaveta(raiz, raiz) });
    if (cg !== raiz)
      trechos.push({ nome: cg.slice(pai(cg).length + 1) || cg, titulo: cg, classe: "longo", acao: () => escolherPasta(cg) });
    if (pasta && pasta.startsWith(cg + sep)) {
      let atual = cg;
      for (const parte of pasta.slice(cg.length + 1).split(sep)) {
        atual = atual + sep + parte;
        const destinoTrecho = atual;
        trechos.push({ nome: parte, titulo: destinoTrecho, acao: () => escolherPasta(destinoTrecho) });
      }
    }
  }
  const caminhoAtivo =
    slotCaminho && trechos.length > 0
      ? createPortal(
          <nav className="caminho-ativo" aria-label="Caminho ativo">
            <span className="caminho-barra" aria-hidden="true">
              /
            </span>
            {trechos.map((t, i) => {
              const classe = `caminho-trecho ${t.classe ?? ""} ${i === trechos.length - 1 ? "atual" : ""}`;
              return (
                <Fragment key={i}>
                  {i > 0 && <Icone nome="setaDireita" tamanho={12} className="caminho-seta" />}
                  {t.acao ? (
                    <button type="button" className={classe} title={t.titulo} onClick={t.acao}>
                      {t.nome}
                    </button>
                  ) : (
                    <span className={classe}>{t.nome}</span>
                  )}
                </Fragment>
              );
            })}
          </nav>,
          slotCaminho,
        )
      : null;

  if (raizes.length === 0) {
    return (
      <section className="cartao">
        <p className="vazio">
          Nenhuma pasta vigiada ainda. Use a aba <strong>Pastas vigiadas</strong> para adicionar uma.
        </p>
      </section>
    );
  }

  const colunas =
    `${efetivas[0]}px ${DIVISORIA}px ${efetivas[1]}px ${DIVISORIA}px ${efetivas[2]}px ${DIVISORIA}px ` +
    `minmax(200px, 1fr)`;
  const divisoria = (i: number) => (
    <div
      className="divisoria"
      role="separator"
      aria-orientation="vertical"
      title="Arraste para ajustar a largura"
      onMouseDown={(e) => arrastar(i, e)}
    />
  );
  const situacaoDe = (a: Arquivo) => {
    const sit = a.situacao ? SITUACOES[a.situacao] : null;
    if (!sit) return null;
    // "No padrão" é o normal: só um sinal discreto; as demais situações aparecem por extenso.
    if (sit.classe === "ok") return <Icone nome="certo" titulo={sit.nome} className="sit-ok" />;
    return <span className={`selo ${sit.classe}`}>{sit.nome}</span>;
  };

  return (
    <section className="navegacao">
      {caminhoAtivo}
      {raizes.length > 1 && (
        <div className="barra-gabinetes" role="toolbar" aria-label="Gabinetes">
          <span className="barra-gabinetes-rotulo">Gabinetes:</span>
          {[
            { pasta: "", nome: "Todos" },
            ...raizes.map((r) => ({ pasta: r.pasta, nome: r.gabinete ?? nomeGabinete(r.pasta) })),
          ].map((g) => {
            const ligado = g.pasta ? gabinete === g.pasta : !gabineteValido;
            return (
              <button
                key={g.pasta || "todos"}
                className={`chip ${ligado ? "ligado" : ""}`}
                aria-pressed={ligado}
                title={g.pasta || "Mostrar as gavetas de todos os gabinetes"}
                onClick={() => escolherGabinete(g.pasta)}
              >
                {ligado && <Icone nome="certo" tamanho={12} />}
                {g.nome}
              </button>
            );
          })}
        </div>
      )}
      <div className="nav-areas" ref={medirAreas} style={{ gridTemplateColumns: colunas }}>
        {/* 1. Gavetas */}
        <div className="nav-area">
          <div className="nav-cabeca">
            <h3>{raizes.length === 1 && raizes[0].nome_gaveta ? `${raizes[0].nome_gaveta}s` : "Gavetas"}</h3>
            <span className="contagem">{contar(itensGaveta.filter((x) => x.entrada).length, "gaveta", "gavetas")}</span>
          </div>
          <input
            className="nav-filtro"
            placeholder="Filtrar…"
            value={filtroGaveta}
            onChange={(e) => setFiltroGaveta(e.target.value)}
          />
          <div className="nav-lista" tabIndex={0} ref={areas[0]} onKeyDown={teclasGaveta}>
            {visoesVisiveis.length > 0 && <div className="nav-grupo raiz">Visões</div>}
            {visoesVisiveis.map((v) => (
              <div
                key={`visao-${v.id}`}
                className={`nav-item visao ${visaoSel === v.id ? "escolhido" : ""}`}
                onClick={() => escolherVisao(v.id)}
                title={descrever(v.filtros, rotuloDetalhe, nomeGabinete).join(" · ")}
              >
                <Icone nome="visao" className="icone" cheio={visaoSel === v.id} />
                <span className="nome">{v.nome}</span>
                <span className="qtd">{v.total}</span>
              </div>
            ))}
            {itensGaveta.map((x) => {
              const caminho = x.entrada?.caminho ?? x.raiz.pasta;
              const escolhido = gaveta?.caminho === caminho;
              return (
                <div key={caminho}>
                  {x.entrada === null && (
                    <div className="nav-grupo raiz" title={x.raiz.pasta}>
                      {x.raiz.gabinete ?? x.raiz.pasta.split(/[\\/]/).pop()}
                    </div>
                  )}
                  {x.grupo && <div className="nav-grupo">{x.grupo}</div>}
                  <div
                    className={`nav-item ${escolhido ? "escolhido" : ""} ${x.entrada?.tipo ?? "todo"}`}
                    onClick={() => escolherGaveta(x.raiz.pasta, caminho)}
                    title={caminho}
                  >
                    {x.entrada ? (
                      <Icone nome={escolhido ? "pastaAberta" : "pasta"} className="icone pasta-icone" cheio={escolhido} />
                    ) : (
                      <Icone nome="gabinete" className="icone" cheio={escolhido} />
                    )}
                    <span className="nome">{x.entrada ? x.entrada.nome : "Todo o gabinete"}</span>
                    <span className="qtd">{x.entrada ? x.entrada.documentos : x.raiz.documentos}</span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
        {divisoria(0)}

        {/* 2. Pastas */}
        <div className="nav-area">
          <div className="nav-cabeca">
            <h3>{visao ? "Visão" : "Pastas"}</h3>
            {gaveta && !visao && (
              <span className="contagem">{contar(itensPasta.length - 1, "pasta", "pastas")}</span>
            )}
          </div>
          {gaveta && !visao && (
            <div className="nav-ativa" title={gaveta.caminho}>
              <small>{gaveta.caminho === gaveta.raiz ? "Gabinete" : "Gaveta ativa"}</small>
              <strong>
                {gaveta.caminho === gaveta.raiz
                  ? nomeGabinete(gaveta.raiz)
                  : gaveta.caminho.slice(pai(gaveta.caminho).length + 1) || gaveta.caminho}
              </strong>
            </div>
          )}
          <input
            className="nav-filtro"
            placeholder="Filtrar pastas abertas…"
            value={filtroPasta}
            onChange={(e) => setFiltroPasta(e.target.value)}
            disabled={!gaveta}
            hidden={!!visao}
          />
          <div className="nav-lista" tabIndex={0} ref={areas[1]} onKeyDown={teclasPasta}>
            {visao && (
              <div className="nav-visao">
                {renomeando === null ? (
                  <strong className="nome-visao">
                    <Icone nome="visao" /> {visao.nome}
                  </strong>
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
                  {descrever(visao.filtros, rotuloDetalhe, nomeGabinete).map((d) => (
                    <li key={d}>{d}</li>
                  ))}
                  {descrever(visao.filtros, rotuloDetalhe, nomeGabinete).length === 0 && <li>Todos os documentos</li>}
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
            {!gaveta && !visao && <p className="vazio">Escolha uma gaveta.</p>}
            {itensPasta.map(({ entrada: e, nivel }) => {
              const aberto = nivel === 0 || abertos.has(e.caminho);
              return (
                <div
                  key={e.caminho}
                  className={`nav-item pasta ${pasta === e.caminho ? "escolhido" : ""}`}
                  style={{ paddingLeft: `${0.3 + nivel * 0.75}rem` }}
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
                    {(nivel === 0 || e.tem_subpastas) && (
                      <Icone nome={aberto ? "setaBaixo" : "setaDireita"} tamanho={12} />
                    )}
                  </span>
                  <Icone
                    nome={aberto && e.tem_subpastas ? "pastaAberta" : "pasta"}
                    className="icone pasta-icone"
                    cheio={pasta === e.caminho}
                  />
                  <span className="nome">{e.nome}</span>
                  {nivel > 0 && <span className="qtd">{e.documentos || ""}</span>}
                </div>
              );
            })}
          </div>
        </div>
        {divisoria(1)}

        {/* 3. Arquivos */}
        <div className="nav-area">
          <div className="nav-cabeca">
            <h3>Arquivos</h3>
            {(pasta || visao) && <span className="contagem">{contar(arquivosVisiveis.length, "item", "itens")}</span>}
            <button
              className={`chip ${somentePdf ? "ligado" : ""}`}
              aria-pressed={somentePdf}
              title="Mostrar só os arquivos PDF"
              onClick={() => {
                setSomentePdf(!somentePdf);
                localStorage.setItem(CHAVE_SOMENTE_PDF, somentePdf ? "0" : "1");
              }}
            >
              {somentePdf && <Icone nome="certo" tamanho={12} />}
              <span className="rotulo-longo">Somente </span>PDF
            </button>
          </div>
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
              <p className="vazio">{arquivos.length ? "Nenhum arquivo com esse filtro." : "A visão não encontra nenhum documento agora."}</p>
            )}
            {pasta && arquivosVisiveis.length === 0 && (
              <p className="vazio">
                {arquivos.length ? "Nenhum arquivo com esse filtro." : "Nenhum documento direto nesta pasta."}
              </p>
            )}
            {arquivosVisiveis.map((a) => (
              <div
                key={a.id}
                className={`nav-item arquivo duas-linhas ${arquivoSel === a.id ? "escolhido" : ""}`}
                onClick={() => (setArquivoSel(a.id), setPaginaInicial(a.pagina ?? null), setFoco(a.caminho))}
                onDoubleClick={() => executar("abrir_documento", a.id)}
                title={a.caminho}
              >
                <Icone
                  nome={ICONES_LEITURA[a.leitura] ?? "arquivo"}
                  titulo={LEITURAS[a.leitura]}
                  className={`icone leitura-${a.leitura}`}
                  cheio={arquivoSel === a.id}
                />
                <span className="nome">
                  <span className="nome-texto">{a.nome}</span>
                  <small className="local">
                    {visao ? `${localDe(a.caminho)} · ${resumoArquivo(a)}` : resumoArquivo(a)}
                  </small>
                </span>
                {visao && a.pagina ? <span className="pagina-achada">p. {a.pagina}</span> : null}
                {situacaoDe(a)}
              </div>
            ))}
          </div>
        </div>
        {divisoria(2)}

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
            {arquivo && (
              <span className="nav-abas-nome" title={arquivo.caminho}>
                {arquivo.nome}
              </span>
            )}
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
              <strong className="nome-detalhe">
                <Icone nome={ICONES_LEITURA[arquivo.leitura] ?? "arquivo"} /> {arquivo.nome}
              </strong>
              <div className="botoes-detalhe">
                <button onClick={() => executar("abrir_documento", arquivo.id)}>
                  <Icone nome="abrir" /> Abrir
                </button>
                <button className="secundario" onClick={() => executar("mostrar_na_pasta", arquivo.id)}>
                  <Icone nome="pasta" /> Mostrar na pasta
                </button>
                {visao && raizArquivo && (
                  <button
                    className="secundario"
                    title="Abre a pasta do documento na navegação"
                    onClick={() => irPara({ raiz: raizArquivo, caminho: arquivo.caminho, documentoId: arquivo.id, pagina: null })}
                  >
                    <Icone nome="ir" /> Ir para a pasta
                  </button>
                )}
                {arquivo.situacao && (
                  <button className="secundario" onClick={() => onFicha(arquivo.id)}>
                    <Icone nome="etiqueta" /> Ficha…
                  </button>
                )}
              </div>
              {arquivo.situacao && SITUACOES[arquivo.situacao] && (
                <p className="situacao-detalhe">
                  <span className={`selo ${SITUACOES[arquivo.situacao].classe}`}>
                    {SITUACOES[arquivo.situacao].nome}
                  </span>
                  {arquivo.motivo && <span className="motivo"> {arquivo.motivo}</span>}
                </p>
              )}
              <table className="tabela-detalhe">
                <tbody>
                  {arquivo.ficha.map((v) => (
                    <tr key={v.detalhe + v.valor}>
                      <th>{rot?.detalhes[v.detalhe] ?? v.detalhe}</th>
                      <td>
                        <span className={`valor ${v.origem === "manual" ? "manual" : ""}`}>{v.valor}</span>
                        {v.detalhe === "tipo_arquivo" && rot?.tipos[v.valor] && (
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
        {foco && <Icone nome="pasta" className="icone" />}
        <span className="nav-caminho">
          {foco ?? "Escolha uma gaveta, uma pasta e um arquivo. Teclado: ↑ ↓ escolhem, → avança, ← volta, Enter abre."}
        </span>
        {arquivo && foco === arquivo.caminho && (
          <>
            <span className="nav-rodape-info">{tamanhoLegivel(arquivo.tamanho)}</span>
            {arquivo.na_nuvem ? (
              <span className="nav-rodape-info nuvem" title="O arquivo não está no computador: é baixado só se você pedir">
                <Icone nome="nuvem" tamanho={14} /> Só na nuvem
              </span>
            ) : (
              <span className="nav-rodape-info local-ok">
                <Icone nome="computador" tamanho={14} /> No computador
              </span>
            )}
          </>
        )}
        {foco && pasta && (
          <button className="discreto pequeno" onClick={() => invoke("abrir_pasta", { pasta }).catch((e) => onErro(String(e)))}>
            Abrir pasta no Explorador
          </button>
        )}
      </div>
    </section>
  );
}
