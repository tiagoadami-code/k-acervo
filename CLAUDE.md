# K-Acervo — instruções do projeto para o Claude Code

Este arquivo é a especificação do K-Acervo e as regras de trabalho deste repositório. Leia-o inteiro antes de qualquer tarefa. Versão: 19/12/2026.

## Como trabalhar com o dono do projeto

- O dono do projeto é Tiago Adami, contador e consultor, **não é desenvolvedor**. Responda sempre em **português do Brasil**.
- Ao usar um termo técnico pela primeira vez, nomeie e explique em uma linha (ex.: "hash — a impressão digital do conteúdo do arquivo").
- Trabalhe em passos pequenos e verificáveis. Ao fim de cada passo, diga o que foi feito, como testar e o que vem depois.
- Prefira respostas com tabelas e estrutura visual quando o assunto for técnico.
- Antes de decisões difíceis de desfazer (estrutura do banco, formato dos esquemas, bibliotecas principais), apresente as opções e aguarde a escolha.
- Use **somente** o vocabulário do glossário abaixo, na interface, no código e nas mensagens.

## 1. Visão e objetivos

O K-Acervo é um aplicativo para Windows que cataloga, classifica, renomeia e encontra documentos guardados em pastas comuns do Windows, sincronizadas com OneDrive e Google Drive. Ele não substitui as pastas: trabalha por cima delas, como o FileCenter, e acrescenta catálogo, facetas, busca e painel.

**Objetivos:**

1. Achar qualquer documento em segundos, por nome, facetas ou conteúdo.
2. Classificar e renomear pelo conteúdo, com confirmação em um toque.
3. Mostrar cobertura e datas por acervo (quem tem, quem falta, o que venceu).
4. Servir a vários fins por configuração, sem programar: clientes, biblioteca, cursos, finanças pessoais.

**Princípios (obrigatórios):**

- Os arquivos continuam sendo arquivos comuns. Se o app deixar de existir, nada se perde.
- Busca vem antes de estrutura: a pasta física é endereço de armazenamento; a organização vive nas facetas.
- O app propõe, a pessoa confirma. **Nenhum arquivo é movido, renomeado ou apagado sem confirmação explícita.**
- Processamento local por padrão. IA só quando as regras não reconhecerem o documento, e só nos acervos em que estiver ligada.

## 2. Glossário (vocabulário fixo)

Na interface: nomes completos. No código e nas configurações: sem acento e em minúsculas (`gabinete`, `esquema`, `gaveta`, `pasta`, `documento`, `ficha`, `detalhe`, `tipo_arquivo`, `modelo_pastas`, `regra_nome`, `caixa_entrada`, `visao`, `vinculo`, `painel`, `catalogo`).

**Troca de nomes (interface em 28/12/2026; nomes internos em 29/12/2026, versão 0.18.0):** quatro termos mudaram, na interface, no código, no catálogo e nas chaves dos arquivos `k-acervo.esquema.toml`. No restante deste arquivo, os termos antigos valem como sinônimos dos novos.

| Na interface | Nome interno | Antes | Nome interno antigo |
| --- | --- | --- | --- |
| Gabinete | `gabinete` | Acervo | `acervo` |
| Gaveta | `gaveta` | Dossiê | `dossie` |
| Detalhe | `detalhe` | Faceta | `faceta` |
| Tipo de arquivo | `tipo_arquivo` | Tipo de documento | `tipo_documento` |

No esquema Clientes PJ, dois códigos de detalhe mudaram junto, porque colidiam com os nomes novos: `tipo_arquivo` (GUIA, RECIBO…) passou a `documento`, e `detalhe` (conta, banco, colaborador) passou a `anotacoes`. **Atenção:** `tipo_arquivo` significa coisas diferentes num esquema antigo e num atual.

Atenção ao gênero: "a gaveta" (antes "o dossiê") e "o detalhe" (antes "a faceta").

| Termo | Definição |
| --- | --- |
| Gabinete | Coleção de documentos de um mesmo domínio, com esquema próprio (ex.: Clientes PJ, Biblioteca, Cursos) |
| Esquema | Conjunto de regras do gabinete: detalhes, tipos de arquivo, modelo de pastas e regras de nome |
| Gaveta | Agrupamento de documentos de um mesmo sujeito (cliente, processo, projeto, curso). É opcional no gabinete. |
| Pasta | Divisão física de armazenamento, dentro do gabinete ou da gaveta |
| Documento | Arquivo catalogado (hash + caminho + ficha) |
| Ficha | Metadados do documento (os valores dos detalhes) |
| Detalhe | Dimensão de classificação (tipo, tema, situação, órgão etc.) |
| Tipo de arquivo | Modelo com detalhes obrigatórios, regras de reconhecimento, pasta de destino, regra de nome e validade |
| Modelo de pastas | Parte do esquema: a estrutura padrão criada automaticamente para cada nova gaveta |
| Regra de nome | Parte do esquema: o padrão que gera o nome do arquivo a partir da ficha |
| Caixa de entrada | Local onde chegam arquivos ainda não catalogados |
| Visão | Busca salva que funciona como pasta virtual |
| Vínculo | Relação entre documentos (revoga, regulamenta, anexa etc.) |
| Painel | Relatório consolidado de cobertura e situação por gabinete |
| Catálogo | Banco de dados (SQLite) que armazena a estrutura e os metadados |

