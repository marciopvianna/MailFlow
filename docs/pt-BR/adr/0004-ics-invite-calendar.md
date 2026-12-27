<a href="../../adr/0004-ics-invite-calendar.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0004-ics-invite-calendar.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0004 — Agenda de convites recebidos por e-mail (.ics)

- **Status:** aceita (usuário, 2026-12-18)

## Contexto
A spec lista "calendário completo" como não objetivo do MVP. O usuário recebe convites de reunião como anexos `.ics` / partes `text/calendar` e quer vê-los numa Agenda na barra lateral, com a confirmação aparecendo na conversa.

## Alternativas
1. Ignorar .ics (só anexo genérico) — não atende ao pedido.
2. Calendário completo com CalDAV — contraria o não objetivo e infla o núcleo.
3. **Agenda somente de convites recebidos por e-mail**, com resposta iTIP — escolhida.

## Decisão
- Item **Agenda** na faixa lateral (não é caixa clássica; permitido).
- Visões: **Lista** (próximas, por dia) e **Mês** (grade), com **calendário ampliado** que oculta a conversa.
- Parser de `text/calendar` (METHOD REQUEST, CANCEL, REPLY, COUNTER ignorado com aviso); respeitar `UID` + `SEQUENCE` (maior substitui), `DTSTART/DTEND` com `TZID`.
- Resposta: e-mail iTIP REPLY (RFC 5546) com `PARTSTAT` ACCEPTED/TENTATIVE/DECLINED, enviado pela fila SMTP normal e persistido como `.eml`.
- REPLY recebidos atualizam o estado do participante e aparecem como linha compacta na conversa.
- Fora do escopo: CalDAV, criar eventos, edição, lembretes no SO, expansão completa de recorrência (só exibição da próxima ocorrência + texto da regra).

## Consequências
- Tabela `calendar_events` (docs/DATABASE.md); crate de parsing a escolher na Fase 3 (avaliar `icalendar`/`ical` por manutenção e licença; ou parser próprio restrito e testado).
- Segurança: limite de tamanho, nenhuma URL do convite aberta automaticamente, texto tratado como não confiável.
- Fase 0: apenas UI com convites sintéticos (sem envio).
