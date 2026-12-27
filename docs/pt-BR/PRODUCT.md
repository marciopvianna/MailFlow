<a href="../PRODUCT.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="PRODUCT.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# MailFlow — Produto (PRD)

**Posicionamento:** Seus e-mails. Suas conversas. Seus dados.
Cliente de e-mail leve, local-first, que apresenta recebidos e enviados como conversas, preservando cada mensagem como `.eml` original e acessível fora do app.

## Personas e cenários
| Persona | Cenário principal | O que importa |
|---|---|---|
| Profissional autônomo/consultor | Acompanha projetos e clientes por e-mail em 2–3 contas | Ver o histórico de um assunto como conversa; pastas por cliente; não perder nada |
| Usuário com POP3 legado | Provedor com caixa pequena; precisa baixar e apagar do servidor | Retenção segura, backup verificado antes de apagar |
| Pessoa preocupada com privacidade | Quer os e-mails em arquivos próprios, sem nuvem obrigatória | `.eml` portáteis, sem telemetria, bloqueio de rastreadores |
| Usuário em notebook modesto | Cliente pesado consome RAM demais | ≤ 150 MB em uso normal, início < 2 s |

## Requisitos (resumo; detalhes na spec)
- Conversas unificadas de várias contas, sem misturar identidades.
- Barra lateral: Conversas, Contatos, Agenda, pastas personalizadas, Configurações/Contas, indicador de sync. Caixas clássicas só em filtros/menus.
- Linha do tempo: recebidas à esquerda, enviadas à direita, anexos como cartões, citações colapsadas só na apresentação.
- Composer em linha; Enter = nova linha; Ctrl+Enter envia (configurável).
- IMAP e POP3 + SMTP; OAuth quando exigido; credenciais no cofre do SO.
- `.eml` completos e imutáveis; exportação/importação não destrutiva.
- Busca FTS5 offline.
- Backup local e Google Drive (verificado e restaurável); sync entre dispositivos separado do backup.
- Temas claro/escuro/sistema; densidade, fonte e movimento configuráveis.
- **Agenda de convites (ADR 0004):** reuniões recebidas por e-mail (`text/calendar`/.ics) em lista ou calendário mensal, com cartão de convite na conversa e respostas Aceitar/Talvez/Recusar enviadas como iTIP REPLY.

## Não objetivos do MVP
Calendário completo (CalDAV, criação de eventos, lembretes no SO), reuniões/videochamada, chat proprietário, colaboração em tempo real, IA local, servidor MailFlow Cloud, iOS, automações empresariais extensas, integração Teams.

> Revisão registrada: a spec original listava "calendário completo" como não objetivo. A Agenda de convites é um subconjunto restrito (somente convites recebidos por e-mail e respostas a eles), aprovado pelo usuário em 2026-12-18 — ver ADR 0004.

## Critérios de aceite do MVP desktop
Ver spec §15 (12 critérios). Acrescenta-se: convites .ics exibidos e respondidos corretamente com fixtures reais anonimizadas (Fase 3).
