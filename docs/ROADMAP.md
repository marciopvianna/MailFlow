# Roadmap

| Fase | Escopo | Gate de saída | Estado |
|---|---|---|---|
| 0 — Viabilidade | Tauri+Svelte, layout aprovado, listas virtualizadas, Agenda (sintética), SQLite/FTS5 sintético, benchmark Windows | Medições + ADR 0001 confirmado ou decisão pendente | **concluída, gate aprovado pelo usuário em 2026-12-18** (ver PERFORMANCE.md) |
| 1 — Fundação | IPC/eventos, design system completo, config, caminho de dados/portátil, cofre, storage EML durável, migrations, testes de contraste | UI navegável, arquivos duráveis, isolamento testado | **concluída, gate aprovado pelo usuário em 2026-12-18** (ver BACKLOG.md §Fase 1) |
| 2 — Mail Core | IMAP/POP3/SMTP, MIME, OAuth/credenciais, sync incremental, fila de envio | Receber/enviar real em conta de teste sem perda/duplicação | **concluída, gate aprovado pelo usuário em 2026-12-18** (GreenMail e conta Gmail real; ADR 0010) |
| 3 — Conversas | Thread engine, composer, anexos, responder/encaminhar, busca, pastas, drag/drop, filtros, **convites .ics + Agenda real + REPLY** | Experiência conversacional com dados reais de teste | **concluída, gate aprovado pelo usuário em 2026-12-19** (ver BACKLOG.md §Fase 3) |
| 4 — Proteção | Backup local/Drive, criptografia, restore, importação EML/MBOX/Thunderbird, retenção | Restore provado; remoção condicionada testada | **em andamento**: backup local e restauração (ADR 0017) e importação de EML, MBOX e Thunderbird (ADR 0018) feitos; ações no servidor (ADR 0019) e Google Drive (ADR 0021) implementados, sem validação em conta real; retenção (ADR 0022) testada só no GreenMail; exportação e restauração em parte (ADR 0023) feitas. Gate ainda não aprovado |
| 5 — Sync | Eventos, conflitos, snapshots, Drive sync, principal POP3 | Convergência entre 2 desktops | — |
| 6 — Android | Build mobile, UI própria, background, cofre | Windows/Linux ↔ Android | Prévia em APK adiantada a pedido (ADR 0024); faltam backup, sincronização com o app fechado e uso no aparelho real |
| 7 — Release | Assinatura, instaladores, portátil, atualização, a11y, benchmarks finais | Build validado + limitações | Pacotes 0.1.0 adiantados a pedido, sem assinatura (ADR 0024) |

Fases 1–4 = MVP desktop. Nenhuma fase começa sem o gate anterior aprovado pelo usuário.
