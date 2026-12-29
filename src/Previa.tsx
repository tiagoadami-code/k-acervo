import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icone } from "./Icones";

type InfoPrevia = {
  tipo: "pdf" | "imagem" | "nenhum";
  paginas: number;
  tamanhos: [number, number][];
  na_nuvem: boolean;
  erro: string | null;
};

/** Endereço interno da pré-visualização (no Windows, o Tauri usa http://<nome>.localhost). */
const BASE = /Windows/.test(navigator.userAgent) ? "http://kacervo.localhost" : "kacervo://localhost";
const ZOOMS = [0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 3];
const MARGEM = 12; // px de cada lado da página

type Props = {
  documentoId: number;
  /** Muda quando o arquivo muda (para não reaproveitar páginas antigas). */
  versaoArquivo: string;
  /** Página para abrir (vindo da busca). */
  pagina: number | null;
  /** Abre o documento no programa padrão do Windows. */
  onAbrir: () => void;
};

export default function Previa({ documentoId, versaoArquivo, pagina, onAbrir }: Props) {
  const [info, setInfo] = useState<InfoPrevia | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1); // 1 = ajustada à largura
  const [largura, setLargura] = useState(0);
  const [visiveis, setVisiveis] = useState<Set<number>>(new Set());
  const [atual, setAtual] = useState(1);
  // Giro só na tela, em graus (0, 90, 180, 270): o arquivo não é alterado.
  const [giro, setGiro] = useState(0);
  const rolagem = useRef<HTMLDivElement>(null);
  const paginasRef = useRef<(HTMLDivElement | null)[]>([]);
  const irPara = useRef<number | null>(null);

  function carregar(abrirDaNuvem: boolean) {
    setErro(null);
    return invoke<InfoPrevia>("info_previa", { documentoId, abrirDaNuvem })
      .then(setInfo)
      .catch((e) => setErro(String(e)));
  }

  // Novo documento: espera um instante (navegar com as setas não abre cada arquivo).
  useEffect(() => {
    setInfo(null);
    setVisiveis(new Set());
    paginasRef.current = [];
    setAtual(pagina ?? 1);
    setGiro(0);
    irPara.current = pagina;
    const t = setTimeout(() => carregar(false), 120);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [documentoId, versaoArquivo]);

  // Vindo de novo da busca, no mesmo documento, mas em outra página.
  useEffect(() => {
    if (pagina && info) {
      irPara.current = pagina;
      rolarAte(pagina);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pagina]);

  // Largura disponível (muda ao arrastar as divisórias).
  useLayoutEffect(() => {
    const el = rolagem.current;
    if (!el) return;
    const obs = new ResizeObserver(() => setLargura(el.clientWidth));
    obs.observe(el);
    setLargura(el.clientWidth);
    return () => obs.disconnect();
  }, [info]);

  // Só desenha as páginas perto da parte visível.
  useEffect(() => {
    const raiz = rolagem.current;
    if (!raiz || info?.tipo !== "pdf") return;
    const obs = new IntersectionObserver(
      (entradas) => {
        setVisiveis((v) => {
          const n = new Set(v);
          for (const e of entradas) {
            const i = Number((e.target as HTMLElement).dataset.pagina);
            if (e.isIntersecting) n.add(i);
          }
          return n;
        });
      },
      { root: raiz, rootMargin: "800px 0px" },
    );
    paginasRef.current.forEach((p) => p && obs.observe(p));
    return () => obs.disconnect();
  }, [info, largura, zoom, giro]);

  function rolarAte(n: number) {
    const el = paginasRef.current[n - 1];
    if (el && rolagem.current) {
      rolagem.current.scrollTop = el.offsetTop - MARGEM;
      setAtual(n);
    }
  }

  // Abre na página pedida assim que as páginas têm tamanho.
  useLayoutEffect(() => {
    if (info?.tipo === "pdf" && largura && irPara.current) {
      rolarAte(Math.min(irPara.current, info.paginas));
      irPara.current = null;
    }
  });

  function aoRolar() {
    const raiz = rolagem.current;
    if (!raiz) return;
    const meio = raiz.scrollTop + raiz.clientHeight / 3;
    let n = 1;
    paginasRef.current.forEach((p, i) => {
      if (p && p.offsetTop <= meio) n = i + 1;
    });
    setAtual(n);
  }

  function mudarZoom(passo: number) {
    const i = ZOOMS.indexOf(zoom);
    const novo = ZOOMS[Math.min(ZOOMS.length - 1, Math.max(0, (i < 0 ? 3 : i) + passo))];
    const manter = atual;
    setZoom(novo);
    irPara.current = manter;
  }

  function girar() {
    irPara.current = atual;
    setGiro((g) => (g + 90) % 360);
  }

  function teclas(e: React.KeyboardEvent) {
    if (!info) return;
    if (e.key.toLowerCase() === "r" && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      girar();
      return;
    }
    if (info.tipo !== "pdf") return;
    if (e.key === "PageDown" || (e.key === "ArrowRight" && e.ctrlKey)) {
      e.preventDefault();
      rolarAte(Math.min(info.paginas, atual + 1));
    } else if (e.key === "PageUp" || (e.key === "ArrowLeft" && e.ctrlKey)) {
      e.preventDefault();
      rolarAte(Math.max(1, atual - 1));
    } else if (e.key === "Home" && e.ctrlKey) {
      e.preventDefault();
      rolarAte(1);
    } else if (e.key === "End" && e.ctrlKey) {
      e.preventDefault();
      rolarAte(info.paginas);
    } else if (e.key === "+" || e.key === "=") {
      mudarZoom(1);
    } else if (e.key === "-") {
      mudarZoom(-1);
    }
  }

  if (erro) return <p className="vazio">{erro}</p>;
  if (!info) return <p className="vazio">Carregando…</p>;
  if (info.tipo === "nenhum") {
    return <p className="vazio">Este formato não tem pré-visualização. Use “Abrir” para ver no programa padrão.</p>;
  }
  if (info.erro) return <p className="vazio">{info.erro}</p>;
  if (info.na_nuvem && info.paginas === 0) {
    return (
      <div className="previa-aviso">
        <p>Este arquivo está só na nuvem (OneDrive/Google Drive). Para mostrá-lo, o Windows precisa baixá-lo.</p>
        <button className="secundario pequeno" onClick={() => carregar(true)}>
          Baixar e mostrar
        </button>
      </div>
    );
  }

  const larguraPagina = Math.max(100, Math.round((largura - 2 * MARGEM) * zoom));
  // Pede a imagem na resolução da tela, arredondada (reaproveita as já desenhadas ao arrastar).
  const pixels = Math.min(3000, Math.ceil((larguraPagina * (window.devicePixelRatio || 1)) / 200) * 200);
  const v = encodeURIComponent(versaoArquivo);
  // Arquivo só na nuvem: a pessoa já pediu "Baixar e mostrar" (senão o núcleo recusa).
  const nuvem = info.na_nuvem ? "&nuvem=1" : "";

  return (
    <div className="previa">
      <div className="previa-barra">
        {info.tipo === "pdf" && (
          <span className="previa-pagina">
            <span className="rotulo-estreito">Página </span>
            <input
              aria-label="Página"
              type="number"
              min={1}
              max={info.paginas}
              value={atual}
              onChange={(e) => {
                const n = Math.min(info.paginas, Math.max(1, Number(e.target.value) || 1));
                rolarAte(n);
              }}
            />
            <span className="previa-total">/ {info.paginas}</span>
          </span>
        )}
        <span className="previa-zoom">
          <button className="pequeno" onClick={onAbrir} title="Abrir no programa padrão" aria-label="Abrir">
            <Icone nome="abrir" tamanho={14} /> <span className="rotulo-estreito">Abrir</span>
          </button>
          <button
            className="secundario pequeno"
            onClick={girar}
            title="Girar a página (R). Só na tela: o arquivo não é alterado"
            aria-label="Girar a página"
          >
            <Icone nome="girar" tamanho={14} />
          </button>
          <span className="previa-separador" aria-hidden="true" />
          <button className="secundario pequeno" onClick={() => mudarZoom(-1)} title="Diminuir (−)" aria-label="Diminuir">
            <Icone nome="menos" tamanho={14} />
          </button>
          <button
            className="discreto pequeno previa-porcentagem"
            onClick={() => ((irPara.current = atual), setZoom(1))}
            title="100% = página ajustada à largura. Clique para voltar a 100%"
          >
            {Math.round(zoom * 100)}%
          </button>
          <button className="secundario pequeno" onClick={() => mudarZoom(1)} title="Aumentar (+)" aria-label="Aumentar">
            <Icone nome="mais" tamanho={14} />
          </button>
        </span>
      </div>
      <div className="previa-rolagem" ref={rolagem} onScroll={aoRolar} tabIndex={0} onKeyDown={teclas}>
        {info.tipo === "imagem" ? (
          <img
            className="previa-imagem"
            style={{
              width: zoom === 1 ? undefined : `${larguraPagina}px`,
              maxWidth: zoom === 1 ? "100%" : "none",
              transform: giro ? `rotate(${giro}deg)` : undefined,
            }}
            src={`${BASE}/arquivo?doc=${documentoId}&v=${v}${nuvem}`}
            alt=""
            onError={() => setErro("Não foi possível mostrar esta imagem.")}
          />
        ) : (
          info.tamanhos.map(([w0, h0], i) => {
            // Girada de lado (90° ou 270°): a folha troca largura por altura.
            const deLado = giro % 180 !== 0;
            const [w, h] = deLado ? [h0, w0] : [w0, h0];
            const altura = Math.round((larguraPagina * h) / w);
            return (
              <div
                key={i}
                ref={(el) => {
                  paginasRef.current[i] = el;
                }}
                data-pagina={i + 1}
                className="previa-folha"
                style={{ width: larguraPagina, height: altura }}
              >
                {largura > 0 && visiveis.has(i + 1) ? (
                  <img
                    className={giro ? "girada" : undefined}
                    style={
                      giro
                        ? {
                            width: deLado ? altura : larguraPagina,
                            height: deLado ? larguraPagina : altura,
                            transform: `translate(-50%, -50%) rotate(${giro}deg)`,
                          }
                        : undefined
                    }
                    src={`${BASE}/pagina?doc=${documentoId}&p=${i + 1}&w=${deLado ? Math.min(3000, Math.ceil((pixels * h) / w / 200) * 200) : pixels}&v=${v}${nuvem}`}
                    alt={`Página ${i + 1}`}
                    loading="lazy"
                    draggable={false}
                  />
                ) : (
                  <span className="previa-numero">{i + 1}</span>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
