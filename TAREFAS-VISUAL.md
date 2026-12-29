# Tarefas: visual do K-Acervo conforme o projeto no Stitch

Referência: projeto **K-Acervo Modern UI Redesign** no Stitch, telas "Gerenciador Principal" e "Configurações e Preferências" (28/12/2026).
Já feito em 28/12/2026: troca de nomes na interface (Gabinete, Gaveta, Detalhe, Tipo de arquivo), paleta e fontes do Stitch em todas as telas (atualizadas para o tema azul do Windows 11 e a fonte Inter, conforme a nova versão do projeto no Stitch), decisões D1 e D2 e tarefas T3, T4, T5, T6, T7, T9 e T10 (marcadas com ✅).
Em 29/12/2026: decisões D3, D4 e D5 e tarefas T1, T2, T8, T13, T14, T15, T16 e T17. Pela escolha do dono, T11 e T12 não serão feitas e T18 fica para depois.

Legenda de tamanho: **P** = pequena (até 1 hora), **M** = média (meio dia), **G** = grande (1 dia ou mais).

## 1. Decisões do dono (antes das tarefas que dependem delas)

| # | Decisão | Opções | Bloqueia |
| --- | --- | --- | --- |
| D1 ✅ | No Clientes PJ, o detalhe **"Tipo do arquivo"** (RECEB, TRAB, APUR, GUIA, DECL, RECIBO) fica com nome quase igual ao novo termo **"Tipo de arquivo"** (DAS, ISS, PGDAS…). Na Busca aparecem lado a lado. | **Decidido:** o detalhe TIPO passa a se chamar **"Documento"** (GUIA, RECIBO…); os tipos de arquivo (DAS, DCTFWEB…) ficam como **"Tipos de arquivo"** | — |
| D2 ✅ | O detalhe **"Detalhe"** do Clientes PJ (parte `_DETALHE` do nome: conta, banco, colaborador) tem o mesmo nome do termo novo. | **Decidido:** passa a se chamar **"Anotações"**. O dono vai revisar depois a lista padrão de detalhes de cada esquema | — |
| D3 ✅ | **Arranjo das áreas.** Hoje são 4 colunas lado a lado. No Stitch são 3 colunas: gavetas, depois pastas em cima e arquivos embaixo na mesma coluna, e a pré-visualização maior. | **Decidido (29/12/2026):** manter as 4 colunas | — |
| D4 ✅ | **Trilho de telas à esquerda** (ícone e nome embaixo, como no Stitch) no lugar das abas do topo. | **Decidido (29/12/2026):** manter as abas no topo | — |
| D5 ✅ | **Tela de Configurações** própria (hoje o app não tem). Do Stitch, cabem na Fase 1: "Abrir a última gaveta escolhida", "Mostrar contadores" e "Densidade das listas". | **Decidido (29/12/2026):** deixar para depois | T18 |

## 2. Tarefas

### Navegar

