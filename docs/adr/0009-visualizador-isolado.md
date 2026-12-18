# ADR 0009 — Visualizador isolado e WebView sem rede

- **Status:** aceita (Fase 1, 2026-12-18). Validado no WebView2 (Windows); WebKitGTK **não testado**.

## Contexto
HTML de e-mail não é confiável: sem scripts, sem navegação, sem recursos remotos, sem acesso ao IPC (spec §12). A documentação do Tauri 2 não diz se o IPC é injetado em iframes; a spec pede validação real no WebView.

## Alternativas
1. Inserir HTML sanitizado na página principal: qualquer falha do sanitizador dá acesso ao IPC.
2. Janela/WebView separada só para conteúdo: isolamento forte, mas um processo de renderização a mais (memória).
3. **Iframe `sandbox=""` servido por protocolo próprio (`mfview`) com CSP de resposta, mais WebView sem rede** (escolhida). O sanitizador (Fase 3) vira uma camada adicional, não a única.

## Decisão
- `mfview` responde com `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src 'none'; media-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; sandbox`, `nosniff`, `no-referrer`, `no-store`. O conteúdo nunca passa pelo IPC.
- Iframe com `sandbox=""` (sem scripts, formulários, pop-ups, navegação do topo; origem opaca).
- **Release: o WebView roda sem rede** (`--proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback>`). A UI só usa protocolos interceptados (`ipc`, `asset`, `mfview`), que não passam pela pilha de rede. Debug mantém rede porque `tauri dev` carrega a UI do Vite. Para isso a janela passou a ser criada no `setup` (`create: false`).
- Imagens externas confirmadas pelo usuário (Fase 3) deverão ser buscadas pelo backend e servidas via `mfview`, nunca pelo WebView direto.

## Achados do teste real (WebView2, 2026-12-18)
| Modo | Camadas | Requisições | Pré-conexões | IPC |
|---|---|---|---|---|
| `isolation` | sandbox + CSP + sem rede | 0 | 0 | 0 |
| `isolation-layers` | sandbox + CSP | 0 | **1** | 0 |
| `isolation-control` | nenhuma | 17 | 0 | **1** |

- Sem sandbox, um iframe na origem `mfview` **recebe o IPC do Tauri e executa commands** (controle). O `sandbox` é obrigatório.
- Só com sandbox + CSP, um `<iframe>` aninhado com URL remota provoca **pré-conexão TCP** do Chromium antes da CSP (sem requisição HTTP, mas revela IP e momento da abertura). Isolado por bisseção: meta refresh, CSS, `@import`, imagens, `srcset`, prefetch, dns-prefetch, formulário e link `_top` não abrem conexão. O bloqueio de rede elimina a pré-conexão.
- Consequência para a Fase 3: o sanitizador deve remover `iframe`, `frame`, `object`, `embed` e URLs remotas, e o autoteste continua obrigatório a cada atualização do WebView2.

## Evidência
`scripts/selftest-isolation.ps1` (fixture `apps/desktop/src-tauri/selftest/isolation.html`, espião TCP local e command-canário). Resultado acima. Não roda no CI (exige sessão de desktop).
