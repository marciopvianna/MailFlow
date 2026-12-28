<a href="../../adr/0019-server-actions.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0019-server-actions.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0019 — Ações no servidor: marcar, arquivar, Lixeira e restaurar

- **Status:** aceita (decisões do usuário em 2026-12-24), implementada (Fase 4, itens 4.5 e 4.10). Testada com GreenMail 2.1.8 e na janela do app com conta fictícia; não testada em conta real.

## Contexto
Até aqui o MailFlow só lia o servidor (ADR 0010). O item 4.5 pede marcar como lida, arquivar, mover e excluir para a Lixeira, sem quebrar a prioridade 1: não perder e-mails.

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Quando executar | na hora, com a janela esperando; **fila no banco** | Fila: funciona sem rede e sobrevive a fechar o app |
| Como mover | COPY + `\Deleted` + EXPUNGE; **UID MOVE (RFC 6851)** | Só MOVE. Sem ele a ação é recusada, porque EXPUNGE pode apagar mensagens de terceiros |
| Desfazer | mover de volta (o UID muda); **esperar 10 s antes de enviar** | Espera. Depois disso, "Voltar à Caixa de entrada" na pasta Lixeira |
| Abrir marca como lida | **automático**; só pelo menu | Automático, também no servidor (decisão do usuário) |
| Arquivar na lista | esconder pelo estado do servidor; **marca do app** | Marca do app. Pelo estado do servidor, cerca de 8.500 das 9.493 conversas reais sumiriam de uma vez |
| Marcas mudadas em outro aparelho | reler tudo; **CONDSTORE** | CONDSTORE; sem ele, só as últimas 500 da Caixa de entrada |

## Decisão
- Tabela `server_actions` (migration 0013): uma linha por alvo exato (pasta, UIDVALIDITY, UID).
- Comandos de escrita no código: `UID STORE ±FLAGS.SILENT (\Seen)` e `UID MOVE`. Não há EXPUNGE, CLOSE, DELETE nem `\Deleted`. A sincronização continua com `EXAMINE`.
- UIDVALIDITY diferente: a ação falha (`stale_target`) e a tela volta atrás.
- Lixeira exige o `.eml` local íntegro, com hash conferido, porque muitos servidores esvaziam a Lixeira sozinhos.
- Queda de conexão devolve a ação para a fila, com espera de 60 s × 2ⁿ até 1 h. Na repetição confere-se antes se o UID ainda está na pasta.
- Gmail: um comando por mensagem (X-GM-MSGID), não por marcador. Arquivar é mover da Caixa de entrada para "Todos os e-mails".
- Conta POP3: recusada com explicação.
- Backup restaurado: ações pendentes viram canceladas.
- **Arquivar tira da lista** (`archived_through`, migration 0014). A conversa segue nas pastas, na busca e no filtro "Arquivadas", e volta sozinha quando chega mensagem nova.
- **Excluir uma mensagem** ("..." da mensagem) usa a mesma fila; a conversa só some quando não resta nenhuma mensagem fora da Lixeira.
- **Marcas de fora (4.10):** cada pasta guarda o `HIGHESTMODSEQ` e pede só o que mudou. Mudança local ainda na fila vence a do servidor. No Gmail lê-se só "Todos os e-mails"; Gmail sem CONDSTORE: nada é lido.
- Voltar da Lixeira no Gmail usa também `UID COPY` para repor o marcador da Caixa de entrada.
- **Correção junto:** "só em Spam ou Lixeira" passa a olhar onde a mensagem está agora. Antes contava pastas de onde ela já tinha saído, e uma conversa apagada continuava na lista.

## Consequências e limites
- Arquivar em outro aparelho não esconde a conversa aqui.
- Mensagens de conta POP3 ou importadas não podem ser movidas nem excluídas no servidor. Marcar como lida em conta POP3 vale só no MailFlow.
- Restaurar leva tudo para a Caixa de entrada, inclusive mensagens enviadas.
- Servidor que não informa qual pasta é a Lixeira ou o Arquivo (SPECIAL-USE): ação recusada, com aviso. Falta deixar o usuário indicar a pasta (backlog 4.11).

## Evidência
- GreenMail: `actions_touch_only_the_chosen_message_and_can_be_undone` e `actions_never_guess_the_target` (vizinha intacta, desfazer, restaurar, UIDVALIDITY trocada, MOVE repetido, `.eml` estragado, senha errada). Marcas com e sem CONDSTORE, excluir uma mensagem e arquivar têm testes próprios. Motor: 21/21; protocolo: 5/5.
- Unitários: regras do Gmail, decisão nova no lugar da pendente, retomada após queda. Backup: `restored_server_actions_never_run`.
- Cópia do banco real (só contagens): 14.673 mensagens, 0 mudanças de visibilidade; consulta do agrupamento de 235 para 247 ms (mediana de 5). Migrations 13 e 14: 7 ms, `quick_check` ok. Lista 0,18 ms antes e depois; "Arquivadas" 8,43 ms; conferir marcas de 14.658 mensagens 119 ms.
- Janela do app (compilação de desenvolvimento, GreenMail, conta fictícia): abrir marca como lida; arquivar e desfazer; excluir uma mensagem, desfazer e excluir de vez, com a mensagem conferida na Lixeira do servidor. O GreenMail não anuncia a Lixeira, então o papel da pasta foi fixado no banco de teste; sem isso, a recusa com aviso apareceu como previsto.
- **Não testado:** Gmail real (nenhuma escrita foi feita nele) e a memória com a mudança.

## Adendo (2026-12-26): estrela e mover para uma pasta do servidor
- Estrela é `\Flagged`, pela mesma fila. Marcar põe a estrela na mensagem mais recente; tirar limpa a conversa toda. Estrela e lida não se cancelam entre si.
- Mover para uma pasta: o usuário escolhe na lista das pastas da própria conta e tem 10 s para desfazer. No Gmail os outros marcadores ficam.
- Evidência: GreenMail `star_and_move_to_a_server_folder`; unitário `gmail_move_keeps_other_labels_and_star_does_not_cancel_read`. **Não testado** no Gmail real.

## Adendo (2026-12-28): várias conversas de uma vez
- A mesma fila e os mesmos alvos exatos, um lote por conversa. Uma falha não impede as outras, e a contagem aparece.
- Enquanto a seleção entra na fila, nada sai (`not_before` uma hora à frente). Os 10 segundos para desfazer começam com tudo pronto, e desfazer vale para a seleção inteira.
- "Todas" usa os números da lista em uso, até 5.000, inclusive conversas ainda não carregadas na tela. Excluir mais de uma pergunta antes.
- Cada comando IMAP leva no máximo 200 mensagens.
- Evidência: teste com GreenMail (`bulk_actions_reach_every_selected_conversation_and_can_be_undone`) e o app de release no Windows com 1.500 conversas fictícias: marcar levou 2,3 s e excluir 3,3 s até a lista mudar; desfazer trouxe todas de volta; passado o prazo, o servidor tinha o mesmo que o app. Sem teste com contas reais.
