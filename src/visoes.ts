/** Visões: buscas salvas (texto e filtros) que funcionam como pastas virtuais. */

export type Filtros = {
  texto: string;
  pasta: string | null;
  situacao: string | null;
  formato: string | null;
  leitura: string | null;
  facetas: Record<string, string[]>;
};

export type Visao = { id: number; nome: string; filtros: Filtros };
export type VisaoComTotal = Visao & { total: number };

export const FILTROS_VAZIOS: Filtros = {
  texto: "",
  pasta: null,
  situacao: null,
  formato: null,
  leitura: null,
  facetas: {},
};

export const SITUACOES: Record<string, { nome: string; classe: string }> = {
  no_padrao: { nome: "No padrão", classe: "ok" },
  fora_do_padrao: { nome: "Fora do padrão", classe: "falha" },
  fora_do_lugar: { nome: "Fora do lugar", classe: "alerta" },
  excecao: { nome: "Exceção", classe: "" },
  sem_esquema: { nome: "Sem esquema", classe: "" },
};

export const LEITURAS_CURTAS: Record<string, string> = {
  lido: "Texto lido",
  sem_texto: "Sem texto (imagem)",
  protegido: "Com senha",
  erro: "Erro de leitura",
  pendente: "Na fila para ler",
  nao_lido: "Formato não lido",
};

/** Os mesmos filtros, sem depender da ordem (para saber se a visão foi alterada). */
export function mesmosFiltros(a: Filtros, b: Filtros) {
  const chave = (f: Filtros) =>
    JSON.stringify([
      f.texto.trim(),
      f.pasta,
      f.situacao,
      f.formato,
      f.leitura,
      Object.keys(f.facetas)
        .sort()
        .map((k) => [k, [...f.facetas[k]].sort()]),
    ]);
  return chave(a) === chave(b);
}

/** Filtros completos (o catálogo pode devolver campos ausentes como null). */
export function completar(f: Partial<Filtros> | null | undefined): Filtros {
  return { ...FILTROS_VAZIOS, ...(f ?? {}), facetas: { ...(f?.facetas ?? {}) } };
}

/** Descrição curta, em partes: "texto: das", "Tipo de documento: DAS"... */
export function descrever(
  f: Filtros,
  rotuloFaceta: (f: string) => string,
  nomeAcervo: (pasta: string) => string,
): string[] {
  const partes: string[] = [];
  if (f.texto.trim()) partes.push(`Texto: “${f.texto.trim()}”`);
  if (f.pasta) partes.push(`Acervo: ${nomeAcervo(f.pasta)}`);
  if (f.situacao) partes.push(`Situação: ${SITUACOES[f.situacao]?.nome ?? f.situacao}`);
  if (f.formato) partes.push(`Formato: ${f.formato.toUpperCase()}`);
  if (f.leitura) partes.push(`Conteúdo: ${LEITURAS_CURTAS[f.leitura] ?? f.leitura}`);
  for (const [faceta, valores] of Object.entries(f.facetas)) {
    partes.push(`${rotuloFaceta(faceta)}: ${valores.join(" ou ")}`);
  }
  return partes;
}
