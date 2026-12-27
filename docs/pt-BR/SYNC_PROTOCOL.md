<a href="../SYNC_PROTOCOL.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="SYNC_PROTOCOL.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Protocolo de sincronização entre dispositivos

Status: implementado (formato 1), decisões no [ADR 0026](adr/0026-device-sync.md). Regras normativas: spec §11.

## Lugar comum
```text
MailFlow-sync/<sync-id>/
  sync.json                             marcador em claro: formato, id, data
  key-check.age                         o id, criptografado: confere a chave
  events/<dispositivo>_<de>_<até>.age   lotes de eventos
  packs/<sha256>.tar.zst.age            mensagens, no formato dos pacotes do backup
```
- Cada dispositivo só grava e só remove arquivos próprios. O SQLite nunca sai do computador.
- `.age` = `age(zstd(conteúdo))`, com chave pós-quântica própria da sincronização. A chave pública não aparece em lugar nenhum: só quem tem a chave escreve algo que abra.
- O lote repete por dentro o id, o dispositivo e a faixa: um arquivo renomeado é recusado.

## Evento
`schema_version, event_id (UUIDv7), device_id, device_sequence, event_type, entity_id, logical_clock, occurred_at, payload`. `occurred_at` é informativo.

| Tipo | Item | Valor |
|---|---|---|
| `folder.changed` | id da pasta | `name`, `parent`; ou `deleted`, `merged_into` |
| `conversation.pinned`, `.follow_up` | conta e Message-ID mais antigo | `on` |
| `conversation.folder` / `.archived` | idem | `folder` / `through` |
| `message.read` (só POP3) | conta e SHA-256 | `on` |
| `draft.changed` | id do rascunho | campos, `vv`; ou `deleted` |
| `image_sender.changed` | endereço | `on` |
| `pop3.receiver` | conta | `device` |
| `device.changed` | dispositivo | `name`, `platform`, `revoked` |
| `message.stored` | conta e SHA-256 | `uidl`, `source`, `in_sent`, `size`, `pack`, `raw` |

A conta é um hash de protocolo, servidor e usuário, igual em todos sem expor o endereço.

## Conflitos
- Vale a maior versão `(relógio lógico, dispositivo)`, nunca o horário.
- Pasta e rascunho apagados não voltam. Pasta apagada solta as conversas.
- Mesma pasta criada em dois lugares: fica a de menor id, com o conteúdo das duas.
- Rascunho com versões que não se conheciam (`vv`): os dois textos ficam, com id derivado do evento, igual em todos.
- Valor que chega antes do que ele descreve (conversa, pasta) espera, e nunca é lido como mudança local.

## Rodada
1. Confere o marcador. Lugar vazio ou de outra sincronização: para.
2. Lê os lotes de cada dispositivo a partir do cursor. Buraco na numeração: espera. Valores, cursor e efeito na tela saem na mesma transação.
3. Se foi retirado, para sem publicar.
4. Traz as mensagens anunciadas, conferindo o SHA-256.
5. Compara a tela com os valores vigentes e põe as diferenças na fila, na mesma transação. Quem entra só publica depois da primeira leitura completa.
6. Publica a fila; depois os pacotes de mensagens, anunciados só após conferidos no destino.
7. Com 64 lotes próprios, publica um com o que ainda vale e remove os antigos.

Cada passo pode ser interrompido e repetido.
