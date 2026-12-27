<a href="../../adr/0010-mail-core.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0010-mail-core.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0010 — Mail Core: bibliotecas, regras de segurança e testes

- **Status:** aceita (Fase 2, 2026-12-18). Medido contra GreenMail 2.1.8 (Docker) no Windows. Gmail real: testado (gate aprovado). Linux: só CI.

## Contexto
A Fase 2 precisa receber (IMAP e POP3) e enviar (SMTP) sem perder nem duplicar mensagens, guardar senhas só no cofre e nunca apagar nada no servidor (spec §5 e §9). OAuth ficou para depois (decisão do usuário): só senha ou senha de app.

## Alternativas consideradas
| Peça | Opções | Escolha |
|---|---|---|
| IMAP | async-imap 0.12; imap (síncrono, sem manutenção ativa); implementação própria | **async-imap** (tokio), só com comandos de leitura |
| SMTP | lettre; mail-send 0.7 | **mail-send**: expõe as etapas (EHLO, MAIL, RCPT, DATA) e permite separar falha antes e depois do DATA; com lettre o resultado ambíguo não é distinguível |
| POP3 | crates existentes (pouco mantidos, sem STLS ou sem limites) | **implementação própria** (`pop3.rs`), com limites de linha e de mensagem e testes de protocolo |
| MIME | mail-parser 1.0 + mail-builder 2.0 | mesma família do mail-send, sem dependências de C |
| TLS | rustls 0.23 + tokio-rustls + rustls-platform-verifier; native-tls | **rustls** com provedor `ring` (sem compilador C extra no Windows) |

## Decisão
- Crate `mailflow-mail` (adaptadores de protocolo, sem banco) e crate `mailflow-engine` (sincronização e fila, usa storage e um trait `Secrets`). O app Tauri só liga os dois ao cofre e à UI.
- **Somente leitura no servidor:** IMAP usa `EXAMINE` e `BODY.PEEK[]`; não há `STORE`, `EXPUNGE`, `MOVE` nem `DELETE` no código. POP3 não tem `DELE`. A única escrita remota é `APPEND` da cópia enviada, quando a conta pede.
- **Identidade:** IMAP (mailbox, UIDVALIDITY, UID); POP3 por UIDL, marcado como não confiável se vier repetido ou inválido (nesse caso a conta nunca terá remoção remota). `.eml` deduplicado por SHA-256, e só contra um gêmeo íntegro no disco.
- **Ordem de gravação:** `.eml` durável primeiro (ADR 0007), localização depois. Uma queda entre os dois só gera um novo download que a deduplicação absorve (testado).
- **Sumiço no servidor** vira `remote_state='gone'`; mudança de UIDVALIDITY marca as localizações antigas como `gone` e baixa de novo (deduplicado). Nada local é apagado.
- **Resultado do SMTP:** falha antes do `354` → pode repetir (backoff 60 s × 2ⁿ, até 5 tentativas); 4xx/5xx explícito após o ponto final → falhou; qualquer outra falha depois do `354` → **incerto**, sem reenvio automático até o usuário decidir. Item em `sending` ao iniciar o app vira `uncertain`.
- **Certificado:** confiança do sistema ou fixação explícita por SHA-256 do certificado, confirmada pelo usuário. Não existe modo "aceitar inválido". Sem queda para texto puro: STARTTLS não anunciado → erro `starttls_unavailable`.
- **Privacidade no protocolo:** EHLO com `[127.0.0.1]` em vez do nome da máquina; timeout de 60 s (o padrão do mail-send é 1 h); eventos IPC só com contagens e códigos.
- **Remover conta** só desconecta (`removed_at`) e apaga o segredo do cofre; `.eml` e índice ficam.
- **Dados do WebView2** passam para `cache/webview` dentro do perfil: duas instâncias com argumentos diferentes do navegador (dev e release) não podem dividir a mesma pasta (erro 0x8007139F observado no autoteste).