## 3. Arquitetura técnica

```
Interface (Tauri: telas em tecnologia web)
  Navegação em 4 áreas · Busca (Ctrl + K) · Caixa de entrada · Painel
        ↕
Núcleo (Rust, roda no computador)
  Vigia de pastas · Leitura e OCR · Classificação (regras + IA opcional) · Indexação
        ↕                      ↑                       ↕
Catálogo (SQLite)     Esquemas dos acervos     Pastas do Windows
documentos, fichas,   facetas, tipos,          arquivos comuns,
índice, vínculos,     pastas, regras de nome   OneDrive e Google Drive
histórico
```

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Plataforma | Tauri (telas web + núcleo em Rust), alvo Windows 10/11 | Instalador pequeno, rápido para operações em arquivos |
| Catálogo | SQLite, um arquivo local | Banco sem servidor, rápido, fácil de copiar para backup |
| Identidade do documento | Hash do conteúdo (SHA-256) | Sobrevive a renomear, mover e sincronizar; detecta duplicados |
| Localização | Caminho atual, atualizado pelo vigia de pastas | Arquivo movido fora do app é reencontrado pelo hash |
| Nome do arquivo | Padronizado pela regra de nome do esquema | Legível no Explorador e no Drive; permite reconstruir o catálogo |
| Metadados dentro do arquivo | Opcional, só em PDFs **sem** assinatura digital | Gravar num PDF assinado invalida a assinatura |
| Busca de texto | Índice de texto completo no catálogo (ex.: SQLite FTS5), com OCR prévio | Resultado em milissegundos, com trecho e página |
| Esquemas | Um arquivo de configuração por acervo, em TOML (decidido em 19/12/2026) | Criar ou mudar um acervo sem programar |
| Código-fonte | Repositório no GitHub; compilação do instalador por GitHub Actions | Histórico de versões; o `.exe` sai pronto da nuvem |

**Não usar como identidade:** o ID interno do NTFS e os fluxos ocultos (ADS). A sincronização com OneDrive e Google Drive pode recriar os arquivos e apagá-los.

**Reconciliação pelo hash:**

- Arquivo sumiu de um caminho e apareceu outro com o mesmo hash → mesmo documento movido: atualizar o caminho e manter a ficha.
- Mesmo caminho, conteúdo diferente → documento editado: atualizar o hash e manter o vínculo.
- Mesmo hash em caminhos diferentes → duplicado: listar para a pessoa decidir.

## 4. Acervos e esquemas

O app é um motor genérico: o código não contém regras de contabilidade. Tudo o que é específico de um acervo vem do esquema dele.

### Acervos previstos

| Acervo | Dossiê | Facetas principais | Estrutura física | Fase |
| --- | --- | --- | --- | --- |
| Clientes PJ | Cliente (código + nome) | Tipo, espécie, grupo, natureza, competência, data, órgão | 00_PERMANENTE, 10_CONTABIL, 20_FISCAL, 30_DP_FOLHA, 40_BANCOS, 60_FISCO_CERTIDOES, 80_ATENDIMENTO | 1 |
| Biblioteca técnica | — | Tipo de material, tema, espécie normativa, órgão, número/ano, situação, fonte | Uma pasta por tema e, dentro dela, uma por tipo de material | 1 |
| Clientes PF / IRPF | Cliente | Ano-calendário, tipo, fonte pagadora | 1-IRPF\{ANO}\declaracao e documentos, 2-CARNE LEAO… | 3 |
| Cursos | Curso | Instituição, módulo/aula, ano | Uma pasta por curso | 3 |
| Modelos de trabalho | — | Formato, área, finalidade | Rasa | 3 |
| Pessoal – Financeiro | Titular | Instituição, conta/ativo, ano, tipo | Mesmo esquema de Clientes PF / IRPF | 3 |
| Pessoal – Geral | — | Tema | Livre | 3 |

### Tipos de faceta que o motor precisa suportar

