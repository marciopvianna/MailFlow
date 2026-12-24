# ADR 0019 — Ações no servidor: marcar, arquivar, Lixeira e restaurar

- **Status:** proposta, implementada (Fase 4, item 4.5, 2026-12-24). Testada com GreenMail 2.1.8; não testada em conta real nem pela janela do app.

## Contexto
Até aqui o MailFlow só lia o servidor (ADR 0010). O item 4.5 pede marcar como lida, arquivar, mover e excluir para a Lixeira, sem quebrar a prioridade 1: não perder e-mails.

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Quando executar | na hora, com a janela esperando; **fila no banco** | Fila: funciona sem rede e sobrevive a fechar o app |
| Como mover | COPY + `\Deleted` + EXPUNGE; **UID MOVE (RFC 6851)** | Só MOVE. Sem ele a ação é recusada, porque EXPUNGE pode apagar mensagens de terceiros |
| Desfazer | mover de volta (o UID muda); **esperar 10 s antes de enviar** | Espera. Depois disso, "Voltar à Caixa de entrada" na pasta Lixeira |
| Abrir marca como lida | automático; **só pelo menu** | Só pelo menu, até o usuário decidir |

## Decisão
- Tabela `server_actions` (migration 0013): uma linha por alvo exato (pasta, UIDVALIDITY, UID).
- Comandos de escrita no código: `UID STORE ±FLAGS.SILENT (\Seen)` e `UID MOVE`. Não há EXPUNGE, CLOSE, DELETE nem `\Deleted`. A sincronização continua com `EXAMINE`.
- UIDVALIDITY diferente: a ação falha (`stale_target`) e a tela volta atrás.
- Lixeira exige o `.eml` local íntegro, com hash conferido, porque muitos servidores esvaziam a Lixeira sozinhos.
- Queda de conexão devolve a ação para a fila, com espera de 60 s × 2ⁿ até 1 h. Na repetição confere-se antes se o UID ainda está na pasta.
- Gmail: um comando por mensagem (X-GM-MSGID), não por marcador. Arquivar é mover da Caixa de entrada para "Todos os e-mails".
- Conta POP3: recusada com explicação.
- Backup restaurado: ações pendentes viram canceladas.
- **Correção junto:** "só em Spam ou Lixeira" passa a olhar onde a mensagem está agora. Antes contava pastas de onde ela já tinha saído, e uma conversa apagada continuava na lista.

## Consequências e limites
- Arquivar tira da Caixa de entrada, mas a conversa continua em Conversas, que mostra tudo.
- Marcas mudadas em outro aparelho ainda não chegam aqui (item 4.10).
- Restaurar leva tudo para a Caixa de entrada, inclusive mensagens enviadas.
- Servidor que não informa qual pasta é a Lixeira ou o Arquivo: ação recusada.

## Evidência
- GreenMail: `actions_touch_only_the_chosen_message_and_can_be_undone` e `actions_never_guess_the_target` (vizinha intacta, desfazer, restaurar, UIDVALIDITY trocada, MOVE repetido, `.eml` estragado, senha errada). Motor: 17/17; protocolo: 5/5.
- Unitários: regras do Gmail, decisão nova no lugar da pendente, retomada após queda. Backup: `restored_server_actions_never_run`.
- Cópia do banco real (só contagens): 14.673 mensagens, 0 mudanças de visibilidade; consulta do agrupamento de 235 para 247 ms (mediana de 5).
- **Não testado:** Gmail real, a janela do app e a memória com a mudança.
