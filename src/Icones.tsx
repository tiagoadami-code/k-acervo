/** Ícones do K-Acervo: traço único (1,6 px), 16 × 16, na cor do texto ao redor. */

/** cheio: o desenho ganha um preenchimento suave (usado no item escolhido). */
type Props = { tamanho?: number; titulo?: string; className?: string; cheio?: boolean };

const TRACOS = {
  pasta: "M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4.5A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z",
  pastaAberta:
    "M2 11.5V4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4A1.5 1.5 0 0 1 13.5 6v1M2 11.5 3.6 7.6A1 1 0 0 1 4.5 7h9.3a.7.7 0 0 1 .65.95L13 11.9a1.5 1.5 0 0 1-1.4 1.1H3.5A1.5 1.5 0 0 1 2 11.5",
  documento: "M4 2h5l3 3v8.5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-11A.5.5 0 0 1 4 2zM9 2v3h3M6 8h4M6 10.5h4",
  arquivo: "M4 2h5l3 3v8.5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-11A.5.5 0 0 1 4 2zM9 2v3h3",
  imagem: "M2.5 3h11a.5.5 0 0 1 .5.5v9a.5.5 0 0 1-.5.5h-11a.5.5 0 0 1-.5-.5v-9a.5.5 0 0 1 .5-.5zM2 11l3.5-3.5 3 3 2-2L14 12M10.5 6.2a.7.7 0 1 0 0-.01",
  cadeado: "M4.5 7h7a.5.5 0 0 1 .5.5v5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-5a.5.5 0 0 1 .5-.5zM5.5 7V5a2.5 2.5 0 0 1 5 0v2",
  alerta: "M8 2.5 14 13H2zM8 6.5v3M8 11.3v.01",
  relogio: "M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2zM8 4.8V8l2.2 1.4",
  visao: "M2 3h12l-4.6 5.4V13l-2.8-1.4V8.4z",
  gabinete: "M8 2 14 5 8 8 2 5zM2 8l6 3 6-3M2 11l6 3 6-3",
  setaDireita: "M6 3.5 10.5 8 6 12.5",
  setaBaixo: "M3.5 6 8 10.5 12.5 6",
  lupa: "M7 2.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9zM10.3 10.3 13.5 13.5",
  abrir: "M9 2.5h4.5V7M13.5 2.5 7.5 8.5M12 9.5v3a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3",
  etiqueta: "M2.5 2.5h5l6 6-5 5-6-6zM5.2 5.2v.01",
  ir: "M3 8h9M8.5 4.5 12 8l-3.5 3.5",
  certo: "M3 8.5 6.3 11.5 13 4.5",
  mais: "M8 3.5v9M3.5 8h9",
  menos: "M3.5 8h9",
  largura: "M2 8h12M4.5 5.5 2 8l2.5 2.5M11.5 5.5 14 8l-2.5 2.5",
  nuvem: "M4.6 12.5h6.9a3 3 0 0 0 .3-5.98A4 4 0 0 0 4.1 7.2a2.65 2.65 0 0 0 .5 5.3z",
  computador: "M2.5 3.5h11v7h-11zM6 13.5h4M8 10.5v3",
  girar: "M12.8 8.5A4.8 4.8 0 1 1 11.4 4.6M12.6 2v3h-3",
  atualizar: "M13 8a5 5 0 1 1-1.46-3.54M13 2.5v3h-3",
  fechar: "M4.5 4.5l7 7M11.5 4.5l-7 7",
  ajustes: "M2.5 4.5h6.5M12 4.5h1.5M2.5 11.5h1.5M7 11.5h6.5M10.5 3v3M5.5 10v3",
  olho: "M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6.2a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6z",
  salvar: "M3 2.5h8l2.5 2.5v8a.5.5 0 0 1-.5.5H3a.5.5 0 0 1-.5-.5V3a.5.5 0 0 1 .5-.5zM5 2.5v3.5h5V2.5M5 13.5V9.5h6v4",
  desfazer: "M5.5 3.5 2.5 6.5l3 3M2.5 6.5h7a3.5 3.5 0 0 1 0 7H7",
} as const;

export type NomeIcone = keyof typeof TRACOS;

/** Contorno a preencher na versão "cheia" (só nos ícones de forma fechada). */
const PREENCHIMENTOS: Partial<Record<NomeIcone, string>> = {
  pasta: TRACOS.pasta,
  pastaAberta: "M2 11.5 3.6 7.6A1 1 0 0 1 4.5 7h9.3a.7.7 0 0 1 .65.95L13 11.9a1.5 1.5 0 0 1-1.4 1.1H3.5A1.5 1.5 0 0 1 2 11.5z",
  documento: "M4 2h5l3 3v8.5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-11A.5.5 0 0 1 4 2z",
  arquivo: "M4 2h5l3 3v8.5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-11A.5.5 0 0 1 4 2z",
  imagem: "M2.5 3h11a.5.5 0 0 1 .5.5v9a.5.5 0 0 1-.5.5h-11a.5.5 0 0 1-.5-.5v-9a.5.5 0 0 1 .5-.5z",
  cadeado: "M4.5 7h7a.5.5 0 0 1 .5.5v5a.5.5 0 0 1-.5.5h-7a.5.5 0 0 1-.5-.5v-5a.5.5 0 0 1 .5-.5z",
  visao: TRACOS.visao,
  gabinete: "M8 2 14 5 8 8 2 5z",
};

export function Icone({ nome, tamanho = 16, titulo, className, cheio }: Props & { nome: NomeIcone }) {
  const fundo = cheio ? PREENCHIMENTOS[nome] : undefined;
  return (
    <svg
      className={`icone-svg ${className ?? ""}`}
      width={tamanho}
      height={tamanho}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      strokeLinecap="round"
      strokeLinejoin="round"
      role={titulo ? "img" : undefined}
      aria-label={titulo}
      aria-hidden={titulo ? undefined : true}
    >
      {titulo && <title>{titulo}</title>}
      {fundo && <path d={fundo} fill="currentColor" fillOpacity={0.22} stroke="none" />}
      <path d={TRACOS[nome]} />
    </svg>
  );
}
