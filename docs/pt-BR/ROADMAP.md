<a href="../ROADMAP.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="ROADMAP.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Roadmap

| Fase | Escopo | Gate de saída | Estado |
|---|---|---|---|
| 0 — Viabilidade | Tauri+Svelte, layout aprovado, listas virtualizadas, Agenda (sintética), SQLite/FTS5 sintético, benchmark Windows | Medições + ADR 0001 confirmado ou decisão pendente | **concluída, gate aprovado pelo usuário em 2026-12-18** (ver PERFORMANCE.md) |
| 1 — Fundação | IPC/eventos, design system completo, config, caminho de dados/portátil, cofre, storage EML durável, migrations, testes de contraste | UI navegável, arquivos duráveis, isolamento testado | **concluída, gate aprovado pelo usuário em 2026-12-18** (ver BACKLOG.md §Fase 1) |
| 2 — Mail Core | IMAP/POP3/SMTP, MIME, OAuth/credenciais, sync incremental, fila de envio | Receber/enviar real em conta de teste sem perda/duplicação | **concluída, gate aprovado pelo usuário em 2026-12-18** (GreenMail e conta Gmail real; ADR 0010) |
| 3 — Conversas | Thread engine, composer, anexos, responder/encaminhar, busca, pastas, drag/drop, filtros, **convites .ics + Agenda real + REPLY** | Experiência conversacional com dados reais de teste | **concluída, gate aprovado pelo usuário em 2026-12-19** (ver BACKLOG.md §Fase 3) |
| 4 — Proteção | Backup local/Drive, criptografia, restore, importação EML/MBOX/Thunderbird, retenção | Restore provado; remoção condicionada testada | **implementada; gate não aprovado.** Backup, restauração, importação, ações no servidor, Drive, retenção e exportação (ADRs 0017 a 0023). Faltam os testes com contas reais |
| 5 — Sync | Eventos, conflitos, snapshots, Drive sync, principal POP3 | Convergência entre 2 desktops | **implementada; gate não aprovado** (ADR 0026). Convergência provada com dispositivos simulados e duas janelas no mesmo computador; faltam dois computadores e o Drive real |
| 6 — Android | Build mobile, UI própria, background, cofre | Windows/Linux ↔ Android | **implementada; gate não aprovado** (ADRs 0024 e 0027). Testada só no emulador; importar e exportar não existem no celular |
| 7 — Release | Assinatura, instaladores, portátil, atualização, a11y, idiomas, benchmarks finais | Build validado + limitações | **implementada, menos a assinatura do Windows; gate não aprovado** (ADRs 0028 e 0029). A assinatura depende de comprar um certificado |

**Autorização de 2026-12-26:** o usuário pediu para concluir as fases em aberto e publicar uma versão sem esperar os gates, com os testes registrados em [PENDING_TESTS.md](PENDING_TESTS.md). Os gates das Fases 4 a 7 fecham quando esses testes forem feitos e aprovados por ele.

Fases 1–4 = MVP desktop. Nenhuma fase começa sem o gate anterior aprovado pelo usuário.
