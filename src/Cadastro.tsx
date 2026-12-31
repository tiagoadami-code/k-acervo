import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Icone } from "./Icones";

type TipoDetalhe = "lista" | "hierarquica" | "data" | "periodo" | "texto" | "numero" | "cadastro";
type DetalheCadastro = {
  codigo: string;
  nome: string;
  tipo: TipoDetalhe;
  valores: string[];
  multipla: boolean;
  novos_valores: boolean;
  manter_ordem: boolean;
  descricao: string;
};
type DestinoCadastro = { pasta: string; condicao: string };
type TipoCadastro = {
  codigo: string;
  nome: string;
  descricao: string;
  destinos: DestinoCadastro[];
  data_que_vale: string;
  periodicidade: string;
  validade: string;
};
type Abreviacao = { sigla: string; significado: string };
type Cadastro = {
  gabinete: string;
  versao: string;
  detalhes: DetalheCadastro[];
  tipos: TipoCadastro[];
  abreviacoes: Abreviacao[];
  sugeridas: Abreviacao[];
  uso: Record<string, Record<string, number>>;
  copias_anteriores: number;
};

const TIPOS_DETALHE: { codigo: TipoDetalhe; nome: string }[] = [
  { codigo: "lista", nome: "Lista fechada" },
  { codigo: "hierarquica", nome: "Lista hierárquica" },
  { codigo: "cadastro", nome: "Cadastro" },
  { codigo: "data", nome: "Data" },
  { codigo: "periodo", nome: "Período (mês ou ano)" },
  { codigo: "texto", nome: "Texto" },
  { codigo: "numero", nome: "Número" },
];
const nomeTipoDetalhe = (t: TipoDetalhe) => TIPOS_DETALHE.find((x) => x.codigo === t)?.nome ?? t;
const temLista = (t: TipoDetalhe) => t === "lista" || t === "hierarquica" || t === "cadastro";

/** "Órgão emissor" → "orgao_emissor" (código usado no arquivo de esquema). */
function codigoDeDetalhe(nome: string): string {
  return nome
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .replace(/^(\d)/, "f_$1");
}

/** Código de tipo de arquivo: maiúsculas sem acento, números e "-". */
function codigoDeTipo(texto: string): string {
  return texto
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toUpperCase()
    .replace(/[^A-Z0-9-]+/g, "-");
}

const contar = (n: number) => (n === 1 ? "1 documento" : `${n} documentos`);

type Props = { pasta: string; onFechar: () => void; onSalvo: () => void };

/** Ordem alfabética sem diferenciar acentos e maiúsculas, com números em ordem numérica. */
function compararAlfabetica(a: string, b: string): number {
  return a.localeCompare(b, "pt-BR", { sensitivity: "base", numeric: true });
}