| Tipo | Como funciona | Exemplo |
| --- | --- | --- |
| Lista fechada | Um valor de uma lista | Natureza: Permanente / Periódico |
| Lista hierárquica | Lista em árvore | Tema: Tributário > Consumo > IBS/CBS |
| Múltipla (etiquetas) | Vários valores ao mesmo tempo | Temas: Simples Nacional + Reforma Tributária |
| Data | Um dia | Data de emissão, data de publicação |
| Período | Mês ou ano de referência | Competência 12/2026 |
| Texto / número | Livre | Número da norma: 214 |
| Vínculo com cadastro | Aponta para um registro | Cliente 0002; Órgão RFB |
| Vínculo entre documentos | Liga um documento a outro | IN regulamenta LC; recibo da DCTFWeb |

### Esquema Clientes PJ

A fonte oficial é a **Norma interna — Estrutura de pastas e nomes de arquivos dos clientes** (T. Adami, v1.9, 10/12/2026), mantida pelo dono em `##00_MODELOS`. O esquema `src-tauri/esquemas/clientes_pj.toml` a reproduz; quando a norma mudar, o esquema muda junto. Em caso de conflito com versões antigas desta especificação, vale a norma.

Resumo da norma:

- Pasta raiz do acervo: `PESSOA JURIDICA`. Dossiês `CODIGO - NOME CURTO` (código do Calima, 4 dígitos). Dossiês especiais começam com `##` (`##00_MODELOS`, `##01_ENTRADA_GERAL`, `##02_RESTRITO`, `##99_INATIVOS`) e ficam fora do painel. Pastas sem código (clientes fora da contabilidade) não seguem a árvore.
- Árvore do dossiê: `00_PERMANENTE\01_CADASTRO…05_ALVARAS-LICENCAS`, `10_CONTABIL\AAAA`, `20_FISCAL\AAAA\AAAA-MM`, `30_DP_FOLHA\AAAA\AAAA-MM` e `Colaboradores\NOME - CPF final`, `40_BANCOS\BANCO - CONTA\AAAA`, `60_FISCO_CERTIDOES`, `80_ATENDIMENTO`, `_LEGADO` (intocado).
- Regra de nome: `AAAA-MM_CODIGO_DOCUMENTO_TIPO[_DETALHE][_vN].ext` (anuais: `AAAA_CODIGO_…`). Ex.: `2026-11_0123_DAS_GUIA.pdf`, `2026_0123_ECD_RECIBO.pdf`. Certificado A1: `0123_CERTIFICADO-A1_VAL-AAAA-MM.pfx`.
- DOCUMENTO (o **tipo de documento** do K-Acervo) é uma lista fechada, e cada código tem um destino. Os parcelamentos dependem do TIPO: GUIA vai para 20_FISCAL; os demais, para 60_FISCO_CERTIDOES.
- TIPO (detalhe **Documento**, código `documento`; antes "Tipo do arquivo"): RECEB, TRAB, APUR, GUIA, DECL, RECIBO. A parte `_DETALHE` do nome é o detalhe **Anotações** (código `anotacoes`).
- Exceções à regra de nome: `_LEGADO`, XML de nota fiscal (subpastas `NFE`, `NFSE-EMITIDA`, `NFSE-TOMADA`), dossiês `##`.

### Esquema Biblioteca técnica

| Faceta | Tipo | Valores |
| --- | --- | --- |
| Tipo de material (define a pasta dentro do tema) | Lista fechada | Norma, Ebook/Livro, Manual/Guia, Cartilha, Estudo/Artigo, Apresentação, Notícia, Curso/Evento, Outros |
| Tema (define a pasta do primeiro nível) | Hierárquica, múltipla | Sem lista inicial: os temas são criados conforme o uso |
| Espécie normativa | Lista fechada | EC, LC, Lei, Decreto, IN, Portaria, Resolução, Ato Conjunto, Nota Técnica, Solução de Consulta, PL |
| Órgão | Cadastro | RFB, CGIBS, CGSN, CFC, CRC, JUCESP, Prefeitura de Jundiaí |
| Número / ano | Texto / número | 214 / 2025 |
| Situação | Lista fechada | Vigente, alterada, revogada, projeto |
| Relações | Vínculo entre documentos | Regulamenta, altera, revoga |
| Fonte / autor | Cadastro | Nibo, SEBRAE, Calima, CFC |
| Data | Data | Publicação |

Regra de nome: `ESPECIE[-ORGAO]-NUMERO-ANO - Assunto.pdf` para normas (ex.: `LC-214-2025 - Reforma Tributaria do Consumo.pdf`); `FONTE - Título.pdf` para os demais materiais.

## 5. Funcionalidades

### Busca (função principal)

Caixa única (Ctrl + K) que procura em todos os acervos, com filtros por faceta e contagem ao lado de cada valor.

