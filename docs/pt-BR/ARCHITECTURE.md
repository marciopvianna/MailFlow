<a href="../ARCHITECTURE.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="ARCHITECTURE.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Arquitetura

Monólito modular, local-first, offline-first, orientado a eventos. Sem servidor próprio. Status: confirmada no gate da Fase 0 (ADR 0001); Fase 1 implementada.

## Camadas
```mermaid
flowchart TD
    UI["Svelte 5 (apps/desktop/src)"] --> IPC["Tauri IPC: commands tipados + eventos compactos"]
    IPC --> APP["Application services (src-tauri)"]
    APP --> CORE["mailflow-core: entidades, DTOs, contratos, erros"]
    APP --> STOR["mailflow-storage: SQLite+FTS5, migrations, perfil, EML durável"]
    APP --> VAULT["mailflow-vault: cofre do SO"]
    APP --> ENG["mailflow-engine: sincronização e fila de envio"]
    ENG --> MAIL["mailflow-mail: TLS/IMAP/POP3/SMTP/MIME"]
    ENG --> STOR
    APP -.Fase 3.-> THREAD["mailflow-threading"]
    APP --> BACK["mailflow-backup"]
    APP -.Fase 5.-> SYNC["mailflow-sync"]
```
Linhas tracejadas: crates ainda não criados (criados apenas na fase em que ganham responsabilidade real).

## Fronteiras
- **UI** nunca acessa banco, filesystem de dados, credenciais ou rede de e-mail. Recebe DTOs mínimos e paginados.
- **Commands** validam entrada (limites de tamanho, cursores opacos) e retornam erros estáveis `{code, message, action}` sem conteúdo sensível.
- **Core** não depende de Tauri: é testável com `cargo test` puro e reutilizável no Android.
- **Storage** é o único que abre o SQLite (single writer + leitores; WAL em disco local).

## Fase 0 — o que existe
| Peça | Onde | Papel |
|---|---|---|
| `mailflow-core` | crates/mailflow-core | DTOs (`ConversationSummary`, `MessageItem`, `Folder`, `Invite`, `Page<T>`, `Settings`), cursor opaco |
| `mailflow-storage` | crates/mailflow-storage | schema + migrations, gerador sintético determinístico, consultas paginadas, FTS5 |
| App Tauri | apps/desktop/src-tauri | commands, estado (pool de conexão), diagnóstico de memória |
| UI | apps/desktop/src | layout aprovado, listas virtualizadas, Agenda, tema |

## Fase 1 — o que entrou
| Peça | Onde | Papel |
|---|---|---|
| perfil | `mailflow-storage/src/profile.rs` | pasta de dados, recusa de local inseguro, bloqueio de instância (ADR 0006) |
| EML durável | `mailflow-storage/src/eml.rs` | journal, publicação sem sobrescrever, recuperação (ADR 0007) |
| `mailflow-vault` | crates/mailflow-vault | cofre do SO via keyring-core (ADR 0008) |
| visualizador | `src-tauri/src/viewer.rs` | protocolo `mfview`, CSP de resposta (ADR 0009) |
| autoteste | `src-tauri/src/selftest.rs` | espião TCP + canário de IPC (só com `MAILFLOW_SELFTEST`) |

## Fase 2 — o que entrou (ADR 0010)
| Peça | Onde | Papel |
|---|---|---|
| modelo de conta | `mailflow-core/src/account.rs` | configuração validada e normalizada |
| `mailflow-mail` | crates/mailflow-mail | adaptadores de protocolo, sem banco |
| `mailflow-engine` | crates/mailflow-engine | sincronização idempotente, fila de envio, trait `Secrets` |
| repositório | `mailflow-storage/src/mail.rs` | contas, pastas, localizações, fila (schema v3) |
| commands | `src-tauri/src/mail_cmds.rs` | ponte UI ↔ engine ↔ cofre; laço de fundo a cada 60 s |

Commands: `mail_accounts`, `mail_certificate_probe`, `mail_account_check`, `mail_account_add`, `mail_account_update`, `mail_account_remove`, `mail_mailboxes`, `mail_sync`, `mail_send`, `mail_outgoing`, `mail_outgoing_decide`. Eventos (só contagens e códigos): `mail_sync_progress`, `mail_sync_done`, `mail_queue_done`, `mail_outgoing_recovered`, `mail_accounts_changed`. A senha só atravessa o IPC no cadastro e na troca, em direção ao cofre.

Commands novos da Fase 1: `app_info`, `storage_status`, `storage_set_location {path}`, `storage_reset_location`, `vault_status`, e os do autoteste (`selftest_info`, `selftest_canary`, `selftest_finish`; inertes sem `MAILFLOW_SELFTEST`).

Eventos: `storage_recovered` (contagens da recuperação, sem nomes de arquivo) e `storage_warning` (`recovery_failed`). A recuperação roda numa thread própria, fora da thread da janela.

## Contratos IPC (Fase 0)
| Command | Entrada | Saída |
|---|---|---|
| `conversations_list` | `{cursor?, filter, folder_id?, limit≤100}` | `Page<ConversationSummary>` |
| `messages_page` | `{conversation_id, before?, limit≤100}` | `Page<MessageItem>` (mais recentes primeiro) |
| `folders_list` / `folder_create` / `folder_rename` | — / `{name, parent_id?}` / `{id, name}` | `Folder[]` / `Folder` |
| `search` | `{query, cursor?, limit≤50}` | `Page<SearchHit>` |
| `invites_list` | `{month}` | `Invite[]` |
| `invite_respond` | `{invite_id, response}` | `Invite` (Fase 0: só altera o estado sintético; sem envio) |
| `settings_get` / `settings_update` | — / `Settings` | `Settings` |
| `dataset_info` | — | contagens e aviso "sintético" |

Eventos (Fase 0): nenhum além do ciclo de vida do Tauri. A partir da Fase 1: `conversation_updated`, `sync_status`, etc. (spec §14).

## Dados de execução
Ver docs/STORAGE.md (ordem de resolução da pasta, modo portátil, arquivos de controle).
