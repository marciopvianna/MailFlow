<a href="../../adr/0012-reply-and-forward.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0012-reply-and-forward.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0012: responder, responder a todos e encaminhar

- **Status:** aceita (Fase 3, 2026-12-18). Testado no GreenMail; na conta real do usuário ainda **não testado** (envio depende dele).

## Contexto
O compositor da conversa estava desativado desde a Fase 0. Responder precisa manter a conversa unida também para o destinatário. Isso exige os cabeçalhos `In-Reply-To` e `References` e a citação que os leitores esperam. Encaminhar leva os anexos do original. Pelas regras do projeto, a UI não acessa banco nem arquivos, e bytes de anexo não passam pelo IPC.

## Alternativas
1. A UI monta cabeçalhos e citação a partir do que já exibe: ela não tem o texto completo, o HTML nem os IDs, e confiaria em dados vindos da tela.
2. Sem citação, como um chat: os destinatários (Gmail, Outlook) veem uma resposta solta, sem histórico. Isso foge do formato formal pedido.
3. **O backend deriva tudo do `.eml` original** (escolhida). A UI manda só a mensagem de origem, o modo, os destinatários editados, o assunto, o texto e os identificadores dos anexos.

Para anexar: `<input type=file>` mandaria os bytes pelo IPC; o plugin de diálogo exposto à UI daria a ela caminhos arbitrários. **Escolhido:** o diálogo é aberto pelo backend (`tauri-plugin-dialog`, chamado em Rust). A UI recebe identificador, nome e tamanho; o caminho fica no backend, e nenhuma permissão do plugin é concedida à UI.

## Decisão
- `mailflow_mail::compose::prepare(raw, modo, eu)`:
  - **destinatários:**
    - Responder vai para o Reply-To, ou para o From. Se a mensagem foi enviada por mim, vai para quem a recebeu.
    - Responder a todos acrescenta Para e Cc em Cc, sem o próprio endereço e sem repetidos.
    - Encaminhar começa sem destinatários.
  - **assunto:** `Re:` ou `Enc:`, sem empilhar prefixos (aceita `RES:`, `Fwd:` etc.);
  - **encadeamento:**
    - `In-Reply-To` = Message-ID respondido;
    - `References` = cadeia do original mais esse Message-ID, até 20 (mantém a raiz);
    - Encaminhar não leva cabeçalhos de encadeamento (vira conversa nova, como no Gmail);
  - **citação:**
    - texto: "Em dd/mm/aaaa hh:mm, Nome <e-mail> escreveu:" e linhas com `> `;
    - HTML: o original limpo pela mesma limpeza de envio da assinatura, dentro de `<blockquote>`;
    - Encaminhar usa o bloco "---------- Mensagem encaminhada ----------" com De, Data, Assunto, Para e Cc.
- Ordem no envio: texto digitado, assinatura, citação. Com citação ou assinatura HTML, o envio é `multipart/alternative`; com anexos, `multipart/mixed`. Cc entra no envelope SMTP. Soma dos anexos até 25 MiB.
- Depois do envio, as conversas são reorganizadas assim que a conta estiver livre (`spawn_index_soon`), para a resposta aparecer na conversa. A linha do tempo esconde a citação: o limpador de texto já corta o histórico.
- UI (`Composer.svelte`):
  - modos Responder, Responder a todos e Encaminhar, também em cada mensagem;
  - campos Para, Cc e Assunto (só ao encaminhar), anexos e opção de incluir os anexos do original;
  - Ctrl+Enter envia;
  - o estado do envio é mostrado sem prometer entrega ("aceita pelo servidor", incerto, falha, na fila).

## Consequências
- Rascunhos persistentes, mensagem nova e Cco vieram depois: ADR 0015.
- Imagens inline (`cid:`) do original não são reanexadas na citação HTML.

## Evidência
- Unitários do `compose` (8): destinatários, Reply-To, resposta a mensagem própria, encaminhar com anexo, prefixos, HTML citado limpo e limite de References. `mime::build` com Cc, In-Reply-To, References e anexo.
- GreenMail `reply_threads_quotes_and_attaches`:
  - o remetente recebe `Re:` com o `In-Reply-To` certo, a citação e o anexo;
  - na conta de quem respondeu, original e resposta ficam numa só conversa, e a prévia mostra só "Minha resposta".

## Adendo (2026-12-18): responder a todos é o padrão
- Decisão do usuário: escrever na conversa responde a todos. "Responder" e "Encaminhar" ficam no botão "⋯" ao lado do anexo e no menu de cada mensagem, com o padrão indicado.
- Risco: uma resposta pessoal ir a todos por engano. Contenção: o modo e os destinatários ficam à vista antes de enviar (sem eles à vista, Enviar fica desligado), e o rascunho da sessão guarda modo e destinatários, não só o texto.