| Camada | O que encontra | Exemplo | Fase |
| --- | --- | --- | --- |
| Nome e facetas | Pelo nome do arquivo e pela ficha | "lc 214" | 1 |
| Conteúdo | Pelo texto do documento, com trecho e página | "split payment" acha a p. 87 da LC 214 | 1 |
| Filtros com contagem | Afunila por faceta | Só normas vigentes da RFB | 1 |
| Visões | Buscas salvas como pastas virtuais | "IBS/CBS – vigentes" | 1 |
| Recentes, favoritos, relacionados | Uso recente e documentos vinculados | Abrir a LC 214 mostra as INs que a regulamentam | 3 |
| Por significado | Acha pela ideia, sem a palavra exata | "recolhimento automático no pagamento" | 4 |

Tolerância: ignora acentos e maiúsculas, aceita abreviações cadastradas (IN, LC, CND) e erros leves de digitação.

### Caixa de entrada e renomeação pelo conteúdo (Fase 2)

Para cada arquivo novo na caixa de entrada:

1. Ler o texto do PDF (OCR se for imagem).
2. Classificar o tipo de documento pelas regras de reconhecimento do esquema.
3. Identificar o dossiê (ex.: o CNPJ no texto aponta o cliente 0002).
4. Extrair a data que vale para aquele tipo (emissão ou competência).
5. Propor nome e pasta de destino, com nível de confiança.
6. Aguardar confirmação (Enter) ou correção; só então mover, renomear e registrar no catálogo.

Toda operação de mover ou renomear fica registrada no histórico, com opção de desfazer. Arquivos existentes fora do padrão de nome aparecem num relatório próprio e passam pelo mesmo fluxo.

### Painel (Fase 2)

- **Cobertura:** para cada dossiê, se cada tipo de documento obrigatório está em dia, desatualizado ou faltando.
- **Datas:** a data de cada documento, com destaque para os vencidos.

O que é obrigatório e a validade de cada tipo vêm do esquema. Clicar numa célula abre a pasta do dossiê; numa célula "faltando", abre a caixa de entrada.

### Navegação (Fase 1)

Quatro áreas, como o Manage do FileCenter: dossiês, pastas em árvore, arquivos e pré-visualização grande de PDF e imagem, com divisórias ajustáveis, filtro rápido acima das listas, caminho completo no rodapé e navegação completa por teclado.

## 6. Fases de entrega

Cada fase só começa quando a anterior está em uso real. **Comece pela Fase 1 e não implemente nada das fases seguintes sem pedido explícito.**

| Fase | Entrega | Critério de pronto |
| --- | --- | --- |
| 1 – Catálogo e busca | Varredura e hash; vigia de pastas; esquemas Clientes PJ e Biblioteca; busca por nome, facetas e conteúdo; filtros e visões; navegação em 4 áreas | Acho qualquer documento rápido |
| 2 – Entrada e painel | Classificação por regras; OCR; renomear e mover com confirmação e desfazer; painel de cobertura e de datas; duplicados | Renomeio sem digitar |
| 3 – Mais acervos e PDF | Clientes PF / IRPF, Cursos, Modelos, Pessoal – Financeiro; pastas por ano; vínculos entre documentos; juntar, dividir e comprimir PDF; tela dividida | K-Base migrado |
| 4 – Expansão | IA quando a regra falha; busca por significado; integração com o KontaGED; exportação CSV; scanner e folhas separadoras | Conforme a demanda |

**Convivência com o FileCenter:** durante a transição, os dois rodam em paralelo nas mesmas pastas. Arquivos `!fcinfo.ini` do FileCenter devem ser ignorados pelo catálogo e nunca alterados.

## 7. Regras de segurança do código

- Nunca apagar arquivos do usuário. Exclusão, se um dia existir, vai para a Lixeira do Windows e exige confirmação.
- Nunca mover ou renomear sem confirmação na interface. Toda operação fica no histórico, com desfazer.
- Nunca gravar metadados dentro de PDFs com assinatura digital.
- Nunca enviar conteúdo de documentos para serviços externos sem que a IA esteja ligada no acervo.
- Desenvolver e testar com uma **pasta de teste** com cópias, nunca direto nas pastas reais do OneDrive ou do Google Drive, até o dono autorizar.
- Tratar caminhos longos, acentos e caracteres especiais do Windows (ex.: `Ç`, `º`, `–`) sem quebrar.

## 8. Decisões tomadas

### 18/12/2026

| Tema | Decisão |
| --- | --- |
| Nome do aplicativo | K-Acervo (no código e no repositório: `k-acervo`) |
| Pasta Google Drive dentro do OneDrive | Configuração confirmada como correta; sem ajuste |
| Convivência com o FileCenter | Os dois em paralelo nas mesmas pastas durante a transição |
| Lista inicial de temas da Biblioteca | Não será montada; os temas surgem conforme o uso |

