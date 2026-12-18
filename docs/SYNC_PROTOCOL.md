# Protocolo de sincronização entre dispositivos

Status: **proposta** — implementação na Fase 5. Regras normativas: spec §11.

- Nunca sincronizar o arquivo SQLite/WAL. Sincroniza-se: objetos EML imutáveis (quando necessário), snapshots de metadados e **eventos imutáveis** em lotes por dispositivo.
- Envelope de evento: `schema_version, event_id (UUIDv7), device_id, device_sequence, profile_id, account_id, event_type, entity_id, logical_clock, occurred_at, payload`.
- Ordenação: relógio lógico + sequência por dispositivo + desempate determinístico; nunca só timestamp.
- Autoridade por campo: servidor IMAP para flags/localizações; MailFlow para pastas lógicas/notas; dispositivo para cache e preferências locais.
- Conflitos: última operação lógica para estados simples; conjuntos para tags; versões concorrentes preservadas para notas/rascunhos; tombstones para exclusões.
- Recepção de evento de mensagem enviada nunca dispara SMTP.
- Convites (ADR 0004): `invite.responded` sincroniza o estado local; o REPLY em si é um e-mail enviado uma única vez pelo dispositivo de origem.
