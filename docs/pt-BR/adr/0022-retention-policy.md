<a href="../../adr/0022-retention-policy.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0022-retention-policy.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0022 — Política de retenção: remover do servidor com backup provado

- **Status:** aceita, implementada (Fase 4, item 4.6). **Testada só no GreenMail e num servidor falso.** Nenhuma conta real foi usada. Bloqueada no Gmail.

## Contexto
A spec §9 pede uma política por conta: manter no servidor (padrão), remover após um prazo ou guardar só localmente. É a primeira função do MailFlow que apaga algo de forma definitiva, e a prioridade 1 do projeto é não perder e-mails.

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Sem backup | permitir com consentimento extra (spec §9); **não oferecer** | Não oferecer. Mais restritivo que a spec: um defeito ou um disco quebrado levaria a única cópia. Pode ser revisto |
| "Verificado e recuperável" | confiar no registro local; conferir tamanho no destino; **ler a cópia de volta** | Ler: o pacote é aberto com a chave do cofre e o hash de cada mensagem é conferido na mesma rodada da remoção |
| Comando IMAP | `EXPUNGE`; mover para a Lixeira; **`UID EXPUNGE`** | `UID EXPUNGE` (RFC 4315), só com a lista exata. Sem UIDPLUS, bloqueia |
| Gmail | tratar como IMAP comum; mover para a Lixeira; **bloquear** | Bloquear: o efeito de apagar depende de uma opção da conta, e o GreenMail não simula isso |
| Contagem do prazo | data da mensagem; **quando foi guardada aqui** | Guardada aqui: não depende de cabeçalho forjável e vale igual no POP3 |

## Decisão
**Ligar** exige backup concluído em outro disco ou no Google Drive, chave confirmada e no cofre, e uma confirmação na tela que mostra quantas mensagens o prazo alcança. Prazos: 30, 90, 180 e 365 dias, ou "só neste computador" (0). A primeira remoção só acontece um dia depois; encurtar o prazo recomeça essa espera.

**Ficam sempre no servidor:** não lidas, com estrela, rascunhos, Lixeira, Spam, mensagens que outro programa marcou como apagadas e as que têm ação do usuário na fila.

**Cada rodada** (uma por hora, até 200 mensagens e 4 pacotes):
1. Sincroniza. Qualquer erro encerra a rodada.
2. Escolhe as mensagens com cópia num ponto de restauração concluído.
3. Lê as cópias de volta. Pacote danificado marca o backup com erro e nada sai.
4. Relê a política e confere o hash do `.eml` local.
5. No servidor: UIDVALIDITY igual, marcas de agora e mesmo tamanho; se o tamanho divergir, compara os bytes. No POP3, UIDL confiável.
6. Grava a autorização em `retention_removals`, sem conteúdo.
7. IMAP: `\Deleted` e `UID EXPUNGE` nos UIDs exatos. POP3: `DELE` e `QUIT` com resposta.
8. Pergunta ao servidor o que saiu. O que ficou perde a marca `\Deleted`.

**Queda no meio:** a autorização fica "em andamento", e a próxima rodada confere no servidor antes de qualquer outra coisa, mesmo com a política já desligada.

**Aqui nada muda:** a mensagem continua na conversa, na busca e na pasta em que estava (`retired_at`).

**Desligam a política:** desconectar a conta, trocar servidor, usuário ou protocolo, e restaurar um backup. Um perfil restaurado nunca remove sozinho.

## Consequências
- Com o Google Drive, cada rodada com remoções baixa até 4 pacotes (cerca de 32 MB cada).
- Uma mensagem recusada por alguma conferência só é reavaliada depois de uma semana.
- "Marcar como não lida" não tem efeito numa mensagem que já saiu do servidor.
- "Mesmo disco" compara a letra da unidade no Windows: duas partições do mesmo disco passam por discos diferentes.

## Evidência
- `crates/mailflow-engine/tests/greenmail.rs` (`retention_*`), com backup de verdade em pasta: só o alvo sai; a mensagem que outro programa marcou como apagada continua; estrela posta depois da sincronização segura a mensagem; cópia do backup ou local danificada segura; política desligada depois do plano vale; pasta renumerada não é tocada; queda no meio é resolvida nos dois sentidos; POP3 apaga só o que tem cópia.
- Servidor falso sem UIDPLUS e servidor falso com extensões do Gmail: nenhum `STORE`, `MOVE` ou `EXPUNGE` enviado.
- `mailflow-storage` (`retention.rs`): cada condição, sozinha, impede a escolha.
- **Não testado:** provedor real, Gmail, prova pelo Google Drive real, duração em caixas grandes.