### 19/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Local do arquivo de esquema | Na pasta raiz do acervo: `k-acervo.esquema.toml` (o catálogo e o vigia o ignoram como documento) | As regras viajam com os arquivos e sincronizam pelo OneDrive/Drive |
| Esquema Clientes PJ | Segue a Norma interna de pastas e nomes v1.9 | É o padrão em uso no escritório |
| Facetas "espécie" e "grupo" de Clientes PJ | Valores definidos pelo dono numa tela de cadastro (Passo 4b) | O dono prefere definir pelo app |
| Biblioteca: faceta "Título / assunto" | Incluída | Necessária para a regra de nome |
| Ficha na Fase 1 | Preenchida automaticamente pelo caminho e pelo nome (regra de nome lida ao contrário), mais edição manual; valores manuais nunca são sobrescritos. Um valor manual toma o lugar dos automáticos da mesma faceta e fica só no catálogo (o arquivo não é alterado) | Sem classificação pelo conteúdo antes da Fase 2 |
| Tela de cadastro do esquema (Passo 4b) | Edita facetas, valores e tipos de documento e grava no próprio `k-acervo.esquema.toml`, mantendo comentários e formato (biblioteca `toml_edit`); mostra a prévia e pede confirmação; guarda a versão anterior em `%APPDATA%\br.com.tadami.kacervo\esquemas_anteriores` para desfazer | O dono define espécie, grupo e demais valores sem editar o arquivo à mão |
| Formato dos esquemas | TOML, um arquivo por acervo | Legível, editável à mão e aceita comentários |
| Tecnologia das telas | React + TypeScript (com Vite) | Ecossistema amplo: listas longas, divisórias, pré-visualização de PDF |
| Acesso ao catálogo | `rusqlite` (SQLite embutido, com FTS5) | Simples, sem servidor, busca de texto completo pronta |
| Leitura e renderização de PDF | PDFium (via `pdfium-render`) | Robusto com PDFs reais; também gera a pré-visualização. Exige distribuir a `.dll` do PDFium junto com o instalador |
| Instalador | NSIS, instalação por usuário (sem administrador), em português | Instala sem pedir senha de administrador |

### 20/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Busca no conteúdo (Passo 6) | O texto é lido em segundo plano, página por página, e guardado no catálogo pelo hash (`conteudo`, `conteudo_texto`). Lê PDF (PDFium 8179, `pdfium.dll` baixada na compilação e instalada junto) e TXT, XML e CSV. PDFs só com imagem ficam marcados "sem texto" até o OCR da Fase 2 | Cópias e arquivos movidos não são lidos de novo; o arquivo nunca é alterado |
| Ordem dos resultados | Primeiro os achados pelo nome ou pela ficha; depois os achados só no texto, com trecho e página. No texto, todas as palavras precisam estar na mesma página; a consulta ao texto começa com 3 letras | Resultados mais precisos e busca rápida enquanto se digita |
| CNPJ e CPF na busca | Digitado formatado ("60.206.015/0001-40") ou só com dígitos, o número é procurado dos dois jeitos | Nos PDFs ele aparece formatado; nos XML, só com dígitos |
| Atualização automática | Plugin `updater` do Tauri. A cada versão nova no ramo principal, o GitHub Actions cria uma Release com o instalador assinado e o `latest.json`; o app procura ao abrir e a cada 6 horas e só atualiza quando a pessoa clica em "Atualizar agora". A chave de assinatura fica no segredo `TAURI_SIGNING_PRIVATE_KEY` do repositório (público desde 20/12/2026) | O dono não precisa baixar e instalar cada versão à mão |
| Navegação em 4 áreas (Passo 7, parte 1) | Aba "Navegar" como tela principal: dossiês (agrupados em dossiês, especiais `##` e outras pastas), pastas em árvore lidas do disco (aparecem também as vazias do modelo), arquivos direto na pasta e detalhes (ficha, situação, conteúdo). Larguras das divisórias guardadas no próprio computador. "Ir para" na busca abre o documento na navegação. A pré-visualização fica para a parte 2 | Uso diário parecido com o Manage do FileCenter |
| Pré-visualização (Passo 7, parte 2) | A 4ª área da navegação tem as abas "Pré-visualização" e "Detalhes". As páginas do PDF são desenhadas pelo próprio PDFium (o mesmo da leitura do conteúdo) como imagem, só as que estão perto da parte visível, e entregues por um endereço interno do app (`kacervo://`) que só serve documentos do catálogo. Imagens (JPG, PNG, GIF, WEBP, BMP, SVG) aparecem como estão. Zoom, "página X de N" e PageUp/PageDown. "Ir para" na busca abre na página achada. Arquivo só na nuvem não é baixado sem a pessoa pedir | Ver o documento sem abrir outro programa; nada sai do computador e o arquivo nunca é alterado |
| Visões (Passo 8) | Guardadas no catálogo (tabela `visao`: nome e os filtros da busca em JSON), valem para todos os acervos e não sincronizam entre computadores. Na busca: "Salvar como visão", "Atualizar visão" e as visões como atalhos. Na navegação: grupo "Visões" no alto da 1ª área; ao escolher uma, a 2ª área mostra os filtros e "Editar na busca", "Renomear" e "Excluir" (com confirmação; só a busca salva é excluída), e a 3ª lista até 1000 documentos, de qualquer pasta, com "Ir para a pasta" | Escolha do dono: mais simples e serve a todos os acervos; a busca é refeita ao abrir, então a visão está sempre em dia |
| Tolerância da busca (Passo 9) | Abreviações na seção `[abreviacoes]` do esquema de cada acervo (sigla = significado), editáveis na aba "Abreviações" do Cadastro do esquema, com a lista sugerida nos modelos (LC, IN, EC, PL, NT, SC, RFB, CGSN, CND, CPEN, IBS/CBS); a busca junta as de todos os acervos e procura os dois lados. Erros de digitação: uma palavra de 4 letras ou mais que não existe em nenhum índice é procurada também pelas até 5 parecidas que existem (1 letra de diferença; 2 a partir de 8 letras; letras invertidas contam 1), entre as que começam pela 1ª ou 2ª letra digitada. A busca mostra "Também procurado: …" | Escolha do dono: as abreviações viajam com as pastas; palavras que existem nunca são trocadas |
| Ordem das listas de escolha | Em ordem alfabética (sem diferenciar acentos e maiúsculas; números em ordem numérica): valores das facetas e tipos de documento na ficha, tipos no Cadastro do esquema e modelos de esquema. Exceção por faceta: `manter_ordem = true` no esquema (marca "Manter a ordem da lista" no Cadastro), que usa a ordem do arquivo | Pedido do dono: achar a opção mais rápido |

