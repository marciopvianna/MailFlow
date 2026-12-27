<a href="../DATABASE.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="DATABASE.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Banco de dados (SQLite + FTS5)

Configuração: `journal_mode=WAL`, `foreign_keys=ON`, `synchronous=NORMAL`, `busy_timeout=5000`, um writer. Migrations versionadas em `crates/mailflow-storage/migrations/NNNN_*.sql`, aplicadas em transação e registradas em `schema_migrations`.

## Esquema da Fase 0 (implementado)
| Tabela | Colunas principais | Observações |
|---|---|---|
| `accounts` | id, name, address, color | sintéticas |
| `folders` | id, parent_id, name, kind (`local`/`imap`), position | hierarquia |
| `conversations` | id, account_id, title, last_at, last_preview, unread, pinned, follow_up, has_attachment, folder_id, msg_count | projeção para a lista |
| `messages` | id, conversation_id, account_id, sender, is_sent, sent_at, body_text, has_attachment, attachment_name, attachment_size | `body_text` só na Fase 0 (texto sintético). Na Fase 1 o corpo vem do `.eml` e só o texto indexável fica no FTS |
| `invites` | id, conversation_id, message_id, title, starts_at, ends_at, location, organizer, attendees, my_response | projeção dos convites; ver esquema v9 |
| `settings` | key, value | tema, densidade, faixa recolhida |
| `messages_fts` | FTS5(subject, sender, body) `content=''`… | ver abaixo |

### Índices (por consulta real)
- Lista: `conversations(last_at DESC, id DESC)` e `(folder_id, last_at DESC, id DESC)`; filtro de não lidas usa índice parcial `WHERE unread > 0`.
- Timeline: `messages(conversation_id, sent_at DESC, id DESC)`.
- Agenda: `invites(starts_at)`.

### Paginação
Cursor opaco = base64 de `(last_at, id)` (keyset). Nunca `OFFSET`.

### FTS5
`messages_fts(title, sender, body, tokenize='unicode61 remove_diacritics 2')`, external content sobre `messages` (rowid = `messages.rowid`). Busca por prefixo com `*`; ranking `bm25`.

## Esquema v2 (Fase 1, migration `0002_eml_storage.sql`)
| Tabela | Colunas | Observações |
|---|---|---|
| `eml_objects` | id (UUID = nome do arquivo), account_key (UUID), rel_path (único), sha256, size, availability (`complete`/`missing`), stored_at | único em (account_key, sha256): deduplicação |
| `storage_journal` | id, account_key, tmp_path, final_path, state (`writing`/`synced`), sha256, size, created_at | linha existe só durante uma escrita; ver docs/STORAGE.md |

`eml_objects` ainda não se liga a `messages` (sintética). A ligação vem na Fase 3 (conversas reais).

## Esquema v3 (Fase 2, migration `0003_mail_core.sql`)
| Tabela | Colunas principais | Observações |
|---|---|---|
| `mail_accounts` | id, settings_json, enabled, created_at, removed_at, last_sync_at, last_error, pop3_uidl_reliable | senha nunca aqui (cofre); remover só preenche `removed_at`; `last_error` é código estável |
| `mailboxes` | id, account_id, name, delimiter, role, selectable, sync_enabled, uid_validity, uid_next, present, last_sync_at | único em (account_id, name); pasta que some fica `present=0` |
| `message_locations` | (mailbox_id, uid_validity, uid) PK, eml_id, flags, internal_date, first_seen_at, remote_state | `WITHOUT ROWID`; `gone` só registra, nada local é apagado |
| `pop3_messages` | (account_id, uidl) PK, eml_id, first_seen_at, remote_state | `WITHOUT ROWID` |
| `mail_messages` | eml_id PK, account_id, message_id, in_reply_to, subject, from_addr, from_name, sent_date, has_attachments | resumo reprocessável a partir do `.eml` (base da Fase 3) |
| `outgoing_queue` | id, account_id, eml_id, envelope_json, state, attempts, next_attempt_at, last_error, last_code, sent_copy | estados `queued/sending/accepted/failed/uncertain/cancelled` |

Chaves estrangeiras para `eml_objects` usam `ON UPDATE CASCADE`: quando um gêmeo corrompido é substituído, o id do objeto muda e as referências acompanham.

## Esquema v6 (Fase 3, migration `0006_image_senders.sql`)
- `image_senders(address COLLATE NOCASE PRIMARY KEY, added_at)`: remetentes cujas imagens externas o usuário mandou sempre carregar ("Sempre carregar deste remetente"). Só o endereço e a data.

## Esquema v7 (Fase 3, migration `0007_hidden_conversations.sql`)
- `conversations.hidden` (0/1): 1 quando todas as mensagens da conversa estão só no Spam ou na Lixeira. Fica fora da lista padrão e da busca; aparece ao filtrar pela pasta do servidor. Índice `conversations_visible(hidden, last_at DESC, id DESC)`.
- O filtro por pasta do servidor usa `message_locations` (`mailbox_id`, `remote_state = 'present'`) ligada a `messages.eml_id`; "Com estrela" (virtual no Gmail, não sincronizada) usa o bit 4 de `message_locations.flags` em qualquer pasta da conta.

## Esquema v8 (Fase 3, migration `0008_search.sql`)
- `messages_fts(title, sender, recipients, files, body)`, sem cópia do conteúdo (`content = ''`, `contentless_delete = 1`). `title` = assunto da própria mensagem; `sender` e `recipients` = nomes e endereços; `files` = nomes de até 100 anexos; `body` = até 64 KiB de texto.
- A migration descarta e recria só o índice, que é derivado dos `.eml`. As mensagens reais voltam a `indexed = 0` e são reindexadas na abertura do app.

