# K-Acervo

Aplicativo para Windows que cataloga, classifica, renomeia e encontra documentos
guardados em pastas comuns (OneDrive e Google Drive). A especificação completa e as
regras de trabalho estão em [`CLAUDE.md`](CLAUDE.md).

## Como obter o instalador

1. No GitHub, abra a aba **Actions** e escolha a execução mais recente de
   **Compilar instalador Windows**.
2. Em **Artifacts**, baixe `K-Acervo-instalador-windows` (um `.zip`).
3. Extraia e execute o `.exe`. A instalação é só para o usuário atual e não pede
   senha de administrador.

## Estrutura do código

| Pasta | Conteúdo |
| --- | --- |
| `src/` | Telas (React + TypeScript) |
| `src-tauri/` | Núcleo em Rust e configuração do Tauri |
| `recursos/` | Arquivos-fonte, como o desenho do ícone |
| `.github/workflows/` | Compilação automática do instalador |

## Para desenvolvedores

```bash
npm install
npm run tauri dev
```