### 28/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Visual da interface (começando pela Navegar) | Fundo cinza suave, azul-petróleo como destaque, Segoe UI, ícones próprios de traço único (`src/Icones.tsx`, sem emojis). Cores e medidas como variáveis no início de `App.css` (`--fundo`, `--destaque` etc.). Topo branco e baixo, com a busca no centro e Ctrl + K visível. Na Navegar: listas compactas, o escolhido com fundo azul-petróleo claro e barra à esquerda (cheio na área em que está o teclado), a área ativa com borda em destaque, a pré-visualização ocupando o resto da largura e "No padrão" como ✓ verde (as outras situações por extenso). Validado em 1280 × 800 e na janela mínima de 900 × 600 | Aprovado pelo dono a partir de capturas de antes e depois; a mesma direção vale para a Busca, a Ficha e as Pastas vigiadas nas próximas etapas |
| Paleta e fontes do projeto no Stitch ("K-Acervo Modern UI Redesign") | Substituem o azul-petróleo e a Segoe UI da linha acima. **Atualizado em 28/12/2026** para o design system "K-Acervo Workspace" (tema Windows 11 / Fluent), que trocou o vinho, a Plus Jakarta Sans e a Source Serif 4 da 1ª versão: azul `#005FB8` como destaque (passar o mouse `#004E98`), fundo `#F3F5F8`, bordas `#E0E4EA`, texto `#181C24`, escolhido com fundo `#EBF3FC`, texto `#00458A` e ícone azul "cheio" e, na área em que está o teclado, contorno azul (sem a barra à esquerda); filtro ligado em pílula azul cheia com texto branco; cantos de 4px em botões, campos e linhas e de 8px nas áreas e cartões, com sombra leve; Inter em todo o texto e nos títulos (sem serifa) e Source Code Pro em caminhos e códigos. As fontes vão dentro do app (pacotes `@fontsource`, licença OFL), sem busca na internet. O restante do layout do Stitch vira tarefas em `TAREFAS-VISUAL.md`; o nome e o logotipo "FileCenter" e as funções de fases futuras não são copiados | Escolha do dono: seguir o design feito no Stitch |
| Troca de nomes na interface | Acervo → Gabinete, Dossiê → Gaveta, Faceta → Detalhe, Tipo de documento → Tipo de arquivo (ver o Glossário). Nomes internos, catálogo e chaves dos esquemas não mudam | Pedido do dono, alinhado ao vocabulário do projeto no Stitch |