## Esquema v9 (Fase 3, migration `0009_calendar.sql`)
- `calendar_parts(eml_id PK, account_id, method, uid, event_json, reply_name, reply_status)`: o calendário de cada `.eml`, reprocessável. `reply_*` só em respostas.
- `invites` passa a ser projeção, uma linha por mensagem com convite, com `is_current`, `cancelled`, `all_day`, `recurrence`, `zone_assumed` e `reply_to`. A Agenda lê só `is_current = 1`. Regras no ADR 0014.
- `mail_messages` com versão de extração menor que 3 é relida uma vez a partir dos `.eml`.

## Esquema v10 (Fase 3, migration `0010_drafts_contacts.sql`)
- `drafts(id PK, account_id, eml_id, mode, to_text, cc_text, bcc_text, subject, body, include_original, attachments_json, updated_at)`: rascunhos locais. `attachments_json` guarda caminho, nome e tamanho, nunca os bytes. Regras no ADR 0015.
- `contacts(address PK, name, sort_key, search_key, sent_to, received, last_at)`: projeção refeita após cada organização (ADR 0016).

## Esquema v11 (Fase 4, migration `0011_backup.sql`)
- `backup_targets(id, kind, path, frequency, key_confirmed_at, last_ok_at, last_attempt_at, last_error, last_problems, last_verified_at, removed_at…)`: destino em uso; parar de usar só preenche `removed_at`. Nenhuma chave no banco.
- `backup_packs(target_id, name, size, raw_size)`, `backup_objects(target_id, sha256, pack)` e `backup_snapshots(target_id, name, created_at, objects)`: o que já está no destino. Não vão na cópia do banco; a restauração os refaz a partir do manifesto.

## Esquema v12 (Fase 4, migration `0012_import.sql`)

- `mail_accounts.local`: 1 na conta sem servidor que guarda importados. `mail_accounts()` não a devolve: ela não sincroniza nem envia.
- `imported_messages`: mensagens vindas de arquivo, com a pasta de origem e a pasta do MailFlow pedida (`NULL` depois de aplicada). Contam como lidas. Ver [ADR 0018](adr/0018-file-import.md).
- `settings` (`ui`) guarda também o filtro, a conta e as pastas em uso na lista; o que não existe mais é ignorado na leitura.

## Esquema v13 (Fase 4, migration `0013_server_actions.sql`)
- `server_actions(batch, account_id, mailbox_id, uid_validity, uid, eml_id, op, target_mailbox_id, state, attempts, not_before, last_error…)`: fila de marcar e mover no servidor. Regras no [ADR 0019](adr/0019-server-actions.md).

## Esquema v14 (Fase 4, migration `0014_archive_flags.sql`)
- `conversations.archived_through`: arquivada até essa data; atividade mais nova traz a conversa de volta. Só afeta a lista geral e a contagem de não lidas.
- `mailboxes.modseq`: último `HIGHESTMODSEQ` lido, para buscar só as marcas que mudaram.

## Esquema v15 (Fase 4, migration `0015_retention.sql`)
- `mail_accounts.retention_days` (`NULL` = manter no servidor), `retention_since`, `retention_checked_at`, `retention_error`.
- `message_locations.retired_at` e `pop3_messages.retired_at`: saiu do servidor pela política. A mensagem continua na pasta para filtros e busca.
- `retention_removals`: autorização e resultado de cada remoção (`running`, `done`, `kept`, `uncertain`), sem conteúdo. Regras no [ADR 0022](adr/0022-retention-policy.md).

## Esquema v16 (Fase 4, migration `0016_folder_roles.sql`)
- `mailboxes.user_role`: pasta indicada pelo usuário como Lixeira ou Arquivo; vale só onde o servidor não informa. Quem age lê `role`, reposto a cada listagem.
- `conversations.hidden` é máscara: 1 = só Spam ou Lixeira; 2 = conta fora da lista; 0 = visível. Ver [ADR 0025](adr/0025-stored-accounts-and-chosen-folders.md).

## Esquema v17 (Fase 4, migration `0017_stars_pop3_counter.sql`)
- `server_actions.op` aceita também `star`, `unstar` e mover para uma pasta escolhida.
- `pop3_messages.seen`: lida ou não lida, só local, porque POP3 não tem marcas.
- `calendar_parts` guarda propostas de outro horário (`counter`, `counter_start`, `counter_all_day`).

## Esquema v18 (Fase 5, migration `0018_sync.sql`)
- `folders.sync_id`: identidade da pasta igual em todos os dispositivos.
- `sync_state` (uma linha), `sync_registers(type, entity, versão, payload, applied)`, `sync_outbox` e `sync_cursors`. Regras no [ADR 0026](adr/0026-device-sync.md).

## Esquema alvo (Fases 2–5, proposta)
identities, account_capabilities, folders, folder_mappings, conversations, conversation_folders, conversation_members, messages (hash, eml_relative_path, size, availability, flags), message_locations (mailbox, uidvalidity, uid, flags, provider ids), message_recipients, attachments, contacts, tags, notes, drafts, sync_state, operation_queue, outgoing_queue, storage_journal, devices, sync_events, sync_cursors, sync_conflicts, tombstones, backup_jobs, backup_objects, backup_manifests, settings, messages_fts. Convites: feitos no esquema v9.

Recuperação do índice a partir dos `.eml` e restauração via SQLite Backup API: Fase 1/4.
