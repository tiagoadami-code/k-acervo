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

Na interface: nomes completos. No código e nas configurações: sem acento e em minúsculas (`acervo`, `esquema`, `dossie`, `pasta`, `documento`, `ficha`, `faceta`, `tipo_documento`, `modelo_pastas`, `regra_nome`, `caixa_entrada`, `visao`, `vinculo`, `painel`, `catalogo`).

| Termo | Definição |
| --- | --- |
| Acervo | Coleção de documentos de um mesmo domínio, com esquema próprio (ex.: Clientes PJ, Biblioteca, Cursos) |
| Esquema | Conjunto de regras do acervo: facetas, tipos de documento, modelo de pastas e regras de nome |
| Dossiê | Agrupamento de documentos de um mesmo sujeito (cliente, processo, projeto, curso). É opcional no acervo. |
| Pasta | Divisão física de armazenamento, dentro do acervo ou do dossiê |
| Documento | Arquivo catalogado (hash + caminho + ficha) |
| Ficha | Metadados do documento (os valores das facetas) |
| Faceta | Dimensão de classificação (tipo, tema, situação, órgão etc.) |
| Tipo de documento | Modelo com facetas obrigatórias, regras de reconhecimento, pasta de destino, regra de nome e validade |
| Modelo de pastas | Parte do esquema: a estrutura padrão criada automaticamente para cada novo dossiê |
| Regra de nome | Parte do esquema: o padrão que gera o nome do arquivo a partir da ficha |
| Caixa de entrada | Local onde chegam arquivos ainda não catalogados |
| Visão | Busca salva que funciona como pasta virtual |
| Vínculo | Relação entre documentos (revoga, regulamenta, anexa etc.) |
| Painel | Relatório consolidado de cobertura e situação por acervo |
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
| Biblioteca técnica | — | Tipo de material, tema, espécie normativa, órgão, número/ano, situação, fonte | Rasa: uma pasta por tipo de material | 1 |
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

### Esquema Clientes PJ — tipos de documento iniciais

| Código | Tipo | Pasta de destino | Reconhecimento (texto no documento) | Data que vale | Validade / alerta |
| --- | --- | --- | --- | --- | --- |
| CNPJ | Cartão CNPJ | 00_PERMANENTE\01_CADASTRO | "Comprovante de Inscrição e de Situação Cadastral" | Emissão | A definir |
| CONTRATO | Contrato social / alteração | 00_PERMANENTE\02_SOCIETARIO | "Contrato Social", "Alteração Contratual" | Registro na Junta | Sem validade |
| ALVARA | Alvará de funcionamento | 00_PERMANENTE\05_ALVARAS-LICENCAS | "Alvará" + prefeitura | Emissão | Lida no documento |
| CND-FED | Certidão federal | 60_FISCO_CERTIDOES | "Certidão Negativa de Débitos Relativos aos Tributos Federais" | Emissão | Lida no documento |
| DAS | Guia do Simples Nacional | 20_FISCAL | "Documento de Arrecadação do Simples Nacional" | Período de apuração | Vencimento lido |
| DCTFWEB-REC | Recibo de entrega da DCTFWeb | 20_FISCAL | Recibo DCTFWeb | Competência | — |

O dossiê do cliente é identificado pelo CNPJ encontrado no texto, cruzado com o cadastro de clientes do acervo. Os dossiês seguem o padrão `NNNN - NOME` (ex.: `0002 - XANZILIO`). Dossiês especiais começam com `##` (ex.: `##00_MODELOS`, `##01_ENTRADA_GERAL`, `##99_INATIVOS`) e ficam fora do painel.

**Regras de nome (Clientes PJ):**

- Natureza permanente: `AAAAMMDD-Código-Tipo.pdf` → `20261215-0002-CNPJ.pdf`
- Natureza periódica: `AAAAMM-Código-Tipo.pdf` → `202612-0002-DCTFWEB-RECIBO.pdf`

### Esquema Biblioteca técnica

| Faceta | Tipo | Valores |
| --- | --- | --- |
| Tipo de material (define a pasta) | Lista fechada | Norma, Ebook/Livro, Manual/Guia, Cartilha, Estudo/Artigo, Apresentação, Notícia |
| Tema | Hierárquica, múltipla | Sem lista inicial: os temas são criados conforme o uso |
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
| Formato dos esquemas | TOML, um arquivo por acervo | Legível, editável à mão e aceita comentários |
| Tecnologia das telas | React + TypeScript (com Vite) | Ecossistema amplo: listas longas, divisórias, pré-visualização de PDF |
| Acesso ao catálogo | `rusqlite` (SQLite embutido, com FTS5) | Simples, sem servidor, busca de texto completo pronta |
| Leitura e renderização de PDF | PDFium (via `pdfium-render`) | Robusto com PDFs reais; também gera a pré-visualização. Exige distribuir a `.dll` do PDFium junto com o instalador |
| Instalador | NSIS, instalação por usuário (sem administrador), em português | Instala sem pedir senha de administrador |

## 9. Em aberto (não decidir sozinho; perguntar ao dono)

- Validade de alerta de cada tipo de documento do esquema Clientes PJ (ex.: cartão CNPJ).
- Padrão de nome do acervo Clientes PF / IRPF.
- Se e como o app se integra ao KontaGED (mesmos códigos de cliente e estrutura de pastas).

## 10. Notas para o desenvolvimento

- O instalador é gerado pelo workflow `.github/workflows/compilar-windows.yml` a cada envio ao GitHub; o `.exe` fica em **Actions → Artifacts**.
- As sessões na nuvem rodam em Linux: a lógica do núcleo é testada com `cargo test` em `src-tauri/`; a janela real é testada pelo dono no Windows, com o `.exe`.