### 29/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Arranjo da interface diante do Stitch | A Navegar continua com 4 colunas (não as 3 do Stitch), as telas continuam em abas no topo (sem o trilho à esquerda) e a tela de Configurações fica para depois | Escolha do dono (D3, D4 e D5 em `TAREFAS-VISUAL.md`) |
| Caminho ativo e barra de gabinetes (Navegar) | No topo, depois das abas: "/ Gabinete › Gaveta › pastas", cada trecho clicável; só a gaveta encolhe com "…" e a pasta atual fica sempre inteira. Acima das áreas, a barra "Gabinetes:" com "Todos" e um botão por pasta vigiada (só com 2 ou mais); a escolha fica guardada no computador | Tarefas T1 e T2 do visual do Stitch |
| Girar e zoom na pré-visualização | Girar (botão ou tecla R) só muda a tela, nunca o arquivo, e volta ao normal ao trocar de documento. O zoom mostra a porcentagem; 100% = página ajustada à largura | Tarefa T8; regra de não alterar arquivos |
| Fase 1 concluída | Versão 0.17.0 conferida pelo dono no Windows; lista de detalhes de cada esquema revisada; **uso nas pastas reais autorizado** pelo dono. Os testes do código continuam só em pastas de teste | Critério de pronto da Fase 1 |
| Nomes internos | Trocados na versão 0.18.0 (ver o Glossário). O catálogo é migrado ao abrir, com uma cópia antes (`catalogo.antes-da-migracao-7.db`, na pasta de dados do app). Esquemas com os nomes antigos continuam aceitos (`src-tauri/src/nomes_antigos.rs`); o arquivo só é regravado quando a pessoa salva o Cadastro do esquema. Versões anteriores à 0.18.0 não leem um esquema já regravado: atualizar todos os computadores antes | Escolha do dono, antes do uso real |

### 30/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Parar a varredura (versão 0.19.0) | Botão "Parar varredura" na tela Pastas vigiadas; vale também para a varredura automática ao abrir o app e para as que esperam a vez. O que já foi lido fica no catálogo e nada é marcado como ausente; "Varrer de novo" continua sem reler esses arquivos. As atualizações curtas do vigia (só algumas subpastas) não param. No código, toda função chamada pela tela que usa o catálogo é `command(async)`, para a janela não travar enquanto a varredura o ocupa | Pastas grandes demoram, e a pessoa precisa poder interromper sem perder o que já foi feito |
| Início da Fase 2 | Autorizado pelo dono, com a Fase 1 em uso nas pastas reais. Ordem: 10 histórico e desfazer; 11 caixa de entrada; 12 reconhecimento pelo conteúdo; 13 OCR; 14 fora do padrão e duplicados; 15 painel | Passos pequenos, um por versão |
| Renomear e mover (Passo 10, versão 0.20.0) | Botão na ficha: o nome e a pasta vêm da ficha salva, com antes e depois e confirmação. Nunca substitui um arquivo (no Windows, `MoveFileExW` sem a opção de substituir). `_LEGADO`, XML de nota e gavetas `##` são recusados. Pasta livre do esquema (`{*}`, ex.: banco): a pessoa escolhe entre as que existem. As pastas criadas ficam ao desfazer | Base de toda a Fase 2 |
| Histórico das operações | No catálogo (tabela `operacao`), só no computador que fez a operação. É anotado antes de mexer no arquivo; uma operação interrompida é acertada ao abrir o app | Escolha do dono: mais simples e sem conflito de sincronização |
| Caixa de entrada de Clientes PJ | `##01_ENTRADA_GERAL`; o local fica escrito no esquema de cada gabinete | A norma interna já prevê a pasta |
| Caixa de entrada (Passo 11, versão 0.21.0) | Aba própria: arquivos à esquerda, campos no meio, pré-visualização à direita. A pessoa escolhe gaveta, tipo e só os detalhes que formam o nome; Enter confirma, salva a ficha, renomeia, move e passa ao próximo. Um nome que já segue a regra preenche os campos; cópia de documento já catalogado é avisada. No esquema: `[caixa_entrada]` com `pasta`; num esquema sem ela, a tela propõe e grava com confirmação. Versões anteriores à 0.21.0 não leem esse esquema: atualizar todos os computadores antes | O reconhecimento pelo conteúdo (Passo 12) vai preencher esta mesma tela |
| Pastas da Biblioteca: tema + tipo (versão 0.23.0) | O primeiro nível são os temas (detalhe Tema) e, em cada tema, há uma pasta de nome geral por tipo, igual para todos: `Legislação`, `Ebooks`, `Guias`, `Cartilhas`, `Estudos`, `Apresentações`, `Notícias`, `Cursos e Eventos` (tipo novo CURSO) e `Outros` (tipo novo OUTRO). Ao arquivar, a pessoa escolhe só o tema, ou digita um novo; pasta nova só é criada com o clique no botão. Normas vão para a subpasta da espécie se ela já existir (`Lei Complementar`, `Projetos de Lei`…), senão direto em `Legislação`. No esquema: `{detalhe}` só como primeira pasta e `[{detalhe}]` só como última, opcional. O modelo passou a `versao_esquema = 2`; um esquema na versão 1 recebe, na Caixa de entrada, a oferta de atualização, com o que muda, confirmação e desfazer. Substitui a lista de todas as pastas da versão 0.22.0 | Escolha do dono: temas novos são recorrentes, e o tipo já diz a pasta |
| Botão "Adicionar arquivos" (versão 0.22.0) | Na caixa de entrada: copia os arquivos escolhidos para a caixa. O original fica onde está; um nome repetido ganha um número | Salvar pelo Chrome direto em `##01_ENTRADA_GERAL` não gravou o arquivo (copiar pelo Explorador funciona) |
| Pasta de ano e de mês confere com a data (versão 0.23.1) | Um documento com o nome certo, mas em pasta de ano ou mês diferente da data do nome, fica "Fora do lugar", com a pasta certa no motivo. Só muda a situação mostrada; "Renomear e mover" propõe a pasta certa | Uma guia de 2026-11 em `2026-10` aparecia como "No padrão" |
| Detalhes obrigatórios por tipo (proposta da versão 0.13.1) | Não implementar à parte: a regra de nome e a pasta já dizem o que é exigido ao arquivar. Uma situação "Ficha incompleta" foi dispensada, porque repetiria "Fora do padrão". Detalhes fora do nome (ex.: órgão): decidir no painel (Passo 15) | Avaliação feita com o dono em 30/12/2026 |
| Identificador da gaveta (Passo 12) | Cadastro da gaveta, com o tipo definido no esquema do gabinete (CNPJ, CPF ou outro) e mais de um valor (filiais). Fontes: lista do Calima, digitação, documento confirmado e documentos já na gaveta, sempre com confirmação. Aceitar CNPJ com letras. Sem cadastro, o app não adivinha | Cliente novo pode não ter cartão CNPJ, e o arquivo pode estar fora do padrão; serve também às gavetas de Pessoa Física |
| Onde ficam os identificadores das gavetas (Passo 12) | Num arquivo na raiz do gabinete, que sincroniza com as pastas | Escolha do dono: vale em todos os computadores |
| Tipos anuais de Clientes PJ (Passo 12) | ECD, ECF, DEFIS e DIMOB | Confirmado pelo dono |