| # | Tarefa | Como fica pronta | Tam. | Depende |
| --- | --- | --- | --- | --- |
| T1 ✅ | **Caminho ativo no topo**: "Gabinete › Gaveta › pasta", depois da marca e de uma barra "/", com cada trecho clicável | Clicar num trecho volta para ele; texto longo é cortado com "…" (só a gaveta encolhe; a pasta atual fica sempre inteira) | M | — |
| T2 ✅ | **Barra de gabinetes** acima das áreas: um botão por gabinete (pasta vigiada), com o escolhido marcado com ✓ | Escolher um gabinete mostra só as gavetas dele na 1ª área; a escolha fica guardada. Tem também "Todos" e só aparece com 2 gabinetes ou mais | M | — |
| T3 ✅ | **Escolhido no estilo do Stitch**: fundo `#ebf3fc`, texto azul-escuro e ícone azul, sem o fundo cheio | A área em que está o teclado continua visível (borda em destaque) | P | — |
| T4 ✅ | **Ícones**: pasta aberta na gaveta escolhida e pasta fechada nas outras; versão "cheia" do ícone no escolhido | Desenhos em `src/Icones.tsx`, sem fonte de ícones externa | P | — |
| T5 ✅ | **Cabeçalhos das áreas**: título e contagem por extenso ("31 gavetas", "17 pastas", "12 itens"); acima da árvore, "Gaveta ativa" e o nome da gaveta | Contagens corretas com filtro rápido ativo | P | — |
| T6 ✅ | **Arquivo em duas linhas**: nome e, embaixo, "248 KB · 2 págs · 15/12/2015" | Usa tamanho, páginas e data que o catálogo já tem; o selo de situação continua | M | — |
| T7 ✅ | **Filtro "Somente PDF"** ao lado do filtro rápido dos arquivos | Liga e desliga; o teclado continua funcionando | P | — |
| T8 ✅ | **Barra da pré-visualização**: girar a página (só na tela, o arquivo não muda), zoom com a porcentagem entre − e + ("100%"), "Página 1 / N" | PageUp e PageDown continuam funcionando; R também gira; 100% = página ajustada à largura | M | — |
| T9 ✅ | **Rodapé**: ícone, caminho completo em Source Code Pro, tamanho do arquivo e, à direita, "Só na nuvem" ou "No computador" | O app já sabe se o arquivo está só na nuvem | P | — |
| T10 ✅ | **Larguras ajustadas às fontes novas** (conferido de novo com a Inter) | Conferido em 1280 × 800 e em 900 × 600 | P | — |
| T11 ✖ | **Três colunas do Stitch** (não será feita: D3): pastas em cima e arquivos embaixo, com divisória horizontal ajustável | Teclado: → avança e ← volta, como hoje | G | D3 |
| T12 ✖ | **Trilho de telas** (não será feita: D4) à esquerda: Navegar, Busca e Pastas vigiadas (e Configurações, se D5 for "criar") | Ctrl + K continua abrindo a busca | M | D4 |

### Outras telas

| # | Tarefa | Como fica pronta | Tam. | Depende |
| --- | --- | --- | --- | --- |
| T13 ✅ | **Botões no padrão do Stitch** em todas as telas: principal azul cheio, secundário branco com borda, ícone e texto, anel de foco azul, cantos de 4px | Nenhum botão com o azul antigo | P | — |
| T14 ✅ | **Busca**: resultados em cartões, detalhes como etiquetas, filtros com contagem no estilo do Stitch; corrigir a rolagem que esconde o topo ao abrir a busca | Topo sempre visível; Enter, setas e Ctrl + Enter funcionando | M | — |
| T15 ✅ | **Ficha**: título em Inter 600, campos com fundo `#eef1f5` e borda, foco azul, "Salvar" e "Cancelar" no cabeçalho | Valores manuais continuam protegidos | M | — |
| T16 ✅ | **Pastas vigiadas**: em cartões, como as seções das Configurações do Stitch (título, descrição, ações à direita) | Mesmas ações de hoje | P | — |
| T17 ✅ | **Cadastro do esquema** no arranjo das Configurações do Stitch: categorias à esquerda (Detalhes, Tipos de arquivo, Abreviações) e formulário em cartões à direita, com "Salvar alterações" e "Desfazer" no cabeçalho | Prévia e confirmação antes de gravar, como hoje | M | — |
| T18 ⏸ | **Tela de Configurações** (para depois: D5) com as opções de D5 | As opções ficam guardadas no computador | M | D5 |

### Fechamento

| # | Tarefa | Como fica pronta | Tam. | Depende |
| --- | --- | --- | --- | --- |
| T19 ✅ | **Capturas de antes e depois** de cada etapa, com dados fictícios, e conferência no Windows com o instalador (fontes carregando sem internet) | Aprovação do dono | P | cada etapa |

## 3. O que fica de fora (e por quê)

| Item do Stitch | Motivo |
| --- | --- |
| Nome e logotipo "FileCenter" (1ª versão do Stitch) | É de outro produto. A versão atual do Stitch já usa "K-Acervo"; o app mantém a marca "K" |
| Digitalizar, perfis de scanner e OCR | Fases 2 e 4 |
| Entrada | Caixa de entrada é da Fase 2 |
| PDF e Imagem (editores), anotar | Fase 3; anotar altera o arquivo |
| Favoritos | Fase 3 |
| Notas, Portal, Nova Pasta, Importar, Imprimir | Não previstos na especificação; só com pedido do dono |
| Botões de nuvem (Google Drive, OneDrive, HD) e "Sincronização contínua" | A sincronização é feita pelo OneDrive e pelo Google Drive, não pelo app |
| Idioma da interface, "Bloquear edição simultânea", "Limpar cache local" | Não se aplicam ao K-Acervo de hoje |