## Consequências e riscos
- `rustls::crypto::ring::default_provider` está **obsoleto desde rustls 0.23.48** (sem troca de chaves pós-quântica). Usado com `#[allow(deprecated)]`. Trocar para `aws-lc-rs` exige CMake/NASM no build do Windows; reavaliar antes da Fase 7.
- Sem CONDSTORE/QRESYNC: flags de mensagens já baixadas não são atualizadas, e cada sincronização lista todos os UIDs da pasta (custo cresce com o tamanho da pasta).
- Mensagem acima de 256 MiB falha o lote da pasta (erro `too_large`) e bloqueia o avanço dela até haver tratamento por mensagem.
- ~~Gmail: "Todos os e-mails" não é baixado~~ — corrigido no adendo abaixo.
- Itens incertos só aparecem em Configurações → Contas até a Fase 3.
- OAuth adiado: Outlook.com e contas Microsoft 365 não funcionam; Gmail só com senha de app (exige verificação em 2 etapas).

## Achados do GreenMail 2.1.8 (afetam testes, não o produto)
- `RFC822.SIZE` conta só o corpo; o tamanho anunciado é tratado como estimativa em todo o código.
- Não anuncia STARTTLS em nenhum protocolo (usado para testar a recusa).
- Remove o CRLF final antes do ponto ao guardar; recriar uma pasta no mesmo segundo repete a UIDVALIDITY (por isso o teste simula a troca no banco).
- O `DELETE` do async-imap perde a conexão contra ele (o comando bruto funciona). O produto não usa `DELETE`.

## Evidência
- `cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1`: 5/5.
- `cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1`: 8/8 (≈147 s). Cobre: duas sincronizações sem duplicar, queda entre `.eml` e localização, troca de UIDVALIDITY, POP3, envio único com cópia, servidor que cai depois do DATA (incerto, sem reenvio) e antes do DATA (repetição com backoff), senha errada.
- Conta Gmail real (do próprio usuário, autorizada por ele; 2026-12-18; build de desenvolvimento; só contagens conferidas, sem abrir conteúdo): primeira sincronização com 14.559 `.eml` (3,75 GB) em 17 pastas, 29.491 localizações (10.904 mensagens em mais de um marcador, guardadas uma vez), 0 arquivos com conteúdo repetido, 0 faltando; segunda sincronização com 0 novas; envio de teste aceito, sem reenvio. Memória durante a sincronização: cerca de 129 MB, pico observado 149 MB.
- Teste manual da UI release contra o GreenMail (2026-12-18): cadastro com certificado fixado, 12 mensagens em 2 pastas, segunda sincronização sem novas, envio aceito com exatamente 1 cópia na caixa do destinatário, desconectar sem deixar credencial no cofre e mantendo os 13 `.eml`.

## Adendo (Fase 3, 2026-12-18): "Todos os e-mails" do Gmail
- Problema: a pasta `\All` era pulada; mensagem arquivada sem marcador ficava sem cópia local.
- Decisão: se o servidor anuncia `X-GM-EXT-1`, cada localização guarda o `X-GM-MSGID` (migration 0004; as antigas são preenchidas com `UID FETCH (UID X-GM-MSGID)`, só metadado). "Todos os e-mails" é sincronizada por último. Uma mensagem nova ali só é **ligada** a um `.eml` existente se o `X-GM-MSGID` bater **e** o tamanho informado for igual ao do arquivo íntegro; em qualquer dúvida é baixada, e a deduplicação por conteúdo decide.
- Alternativas: baixar tudo de novo e deduplicar (≈ 3,8 GB a mais na conta de teste); ligar por Message-ID (não é identidade: mensagens diferentes podem repetir o cabeçalho).
- Outros servidores com `\All` continuam pulando a pasta.
- Evidência: testes unitários (`split_linkable`, `gmail_ids_link_only_to_intact_eml_of_the_same_account`, `should_sync`); GreenMail sem regressão (5/5, 8/8). O GreenMail não implementa X-GM-EXT-1. **Conta Gmail real (2026-12-18, só contagens):** 29.493 localizações antigas preenchidas com o X-GM-MSGID; "Todos os e-mails" com 14.579 mensagens, das quais 14.558 ligadas sem baixar e 21 baixadas (arquivadas sem marcador); 0 arquivos com conteúdo repetido, 0 X-GM-MSGID apontando para mais de um arquivo, 0 faltando. Fora de "Todos os e-mails" ficaram só 2 da Lixeira (o Gmail não as inclui ali) e o `.eml` local do envio de teste.

