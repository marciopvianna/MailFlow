<a href="../../adr/0001-stack-tauri-svelte-rust.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0001-stack-tauri-svelte-rust.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0001 — Stack: Tauri 2 + Svelte 5 + Rust + SQLite/FTS5

- **Status:** proposta (confirmar no gate da Fase 0 com medições)
- **Data:** 2026-12-18

## Contexto
A spec exige cliente leve (≤ 150 MB RAM total em uso normal), Windows/Linux agora e Android depois, sem servidor próprio, com core reutilizável.

## Alternativas
| Opção | Prós | Contras |
|---|---|---|
| **Tauri 2 + Svelte 5** | WebView do sistema (sem Chromium embutido), core Rust compartilhado, suporte Android, Svelte compila para JS pequeno | Memória do WebView2/WebKitGTK conta na meta; comportamento difere entre WebViews |
| Tauri 3 (alpha) | APIs mais novas | Alpha em 2026-12; risco de quebra; a spec pede Tauri 2 |
| Slint (Rust nativo) | Memória muito baixa, sem WebView | Ecossistema de UI menor; renderização de HTML de e-mail exige WebView mesmo assim; licença (GPL/comercial/royalty-free com atribuição) a avaliar |
| Qt/C++ | Maduro, nativo | C++ + Rust aumenta complexidade; licenças LGPL/comercial |
| Electron | Ecossistema enorme | Excluído pela spec (memória) |

## Decisão
Tauri **2.x estável** (`tauri = "2"`, `@tauri-apps/cli` 2.13), Svelte 5.61 + TypeScript 5.9 + Vite 8, rusqlite 0.44 com `bundled` (inclui FTS5). Versões verificadas em 2026-12-18 via npm/crates.io.

## Consequências
- Medir sempre a árvore inteira de processos (app + msedgewebview2).
- Se a Fase 0 ultrapassar 150 MB em uso normal após otimizações, abrir ADR comparando Slint antes da Fase 1.

## Evidência
Resultados da Fase 0 em [docs/PERFORMANCE.md](../PERFORMANCE.md). Medição de 2026-12-18 (Windows 10, WebView2 159, release, 3 execuções):

- **Sem contas:** 71 MB ocioso. Meta: ≤ 100 MB.
- **3 contas com 50k mensagens:** 127 MB ocioso, pico de 137 MB. Meta: ≤ 150 MB.
- **3 contas com 100k mensagens:** 119 MB ocioso, pico de 126 MB.
- **1 conta com 1k mensagens:** 120 MB ocioso, no limite da meta de 120 MB. Houve um pico transitório de 158 MB por menos de 1,2 s.
- **Início quente:** cerca de 0,4 s.
- **CPU ociosa:** ≤ 0,03 %.
- **Thunderbird 162 sem contas:** 212 MB.

O ganho de cerca de 35 MB veio de `--js-flags=--optimize-for-size` no WebView2. Nenhum cenário de uso normal passou de 150 MB, então a alternativa Slint não precisou ser avaliada. **Linux não foi medido.**

Confirmação da stack pendente da aprovação do gate da Fase 0.