### 31/12/2026

| Tema | Decisão | Motivo |
| --- | --- | --- |
| Cadastro das gavetas (Passo 12a, versão 0.24.0) | Arquivo `k-acervo.gavetas.toml` na raiz do gabinete (o catálogo e o vigia o ignoram como documento), com `[[gaveta]]`: `gaveta` (código, ou nome da pasta se o gabinete não usa código) e `identificadores`. O tipo vem do esquema: `identificador = "cnpj"`, `"cpf"` ou `"outro"`, em `[gaveta]`. Tela aberta em Pastas vigiadas, com "Importar lista…" (CSV com as colunas Código e CNPJ/CPF, como a relação de empresas do Calima). Os dígitos verificadores são conferidos, o mesmo identificador não pode estar em duas gavetas, e a versão anterior vai para `gavetas_anteriores`, na pasta de dados do app | Escolha do dono: mesmo formato do esquema, editável à mão |
| Tipos anuais | `periodicidade = "anual"` (ou `"mensal"`) no tipo de arquivo, editável no Cadastro do esquema. Anual: o nome leva só o ano; com o mês, o app recusa ao arquivar e o documento aparece como "Fora do padrão". Sem ela, valem os dois. O modelo Clientes PJ passou a `versao_esquema = 2`; a atualização é oferecida na Caixa de entrada, com confirmação, e não mexe nas pastas nem nos tipos. Versões anteriores à 0.24.0 não leem o esquema atualizado: atualizar todos os computadores antes | Escolha do dono |

## 9. Em aberto (não decidir sozinho; perguntar ao dono)

- Validade de alerta de cada tipo de documento do esquema Clientes PJ (ex.: cartão CNPJ).
- Padrão de nome do acervo Clientes PF / IRPF.
- Se e como o app se integra ao KontaGED (mesmos códigos de cliente e estrutura de pastas).
- Assinatura digital do instalador (Azure Trusted Signing ou certificado de certificadora). Sem ela, o Controle Inteligente de Aplicativos do Windows 11 bloqueia a instalação; em 19/12/2026 o dono desativou essa proteção no próprio computador para testar.

## 10. Notas para o desenvolvimento

- O instalador é gerado pelo workflow `.github/workflows/compilar-windows.yml` a cada envio ao GitHub; o `.exe` fica em **Actions → Artifacts**. Para uma versão chegar pela atualização automática, aumente a versão (package.json, tauri.conf.json e Cargo.toml): a Release só é criada quando a versão é nova.
- As sessões na nuvem rodam em Linux: a lógica do núcleo é testada com `cargo test` em `src-tauri/`; a janela real é testada pelo dono no Windows, com o `.exe`.