## Adendo (2026-12-18): sincronizar só o que mudou
**Contexto.** Cada sincronização abria todas as pastas e listava todos os UIDs. Na conta Gmail real, uma sincronização sem quase nenhuma novidade levou 356 s entre a primeira e a última das 18 pastas, cerca de 21 s por pasta, inclusive nas vazias. A rede não explica (179 ms por comando antes do login) nem o banco local (menos de 5 ms por consulta). A causa do lado do servidor não foi determinada.

**Decisão.**
- Antes de abrir pastas, pedir MESSAGES, UIDNEXT e UIDVALIDITY de todas: um LIST-STATUS (RFC 5819) ou, sem ele, um STATUS por pasta.
- Pular a pasta só quando UIDVALIDITY e UIDNEXT são iguais aos da última sincronização completa dela **e** a quantidade de mensagens no servidor é igual à de localizações presentes guardadas. Qualquer dado ausente ou diferente abre a pasta.
- Pasta aberta: listar só os UIDs a partir do último UIDNEXT. Se guardadas + novas não fecham com o total, comparar a lista inteira como antes, o que percebe remoções e registros que faltaram.
- Caixa de entrada primeiro, "Todos os e-mails" por último.

**Alternativa descartada.** CONDSTORE/QRESYNC: também traria mudanças de flags, mas exige guardar MODSEQ e tratar VANISHED; fica para a Fase 4, com a sincronização de flags.

**Consequência.** Flags alteradas em outro aparelho continuam sem ser atualizadas (já era assim).

**Evidência.** `only_a_provably_identical_mailbox_is_skipped` (10 casos); GreenMail `sync_opens_only_changed_mailboxes` (nova, removida, troca com a mesma contagem, localização perdida); servidor falso no formato do Gmail: sem novidade, 4 comandos e nenhuma pasta aberta.

### Continuação (2026-12-19): por que cada comando do Gmail levava 10 s
**Medido.** Na conta real, o login leva menos de 1 s e todo comando seguinte leva cerca de 10,2 s, seja LIST, CAPABILITY, EXAMINE ou SEARCH; o LOGOUT batia no nosso limite de 5 s. Enviar o comando inteiro ou em pedaços não muda nada (177 e 179 ms antes do login).

**Causa provável, não confirmada.** O Google publica um limite de [2.500 MB por dia de download por IMAP](https://knowledge.workspace.google.com/admin/gmail/gmail-bandwidth-limits). A primeira carga baixou 4.028 MB em 90 minutos, e o ritmo caiu de 1.295 para 83 mensagens a cada 10 minutos depois de uns 4 GB. Confirma-se se a demora sumir sozinha sem novos downloads grandes.

**Decisão.** Como o custo é por comando, pedir menos:
- `LIST ... RETURN (SPECIAL-USE STATUS (...))` traz pastas, papéis e estado de uma vez. Sem as extensões, ou se nenhuma pasta especial vier marcada, vale o caminho anterior.
- As extensões do servidor são lembradas enquanto o app está aberto.
- O LOGOUT espera no máximo 1 s.
- No Gmail, o resumo de "Todos os e-mails" difere da pasta aberta, e ela era reaberta sempre. Agora o resumo visto numa sincronização completa fica em memória: se vier idêntico e o que está guardado também for igual, a pasta é pulada. A conferência completa volta a cada abertura do app e a cada 6 h.

**Evidência.** `gmail_idle_sync_asks_once_and_opens_nothing`: sem novidade, 1 comando mais o LOGOUT (eram 4). `sync.log` ganhou `a_toa`, com a diferença numérica entre o resumo e a pasta aberta.

**Pendente.** A primeira carga de uma caixa grande ainda pode passar do limite diário.
