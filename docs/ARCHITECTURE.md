# Arquitetura

Monólito modular, local-first, offline-first, orientado a eventos. Sem servidor próprio. Status: **proposta** até o gate da Fase 0 (ADR 0001).

## Camadas
```mermaid
flowchart TD
    UI["Svelte 5 (apps/desktop/src)"] --> IPC["Tauri IPC: commands tipados + eventos compactos"]
    IPC --> APP["Application services (src-tauri)"]
    APP --> CORE["mailflow-core: entidades, DTOs, contratos, erros"]
    APP --> STOR["mailflow-storage: SQLite+FTS5, migrations, (EML na Fase 1)"]
    APP -.Fase 2.-> MAIL["mailflow-mail: IMAP/POP3/SMTP/MIME"]
    APP -.Fase 3.-> THREAD["mailflow-threading"]
    APP -.Fase 4.-> BACK["mailflow-backup"]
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
`%LOCALAPPDATA%\MailFlow-dev\` na Fase 0 (banco sintético). Caminho configurável e modo portátil a partir da Fase 1 (docs/STORAGE.md).
