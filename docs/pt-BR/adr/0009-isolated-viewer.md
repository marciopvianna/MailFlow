<a href="../../adr/0009-isolated-viewer.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0009-isolated-viewer.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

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

## Adendo (Fase 3, 2026-12-18): "Ver original" e sanitizador

**Contexto.** O usuário pediu, em cada mensagem da conversa, a visualização do e-mail formal (HTML) numa janela própria, como no Gmail. A linha do tempo continua mostrando só o texto conversacional (ADR 0011).

**Alternativas.**
1. Mostrar o HTML dentro da linha do tempo: cada bolha com um iframe custa memória e quebra a leitura em conversa.
2. Diálogo dentro da janela principal: simples, mas não permite comparar com a conversa lado a lado nem mover para outro monitor.
3. **Janela própria por mensagem (`original-<id>`), com o iframe isolado de sempre** (escolhida). A janela é a mesma página (`index.html?original=<id>`), com a mesma pasta e os mesmos argumentos do WebView2 da principal (`webview_env`). Isso evita o erro 0x8007139F e mantém o WebView sem rede no release.

**Decisão.**
- `mfview` serve `/message/<id>` pelo **protocolo assíncrono**. A trava do banco só busca o caminho do `.eml`; a leitura, a conferência do SHA-256 e a sanitização ficam fora da thread da janela. A resposta tem a mesma CSP, `nosniff`, `no-referrer` e `no-store`.
- O sanitizador `mailflow_mail::html` (ammonia 4):
  - mantém tags básicas mais `style`, `font` e `center`, e atributos de apresentação;
  - retira `href`, porque links não navegam no iframe isolado;
  - converte `cid:` em `data:` a partir das partes MIME: só bitmaps (SVG fora), até 2 MiB por imagem e 12 MiB no total;
  - remove `src`/`srcset` remotos e neutraliza `url()`, `image-set()` e `@import`, também dentro de `<style>`, contando o que bloqueou;
  - corta o corpo em 4 MiB de HTML ou 2 MiB de texto.
  Texto simples vai escapado num `<pre>`.
- Pelo IPC só passam os cabeçalhos e a lista de anexos (`message_original_meta`), e apenas para a janela que pediu. O corpo nunca passa pelo IPC.
- A capability `default` passa a valer para `main` e `original-*` (só `core:default`).

**Consequências.**
- Cada janela aberta é mais um WebView no mesmo processo de navegador (medir).
- Links não são clicáveis no original.
- Imagens externas aparecem como bloqueadas, com contagem. Carregá-las sob confirmação continua pendente (backlog 3.4): deverão vir pelo backend, via `mfview`, nunca pelo WebView.

**Evidência.**
- Testes unitários do sanitizador (9).
- `scripts/selftest-isolation.ps1` após a mudança para o protocolo assíncrono: `isolation` com 0 requisições, 0 pré-conexões e 0 IPC; `isolation-control` com 19 requisições e 1 IPC (o detector funciona).
- Diagnóstico local sobre as 14.580 mensagens da conta real (só contagens):
  - 14.090 com HTML; 0 pânicos;
  - mediana de 0,7 ms, p95 de 17 ms, p99 de 37 ms e máximo de 98 ms por mensagem;
  - 263.136 imagens remotas bloqueadas em 10.995 mensagens;
  - no documento final, 0 `<script`, handlers `on*`, frames/objetos, formulários, SVG e atributos com URL remota. As 35 ocorrências de "http"/"url(" restantes são texto visível, escapado.

## Adendo 2 (Fase 3, 2026-12-18): imagens externas sob confirmação

**Contexto.** O usuário abriu um e-mail com assinatura formatada e as 20 imagens apareceram quebradas. Ele espera vê-las no original. Pela regra deste ADR, o WebView não tem rede; recurso remoto confirmado tem de ser buscado pelo backend.

**Alternativas.**
1. Liberar `img-src https:` na CSP do `mfview`: o WebView do release não tem rede, e liberar exigiria abrir a rede da janela, perdendo a principal camada de isolamento.
2. Proxy no `mfview` (`/remote?u=`): cada imagem vira uma requisição ao protocolo. Seria preciso abrir a CSP para a origem `mfview`, e a URL de origem ficaria exposta na página.
3. **O backend baixa as imagens e as embute como `data:` no documento** (escolhida). CSP, sandbox e WebView ficam iguais.