export default function TelaCadastro({ pasta, onFechar, onSalvo }: Props) {
  const [original, setOriginal] = useState<Cadastro | null>(null);
  const [detalhes, setDetalhes] = useState<DetalheCadastro[]>([]);
  const [tipos, setTipos] = useState<TipoCadastro[]>([]);
  const [abreviacoes, setAbreviacoes] = useState<Abreviacao[]>([]);
  const [novaAbrev, setNovaAbrev] = useState<Abreviacao>({ sigla: "", significado: "" });
  const [aba, setAba] = useState<"detalhes" | "tipos" | "abreviacoes">("detalhes");
  const [detalheSel, setDetalheSel] = useState<string | null>(null);
  const [novoValor, setNovoValor] = useState("");
  const [filtroTipos, setFiltroTipos] = useState("");
  const [novoTipo, setNovoTipo] = useState({ codigo: "", nome: "", pasta: "" });
  const [novoDetalhe, setNovoDetalhe] = useState<{ nome: string; tipo: TipoDetalhe } | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [mensagem, setMensagem] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);

  async function carregar() {
    try {
      const c = await invoke<Cadastro>("ler_cadastro", { pasta });
      setOriginal(c);
      setDetalhes(structuredClone(c.detalhes));
      setTipos(structuredClone(c.tipos));
      setAbreviacoes(structuredClone(c.abreviacoes ?? []));
      setDetalheSel((atual) =>
        atual && c.detalhes.some((f) => f.codigo === atual) ? atual : c.detalhes[0]?.codigo ?? null,
      );
    } catch (e) {
      setErro(String(e));
    }
  }

  useEffect(() => {
    carregar();
  }, [pasta]);

  const alterado = useMemo(
    () =>
      original !== null &&
      (JSON.stringify(detalhes) !== JSON.stringify(original.detalhes) ||
        JSON.stringify(tipos) !== JSON.stringify(original.tipos) ||
        JSON.stringify(abreviacoes) !== JSON.stringify(original.abreviacoes ?? [])),
    [detalhes, tipos, abreviacoes, original],
  );

  const uso = (detalhe: string, valor: string) => original?.uso[detalhe]?.[valor] ?? 0;
  const detalhe = detalhes.find((f) => f.codigo === detalheSel) ?? null;
  const detalheExiste = (codigo: string) => original?.detalhes.some((f) => f.codigo === codigo);
  const tipoExiste = (codigo: string) => original?.tipos.some((t) => t.codigo === codigo);
  const detalhesDeData = detalhes.filter((f) => f.tipo === "data" || f.tipo === "periodo");

  function mudarDetalhe(codigo: string, mudanca: Partial<DetalheCadastro>) {
    setDetalhes((lista) => lista.map((f) => (f.codigo === codigo ? { ...f, ...mudanca } : f)));
  }

  function mudarTipo(codigo: string, mudanca: Partial<TipoCadastro>) {
    setTipos((lista) => lista.map((t) => (t.codigo === codigo ? { ...t, ...mudanca } : t)));
  }

  function incluirValor() {
    if (!detalhe) return;
    const v = novoValor.trim();
    if (!v) return;
    const igual = (a: string) =>
      a.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase() ===
      v.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
    if (detalhe.valores.some(igual)) {
      setErro(`O valor "${v}" já está na lista.`);
      return;
    }
    setErro(null);
    mudarDetalhe(detalhe.codigo, { valores: [...detalhe.valores, v] });
    setNovoValor("");
  }

  async function excluirValor(indice: number) {
    if (!detalhe) return;
    const valor = detalhe.valores[indice];
    const n = uso(detalhe.codigo, valor);
    if (n > 0) {
      const ok = await ask(
        `O valor "${valor}" aparece na ficha de ${contar(n)}.\n\n` +
          "Excluí-lo da lista não altera nenhum arquivo, mas esses documentos podem passar a " +
          "aparecer como fora do padrão. Excluir mesmo assim?",
        { title: "K-Acervo", kind: "warning", okLabel: "Excluir valor", cancelLabel: "Cancelar" },
      );
      if (!ok) return;
    }
    mudarDetalhe(detalhe.codigo, { valores: detalhe.valores.filter((_, i) => i !== indice) });
  }

  /** Valores com a posição no arquivo, na ordem em que a ficha os mostra. */
  function ordemDosValores(f: DetalheCadastro): [string, number][] {
    const pares = f.valores.map((v, i) => [v, i] as [string, number]);
    // Valor recém-incluído (vazio) fica no fim, para ser digitado.
    return f.manter_ordem
      ? pares
      : pares.sort(([a], [b]) => (a === "" ? 1 : b === "" ? -1 : compararAlfabetica(a, b)));
  }

  function moverValor(indice: number, passo: number) {
    if (!detalhe) return;
    const destino = indice + passo;
    if (destino < 0 || destino >= detalhe.valores.length) return;
    const valores = [...detalhe.valores];
    [valores[indice], valores[destino]] = [valores[destino], valores[indice]];
    mudarDetalhe(detalhe.codigo, { valores });
  }

  function criarDetalhe() {
    if (!novoDetalhe) return;
    const nome = novoDetalhe.nome.trim();
    const codigo = codigoDeDetalhe(nome);
    if (!nome || !codigo) {
      setErro("Dê um nome ao detalhe novo.");
      return;
    }
    if (detalhes.some((f) => f.codigo === codigo) || ["gaveta", "tipo_arquivo", "referencia"].includes(codigo)) {
      setErro(`Já existe um detalhe com o código "${codigo}". Escolha outro nome.`);
      return;
    }
    setErro(null);
    setDetalhes((lista) => [
      ...lista,
      {
        codigo,
        nome,
        tipo: novoDetalhe.tipo,
        valores: [],
        multipla: false,
        novos_valores: false,
        manter_ordem: false,
        descricao: "",
      },
    ]);
    setDetalheSel(codigo);
    setNovoDetalhe(null);
  }

  async function excluirDetalhe(f: DetalheCadastro) {
    const n = Object.values(original?.uso[f.codigo] ?? {}).reduce((a, b) => a + b, 0);
    const ok = await ask(
      `Excluir o detalhe "${f.nome}" do esquema?` +
        (n ? `\n\nEle aparece na ficha de ${contar(n)}.` : "") +
        "\n\nNenhum arquivo é alterado. A exclusão só é gravada quando você clicar em Salvar.",
      { title: "K-Acervo", kind: "warning", okLabel: "Excluir detalhe", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    const resto = detalhes.filter((x) => x.codigo !== f.codigo);
    setDetalhes(resto);
    setDetalheSel(resto[0]?.codigo ?? null);
  }

  function incluirTipo() {
    const codigo = codigoDeTipo(novoTipo.codigo.trim());
    const nome = novoTipo.nome.trim();
    const pastaDestino = novoTipo.pasta.trim();
    if (!codigo || !nome || !pastaDestino) {
      setErro("Preencha código, nome e pasta de destino do tipo de arquivo novo.");
      return;
    }
    if (tipos.some((t) => t.codigo === codigo)) {
      setErro(`Já existe o tipo de arquivo ${codigo}.`);
      return;
    }
    setErro(null);
    setTipos((lista) => [
      ...lista,
      {
        codigo,
        nome,
        descricao: "",
        destinos: [{ pasta: pastaDestino, condicao: "" }],
        data_que_vale: "",
        periodicidade: "",
        validade: "",
      },
    ]);
    setNovoTipo({ codigo: "", nome: "", pasta: "" });
    setFiltroTipos("");
  }

  const mesmaSigla = (a: string, b: string) =>
    a.normalize("NFD").replace(/[\u0300-\u036f]/g, "").trim().toLowerCase() ===
    b.normalize("NFD").replace(/[\u0300-\u036f]/g, "").trim().toLowerCase();

  function incluirAbreviacao() {
    const sigla = novaAbrev.sigla.trim();
    const significado = novaAbrev.significado.trim();
    if (!sigla || !significado) return;
    if (abreviacoes.some((a) => mesmaSigla(a.sigla, sigla))) {
      setErro(`Já existe a abreviação ${sigla}.`);
      return;
    }
    setErro(null);
    setAbreviacoes((l) => [...l, { sigla, significado }]);
    setNovaAbrev({ sigla: "", significado: "" });
  }

  const sugeridasFaltando = (original?.sugeridas ?? []).filter(
    (s) => !abreviacoes.some((a) => mesmaSigla(a.sigla, s.sigla)),
  );

  async function excluirTipo(t: TipoCadastro) {
    const n = uso("tipo_arquivo", t.codigo);
    const ok = await ask(
      `Excluir o tipo de arquivo ${t.codigo} (${t.nome}) do esquema?` +
        (n ? `\n\nHá ${contar(n)} deste tipo no catálogo; eles passarão a aparecer como fora do padrão.` : "") +
        "\n\nNenhum arquivo é alterado. A exclusão só é gravada quando você clicar em Salvar.",
      { title: "K-Acervo", kind: "warning", okLabel: "Excluir tipo", cancelLabel: "Cancelar" },
    );
    if (ok) setTipos((lista) => lista.filter((x) => x.codigo !== t.codigo));
  }

  async function salvar() {
    if (!original) return;
    setErro(null);
    setMensagem(null);
    setOcupado(true);
    try {
      const cadastro = { detalhes, tipos, abreviacoes };
      const args = { pasta, versao: original.versao, cadastro };
      const previa = await invoke<string[]>("salvar_cadastro", { ...args, soPrevia: true });
      if (previa.length === 0) {
        setMensagem("Nada a salvar: o esquema já está assim.");
        return;
      }
      const lista = previa.slice(0, 15).map((m) => `• ${m}`).join("\n");
      const resto = previa.length > 15 ? `\n… e mais ${previa.length - 15}` : "";
      const ok = await ask(
        `Gravar ${previa.length === 1 ? "esta alteração" : `estas ${previa.length} alterações`} ` +
          `no arquivo de esquema?\n\n${lista}${resto}\n\n` +
          "Nenhum documento é movido ou renomeado: só as fichas são refeitas. " +
          "A versão anterior fica guardada para desfazer.",
        { title: "K-Acervo", kind: "info", okLabel: "Gravar", cancelLabel: "Cancelar" },
      );
      if (!ok) return;
      await invoke<string[]>("salvar_cadastro", { ...args, soPrevia: false });
      setMensagem("Esquema gravado. As fichas foram refeitas.");
      await carregar();
      onSalvo();
    } catch (e) {
      setErro(String(e));
    } finally {
      setOcupado(false);
    }
  }

  async function descartar() {
    const ok = await ask("Descartar as alterações que ainda não foram salvas?", {
      title: "K-Acervo",
      kind: "warning",
      okLabel: "Descartar",
      cancelLabel: "Continuar editando",
    });
    if (ok && original) {
      setDetalhes(structuredClone(original.detalhes));
      setTipos(structuredClone(original.tipos));
      setAbreviacoes(structuredClone(original.abreviacoes ?? []));
      setErro(null);
    }
  }

  async function desfazerGravacao() {
    const ok = await ask(
      "Voltar o esquema para como estava antes da última gravação feita nesta tela?\n\n" +
        "Nenhum documento é movido ou renomeado: só as fichas são refeitas.",
      { title: "K-Acervo", kind: "warning", okLabel: "Desfazer", cancelLabel: "Cancelar" },
    );
    if (!ok) return;
    setErro(null);
    try {
      await invoke("desfazer_cadastro", { pasta });
      setMensagem("Última gravação desfeita. As fichas foram refeitas.");
      await carregar();
      onSalvo();
    } catch (e) {
      setErro(String(e));
    }
  }

  async function fechar() {
    if (alterado) {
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

  const filtro = filtroTipos
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
  const tiposVisiveis = [...tipos].sort((a, b) => compararAlfabetica(a.codigo, b.codigo)).filter(
    (t) =>
      !filtro ||
      `${t.codigo} ${t.nome} ${t.destinos.map((d) => d.pasta).join(" ")}`
        .normalize("NFD")
        .replace(/[\u0300-\u036f]/g, "")
        .toLowerCase()
        .includes(filtro),
  );

  return (
    <div className="cadastro-fundo">
      <div className="cadastro">
        <header className="cadastro-topo">
          <div>
            <h2>Cadastro do esquema{original ? ` — ${original.gabinete}` : ""}</h2>
            <span className="caminho">{pasta}</span>
          </div>
          {/* Ações no cabeçalho, como nas Configurações do Stitch. Salvar mostra a prévia e pede confirmação. */}
          <div className="cadastro-topo-acoes">
            {original && original.copias_anteriores > 0 && !alterado && (
              <button className="secundario" onClick={desfazerGravacao} title="Volta o esquema para antes da última gravação">
                <Icone nome="desfazer" tamanho={14} /> Desfazer
              </button>
            )}
            {alterado && (
              <button className="secundario" onClick={descartar} title="Descartar as alterações que ainda não foram salvas">
                <Icone nome="desfazer" tamanho={14} /> Descartar alterações
              </button>
            )}
            <button className="secundario" onClick={fechar}>
              Fechar
            </button>
            <button onClick={salvar} disabled={!alterado || ocupado}>
              <Icone nome="salvar" tamanho={14} /> Salvar alterações…
            </button>
          </div>
        </header>

        <div className="cadastro-grade">
        <nav className="cadastro-categorias" aria-label="Partes do esquema">
          {(
            [
              ["detalhes", "etiqueta", "Detalhes", detalhes.length],
              ["tipos", "documento", "Tipos de arquivo", tipos.length],
              ["abreviacoes", "lupa", "Abreviações", abreviacoes.length],
            ] as const
          ).map(([codigo, icone, nome, qtd]) => (
            <button
              key={codigo}
              className={aba === codigo ? "ativa" : ""}
              aria-current={aba === codigo ? "page" : undefined}
              onClick={() => setAba(codigo)}
            >
              <Icone nome={icone} tamanho={15} cheio={aba === codigo} />
              <span className="nome">{nome}</span>
              <span className="qtd">{qtd}</span>
            </button>
          ))}
        </nav>

        <div className="cadastro-corpo">
          {!original && !erro && <p className="vazio">Lendo o esquema…</p>}

          {original && aba === "detalhes" && (
            <section className="secao-cartao">
            <div className="secao-cabeca">
              <h3>Detalhes</h3>
              <p className="dica">As dimensões de classificação dos documentos deste gabinete e os valores de cada lista.</p>
            </div>
            <div className="detalhes-grade">
              <aside className="detalhes-lista">
                <ul>
                  {detalhes.map((f) => (
                    <li
                      key={f.codigo}
                      className={f.codigo === detalheSel ? "selecionada" : ""}
                      onClick={() => setDetalheSel(f.codigo)}
                    >
                      <strong>{f.nome}</strong>
                      <small>
                        {nomeTipoDetalhe(f.tipo)}
                        {temLista(f.tipo) &&
                          ` · ${f.valores.length} ${f.valores.length === 1 ? "valor" : "valores"}`}
                        {!detalheExiste(f.codigo) && " · nova"}
                      </small>
                    </li>
                  ))}
                </ul>
                {novoDetalhe ? (
                  <div className="nova-detalhe">
                    <input
                      autoFocus
                      placeholder="Nome do detalhe"
                      value={novoDetalhe.nome}
                      onChange={(e) => setNovoDetalhe({ ...novoDetalhe, nome: e.target.value })}
                      onKeyDown={(e) => e.key === "Enter" && criarDetalhe()}
                    />
                    <select
                      value={novoDetalhe.tipo}
                      onChange={(e) =>
                        setNovoDetalhe({ ...novoDetalhe, tipo: e.target.value as TipoDetalhe })
                      }
                    >
                      {TIPOS_DETALHE.map((t) => (
                        <option key={t.codigo} value={t.codigo}>{t.nome}</option>
                      ))}
                    </select>
                    <div className="acoes">
                      <button onClick={criarDetalhe}>Incluir</button>
                      <button className="discreto" onClick={() => setNovoDetalhe(null)}>
                        Cancelar
                      </button>
                    </div>
                  </div>
                ) : (
                  <button
                    className="secundario"
                    onClick={() => setNovoDetalhe({ nome: "", tipo: "lista" })}
                  >
                    <Icone nome="mais" tamanho={13} /> Novo detalhe
                  </button>
                )}
              </aside>

              {detalhe && (
                <section className="detalhe-edicao">
                  <label>
                    Nome
                    <input
                      value={detalhe.nome}
                      onChange={(e) => mudarDetalhe(detalhe.codigo, { nome: e.target.value })}
                    />
                  </label>
                  <p className="dica">
                    Código no arquivo: <code>{detalhe.codigo}</code> · Tipo:{" "}
                    {nomeTipoDetalhe(detalhe.tipo)}
                  </p>
                  <label>
                    Descrição
                    <textarea
                      rows={2}
                      value={detalhe.descricao}
                      onChange={(e) => mudarDetalhe(detalhe.codigo, { descricao: e.target.value })}
                    />
                  </label>

                  {temLista(detalhe.tipo) ? (
                    <>
                      <div className="opcoes">
                        <label className="marcar">
                          <input
                            type="checkbox"
                            checked={detalhe.multipla}
                            onChange={(e) => mudarDetalhe(detalhe.codigo, { multipla: e.target.checked })}
                          />
                          Aceita vários valores no mesmo documento
                        </label>
                        <label className="marcar">
                          <input
                            type="checkbox"
                            checked={detalhe.novos_valores}
                            onChange={(e) =>
                              mudarDetalhe(detalhe.codigo, { novos_valores: e.target.checked })
                            }
                          />
                          Aceita valores fora da lista
                        </label>
                        <label className="marcar" title="Sem esta marca, as listas de escolha aparecem em ordem alfabética">
                          <input
                            type="checkbox"
                            checked={detalhe.manter_ordem}
                            onChange={(e) =>
                              mudarDetalhe(detalhe.codigo, { manter_ordem: e.target.checked })
                            }
                          />
                          Manter a ordem da lista (em vez da alfabética)
                        </label>
                      </div>
                      <h3>Valores ({detalhe.valores.length})</h3>
                      {detalhe.tipo === "hierarquica" && (
                        <p className="dica">
                          Use " &gt; " para os níveis. Ex.: Tributário &gt; Consumo &gt; IBS/CBS
                        </p>
                      )}
                      {detalhe.valores.length === 0 && (
                        <p className="vazio">Nenhum valor na lista ainda.</p>
                      )}
                      <ol className="valores">
                        {ordemDosValores(detalhe).map(([v, i]) => (
                          <li key={i}>
                            <input
                              value={v}
                              onChange={(e) => {
                                const valores = [...detalhe.valores];
                                valores[i] = e.target.value;
                                mudarDetalhe(detalhe.codigo, { valores });
                              }}
                            />
                            <span className="uso">
                              {uso(detalhe.codigo, v) ? contar(uso(detalhe.codigo, v)) : ""}
                            </span>
                            {detalhe.manter_ordem && (
                              <>
                                <button className="discreto" title="Subir" onClick={() => moverValor(i, -1)}>↑</button>
                                <button className="discreto" title="Descer" onClick={() => moverValor(i, 1)}>↓</button>
                              </>
                            )}
                            <button className="discreto" onClick={() => excluirValor(i)}>Excluir</button>
                          </li>
                        ))}
                      </ol>
                      <div className="incluir-valor">
                        <input
                          placeholder="Novo valor"
                          value={novoValor}
                          onChange={(e) => setNovoValor(e.target.value)}
                          onKeyDown={(e) => e.key === "Enter" && incluirValor()}
                        />
                        <button onClick={incluirValor}>Incluir valor</button>
                      </div>
                    </>
                  ) : (
                    <p className="dica">
                      Detalhe sem lista: o valor é livre, lido do nome do arquivo ou digitado na ficha.
                    </p>
                  )}

                  <div className="perigo">
                    <button className="discreto" onClick={() => excluirDetalhe(detalhe)}>
                      Excluir este detalhe…
                    </button>
                  </div>
                </section>
              )}
            </div>
            </section>
          )}

          {original && aba === "tipos" && (
            <div className="tipos">
              <section className="secao-cartao">
              <div className="secao-cabeca">
                <h3>Tipos de arquivo</h3>
                <p className="dica">Cada tipo tem a pasta de destino, a data que vale e a validade.</p>
              </div>
              <div className="titulo-linha">
                <input
                  className="filtro"
                  placeholder="Filtrar por código, nome ou pasta"
                  value={filtroTipos}
                  onChange={(e) => setFiltroTipos(e.target.value)}
                />
                <p className="dica">
                  Pastas relativas à gaveta. <code>{"{AAAA}"}</code> = pasta de ano,{" "}
                  <code>{"{AAAA-MM}"}</code> = pasta de mês, <code>{"{*}"}</code> = qualquer
                  pasta, <code>**</code> = qualquer quantidade de pastas. Num gabinete sem gavetas,{" "}
                  <code>{"{tema}"}</code> = pasta com o valor do detalhe (só a primeira) e{" "}
                  <code>{"[{especie}]"}</code> = subpasta usada só se já existir (só a última).
                </p>
              </div>
              <table className="tabela-tipos">
                <thead>
                  <tr>
                    <th>Código</th>
                    <th>Nome</th>
                    <th>Pasta de destino</th>
                    <th>Data que vale</th>
                    <th title="Anual: a data do nome é só o ano. Mensal: ano e mês.">Periodicidade</th>
                    <th>Validade</th>
                    <th>Documentos</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {tiposVisiveis.map((t) => (
                    <tr key={t.codigo}>
                      <td className="codigo">
                        {t.codigo}
                        {!tipoExiste(t.codigo) && <small> nova</small>}
                      </td>
                      <td>
                        <input
                          value={t.nome}
                          onChange={(e) => mudarTipo(t.codigo, { nome: e.target.value })}
                        />
                      </td>
                      <td>
                        {t.destinos.map((d, i) => (
                          <div key={i} className="destino">
                            <input
                              value={d.pasta}
                              onChange={(e) => {
                                const destinos = t.destinos.map((x, j) =>
                                  j === i ? { ...x, pasta: e.target.value } : x,
                                );
                                mudarTipo(t.codigo, { destinos });
                              }}
                            />
                            {t.destinos.length > 1 && (
                              <small>{d.condicao ? `quando ${d.condicao}` : "demais casos"}</small>
                            )}
                          </div>
                        ))}
                      </td>
                      <td>
                        <select
                          value={t.data_que_vale}
                          onChange={(e) => mudarTipo(t.codigo, { data_que_vale: e.target.value })}
                        >
                          <option value="">Padrão</option>
                          {detalhesDeData.map((f) => (
                            <option key={f.codigo} value={f.codigo}>{f.nome}</option>
                          ))}
                        </select>
                      </td>
                      <td>
                        <select
                          aria-label={`Periodicidade de ${t.codigo}`}
                          value={t.periodicidade}
                          onChange={(e) => mudarTipo(t.codigo, { periodicidade: e.target.value })}
                        >
                          <option value="">—</option>
                          <option value="mensal">Mensal</option>
                          <option value="anual">Anual</option>
                        </select>
                      </td>
                      <td>
                        <input
                          className="curto"
                          placeholder="em aberto"
                          value={t.validade}
                          onChange={(e) => mudarTipo(t.codigo, { validade: e.target.value })}
                        />
                      </td>
                      <td className="numero">{uso("tipo_arquivo", t.codigo) || ""}</td>
                      <td>
                        <button className="discreto" onClick={() => excluirTipo(t)}>Excluir</button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              </section>

              <section className="secao-cartao">
              <h3>Incluir tipo de arquivo</h3>
              <div className="novo-tipo">
                <input
                  placeholder="Código (ex.: ALVARA-BOMBEIROS)"
                  value={novoTipo.codigo}
                  onChange={(e) => setNovoTipo({ ...novoTipo, codigo: codigoDeTipo(e.target.value) })}
                />
                <input
                  placeholder="Nome"
                  value={novoTipo.nome}
                  onChange={(e) => setNovoTipo({ ...novoTipo, nome: e.target.value })}
                />
                <input
                  placeholder="Pasta de destino (ex.: 00_PERMANENTE\05_ALVARAS-LICENCAS)"
                  value={novoTipo.pasta}
                  onChange={(e) => setNovoTipo({ ...novoTipo, pasta: e.target.value })}
                  onKeyDown={(e) => e.key === "Enter" && incluirTipo()}
                />
                <button onClick={incluirTipo}>Incluir</button>
              </div>
              <p className="dica">
                O código entra no nome dos arquivos: use maiúsculas, números e "-" (sem "_").
              </p>
              </section>
            </div>
          )}

          {original && aba === "abreviacoes" && (
            <div className="abreviacoes">
              <section className="secao-cartao">
              <h3>Abreviações</h3>
              <p className="dica">
                Na busca, digitar um lado também procura o outro: “LC 214” acha “Lei Complementar 214” e
                vice-versa. Vale para todos os gabinetes. Acentos e maiúsculas não importam.
              </p>
              <table className="tabela-tipos tabela-abreviacoes">
                <thead>
                  <tr>
                    <th>Sigla</th>
                    <th>Significado</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {abreviacoes.map((a, i) => (
                    <tr key={i}>
                      <td>
                        <input
                          className="curto"
                          value={a.sigla}
                          onChange={(e) =>
                            setAbreviacoes((l) => l.map((x, j) => (j === i ? { ...x, sigla: e.target.value } : x)))
                          }
                        />
                      </td>
                      <td>
                        <input
                          value={a.significado}
                          onChange={(e) =>
                            setAbreviacoes((l) =>
                              l.map((x, j) => (j === i ? { ...x, significado: e.target.value } : x)),
                            )
                          }
                        />
                      </td>
                      <td>
                        <button
                          className="discreto"
                          onClick={() => setAbreviacoes((l) => l.filter((_, j) => j !== i))}
                        >
                          Excluir
                        </button>
                      </td>
                    </tr>
                  ))}
                  {abreviacoes.length === 0 && (
                    <tr>
                      <td colSpan={3} className="vazio">
                        Nenhuma abreviação neste gabinete.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
              </section>

              <section className="secao-cartao">
              <h3>Incluir abreviação</h3>
              <div className="novo-tipo">
                <input
                  placeholder="Sigla (ex.: DCTFWeb)"
                  value={novaAbrev.sigla}
                  onChange={(e) => setNovaAbrev({ ...novaAbrev, sigla: e.target.value })}
                />
                <input
                  placeholder="Significado (ex.: Declaração de Débitos e Créditos Tributários Federais)"
                  value={novaAbrev.significado}
                  onChange={(e) => setNovaAbrev({ ...novaAbrev, significado: e.target.value })}
                  onKeyDown={(e) => e.key === "Enter" && incluirAbreviacao()}
                />
                <button onClick={incluirAbreviacao}>Incluir</button>
              </div>
              {sugeridasFaltando.length > 0 && (
                <p className="dica">
                  <button
                    className="secundario pequeno"
                    onClick={() => setAbreviacoes((l) => [...l, ...sugeridasFaltando])}
                  >
                    Incluir as sugeridas ({sugeridasFaltando.length})
                  </button>{" "}
                  {sugeridasFaltando.map((s) => s.sigla).join(", ")}
                </p>
              )}
              </section>
            </div>
          )}
        </div>
        </div>

        <footer className="cadastro-rodape">
          <div className="mensagens">
            {erro && <pre className="erro">{erro}</pre>}
            {!erro && mensagem && <span className="ok-texto">{mensagem}</span>}
            {!erro && !mensagem && alterado && <span>Há alterações não salvas.</span>}
          </div>
        </footer>
      </div>
    </div>
  );
}
