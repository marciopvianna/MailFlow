<a href="../MAIL_PROTOCOLS.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="MAIL_PROTOCOLS.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Protocolos de e-mail

Status: **implementado na Fase 2** (ADR 0010), medido contra GreenMail 2.1.8. Conta real Gmail: testada no gate. Regras normativas: spec §5 e §9.

## O que existe
| Peça | Onde | Estado |
|---|---|---|
| TLS (sistema ou certificado fixado), STARTTLS sem queda para texto puro | `crates/mailflow-mail/src/tls.rs` | testado (GreenMail; recusa de STARTTLS ausente testada) |
| IMAP: LIST, EXAMINE, UID SEARCH, UID FETCH `BODY.PEEK[]`, APPEND | `imap.rs` | testado |
| POP3 próprio: CAPA, USER/PASS, STAT, UIDL, LIST, RETR, STLS | `pop3.rs` | testado (GreenMail só com TLS implícito; STLS só em teste unitário) |
| SMTP: envio com classificação aceito/falhou/incerto | `smtp.rs` | testado (GreenMail 465; servidor falso para quedas). **587 + STARTTLS no caminho feliz: não testado** |
| MIME: resumo de cabeçalhos e montagem de texto simples | `mime.rs` | testado |
| Sincronização incremental e fila de envio | `crates/mailflow-engine` | testado |

## IMAP
- Identidade: (conta, mailbox, UIDVALIDITY, UID). Mudança de UIDVALIDITY marca as localizações antigas como `gone` e baixa de novo; a deduplicação por SHA-256 evita cópia nova no disco.
- Sincronização só leitura: `EXAMINE` e `BODY.PEEK[]` (não marca como lida). Pastas virtuais (`\All`, `\Flagged`) não são baixadas, para não baixar tudo de novo. **Exceção no Gmail** (servidor com `X-GM-EXT-1`): "Todos os e-mails" é sincronizada por último e só baixa o que não está guardado, ligando o resto pelo `X-GM-MSGID` + tamanho.
- Lotes de 50 mensagens ou 16 MiB estimados.
- Ações do usuário (ADR 0019): `UID STORE` de `\Seen`, `UID MOVE` e, só no Gmail, `UID COPY` para repor um marcador, por fila; sem a extensão MOVE, mover é recusado.
- Marcas mudadas em outro aparelho: `HIGHESTMODSEQ` e `CHANGEDSINCE` (CONDSTORE); sem a extensão, as últimas 500 da Caixa de entrada.
- IDLE: com o app aberto, uma conexão por conta espera aviso de mudança na Caixa de entrada e antecipa a sincronização ([ADR 0028](adr/0028-new-version-portable-and-accessibility.md)). Sem o recurso, ou com a conexão caída, vale a cada 15 min. QRESYNC não é usado.
- Remoção remota: só pela política de retenção, desligada por padrão ([ADR 0022](adr/0022-retention-policy.md)). IMAP: `UID EXPUNGE` dos UIDs exatos, só com UIDPLUS; nunca `EXPUNGE` comum. POP3: `DELE` e `QUIT` com resposta, só com UIDL confiável. Bloqueada no Gmail.

## POP3
- UIDL obrigatório; repetido ou inválido → conta marcada `pop3_uidl_reliable=0` e mensagens repetidas são sempre baixadas de novo (a deduplicação absorve). Sem `DELE`.

## SMTP
- Fila persistente (`outgoing_queue`): `queued → sending → accepted | failed | uncertain`; `cancelled` por decisão do usuário.
- Falha antes do `354`: nova tentativa com backoff 60 s × 2ⁿ, até 5. 4xx/5xx após o ponto final: falhou. Qualquer outra falha após o `354`: **incerto**, sem reenvio automático. Reenviar ou descartar é decisão explícita (com confirmação extra).
- "Aceita pelo servidor" nunca é exibido como "entregue".
- Cópia em Enviados: `ServerSaves` (Gmail), `Append` (IMAP, com `\Seen`) ou `None`.

### Assinatura (Fase 3)
- Uma por conta (`AccountSettings.signature`, JSON da conta, sem migration; contas antigas leem vazia). Texto simples, até 2000 caracteres, quebras normalizadas para `\n`, sem outros caracteres de controle.
- Acrescentada no `enqueue`, antes de montar o `.eml`, depois do delimitador padrão `\n\n-- \n` (RFC 3676 §4.3): o `.eml` guardado é exatamente o transmitido. Os leitores de e-mail reconhecem o delimitador, e a linha do tempo do MailFlow corta a partir dele.
- **HTML** (pedido do usuário: assinatura colada de um gerador): `AccountSettings.signature_html`, até 64 KiB. Ao salvar, o motor limpa com ammonia (`html::sanitize_signature`): sai conteúdo ativo (script, handlers, formulário, frame, objeto, SVG, `javascript:`); ficam tabelas, estilos inline, links http/https/mailto/tel e imagens por URL. Com HTML, o envio é `multipart/alternative`: texto (corpo + `-- ` + versão texto derivada da assinatura) e HTML (corpo escapado + `<div class="mailflow_signature">`). As imagens continuam nos endereços originais, como fazem Gmail e Outlook: quem carrega é o leitor do destinatário.
- Pré-visualização no formulário pelo visualizador isolado (`mfview /signature-preview/<n>`, documento só em memória); imagens remotas aparecem bloqueadas, porque o WebView não tem rede.
- Testado: unitários (normalização, limite, JSON antigo, posição, limpeza, versão texto, multipart) e GreenMail (o destinatário recebe texto com a assinatura e HTML com a assinatura formatada, sem o conteúdo ativo). Assinatura real do usuário conferida localmente, fora do repositório: 10 imagens, 8 links, 12 tabelas e 67 estilos preservados.

### Responder e encaminhar (Fase 3, ADR 0012)
- Derivado do `.eml` original no backend: destinatários, assunto `Re:`/`Enc:`, `In-Reply-To`/`References` (até 20, com a raiz), citação em texto (`> `) e em HTML (`<blockquote>`, HTML limpo). Encaminhar não encadeia e pode levar os anexos do original.
- Cco só no envelope SMTP, nunca nos cabeçalhos; sem Para nem Cc, `To: undisclosed-recipients:;` (ADR 0015).
- Cc no envelope SMTP; anexos até 25 MiB no total; `multipart/mixed` quando há anexos.

### Convites (Fase 3, ADR 0014)
- Lidos de `text/calendar` ou de anexo `.ics`: REQUEST, CANCEL, REPLY e PUBLISH.
- Resposta iTIP REPLY (RFC 5546/6047) com `PARTSTAT` ACCEPTED, TENTATIVE ou DECLINED, só para o organizador, pela fila SMTP e só depois do clique do usuário.

## Transporte e autenticação
- Senha ou senha de app, guardada só no cofre do SO (chave `<uuid da conta>:password`, sem endereço).
- OAuth 2.0 + PKCE: **adiado** (decisão do usuário). Contas Microsoft não funcionam sem ele.

## Provedores
| Provedor | Configuração | Estado |
|---|---|---|
| Gmail | imap.gmail.com 993, pop.gmail.com 995, smtp.gmail.com 465, senha de app | **testado** (IMAP + SMTP 465; 14.559 mensagens, sem duplicar). POP3 não testado; "Todos os e-mails" ligado por X-GM-MSGID |
| GMX | imap.gmx.com 993, mail.gmx.com 587 STARTTLS, cópia via APPEND | predefinição pronta; não testado |
| Outlook.com / Microsoft 365 | exige OAuth | não suportado |