**Decisão.**
- Por padrão, nada carrega. A janela mostra quantas imagens foram bloqueadas e oferece **"Carregar imagens"** (só desta vez) e **"Sempre carregar de <remetente>"**, gravado na tabela `image_senders` (migration 0006, só o endereço e a data). Para remetente confiável, a janela já abre com as imagens, com a opção de desfazer.
- `mailflow_mail::remote` (ureq 3, rustls com o mesmo provedor `ring` e a validação de certificados do sistema já usados no IMAP):
  - só http/https, sem proxy, até 3 redirecionamentos;
  - 10 s por imagem e 20 s no total, 6 em paralelo, no máximo 100 URLs;
  - resolvedor que descarta loopback, endereços privados, link-local, CGNAT, multicast e reservados, valendo também para os redirecionamentos (sem SSRF na rede local);
  - sem cookies nem Referer, User-Agent genérico;
  - só bitmaps reconhecidos pelos bytes (PNG, JPEG, GIF, WebP, BMP, ICO); SVG e outros tipos são recusados;
  - até 5 MiB por imagem e 25 MiB no total; nenhuma URL vai para log.
- Imagens em `url()` de CSS continuam bloqueadas; `srcset` sai sempre, porque o `src` basta.
- A pré-visualização da assinatura ganha o mesmo botão.

**Consequências.**
- Carregar avisa o remetente de que o e-mail foi aberto (IP e horário), como em qualquer leitor; o texto da janela diz isso.
- O documento fica maior com as imagens embutidas, mas é servido uma vez por abertura, com `no-store`.

**Evidência.**
- Unitários: endereços locais e privados recusados, reconhecimento de bitmap pelos bytes, URL não http e `localhost` recusados, troca parcial (`sanitize_with`) e roundtrip de `image_senders`.
- Teste de rede (`--ignored`): um PNG público vira `data:`; SVG e 127.0.0.1 não.
- `scripts/selftest-isolation.ps1` repetido após a mudança.

## Adendo 3 (2026-12-27): assinatura das pessoas no painel da conversa

**Contexto.** O usuário quer ver, nos detalhes da conversa, a assinatura de cada pessoa, com os dados separados e a opção de ver como foi enviada.

**Alternativas para a versão enviada.**
1. Procurar as marcas de cada programa (`gmail_signature`, `Signature`): o Outlook de computador não põe nenhuma.
2. Abrir o e-mail inteiro: já existe em "Ver original" da mensagem e não cabe no painel.
3. **Recortar o HTML já sanitizado** entre a primeira e a última linha da assinatura encontrada no texto (escolhida). Vale para qualquer programa.

**Decisão.**
- `mailflow_mail::signature` lê o texto da mensagem mais nova de cada pessoa (até 5 por pessoa e 40 por conversa) quando o painel abre. Nada é gravado no banco.
- Pelo IPC vão só textos curtos e limitados: cargo, empresa, telefones, e-mails, sites e as linhas não reconhecidas. Cargo e empresa só são separados com sinal claro (palavra de cargo; `Ltda`, `S.A.` ou o nome do domínio). Na dúvida, a linha aparece como texto.
- O recorte passa pela mesma sanitização e é servido em `mfview` (`/signature/<id>`), com a mesma CSP e `sandbox=""`. Se o começo ou o fim não for achado com segurança, vai só o texto.
- Imagens externas seguem o adendo 2, e só as do recorte são contadas e baixadas.

**Consequências.** O reconhecimento é heurístico: assinatura sem nome, despedida ou contato pode não ser achada, e assinatura feita só de imagem não aparece.

**Evidência.** Testes unitários do recorte (não leva o texto da mensagem nem o histórico, e as marcações ficam fechadas) e dos campos. Uso no app do Windows com mensagens fictícias e axe-core nos dois temas. `scripts/selftest-isolation.ps1` repetido. Não testado com e-mails reais.
