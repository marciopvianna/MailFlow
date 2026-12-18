# Protocolos de e-mail

Status: **proposta** — implementação na Fase 2. Regras normativas: spec §5 e §9.

## IMAP
- Identidade de mensagem no servidor: (conta, mailbox, UIDVALIDITY, UID). Mudança de UIDVALIDITY → ressincronizar a mailbox, sem apagar EML locais.
- Capacidades usadas quando anunciadas e testadas: IDLE, CONDSTORE/QRESYNC, MOVE, UIDPLUS, SPECIAL-USE. Fallback: polling com backoff, COPY+STORE \Deleted + UID EXPUNGE (só com UIDPLUS; sem UIDPLUS, remoção automática bloqueada).
- Uma conexão IDLE por conta + uma de trabalho; limites globais configuráveis.
- Gmail: labels = múltiplas localizações da mesma mensagem (X-GM-MSGID quando disponível).

## POP3
- UIDL obrigatório para download incremental e remoção. Sem UIDL confiável: só download, sem exclusão automática.
- Políticas: manter no servidor (padrão), remover após N dias, só local (consentimento explícito).
- Dispositivo principal de recebimento por conta (Fase 5).

## SMTP
- Envio pela fila persistente; estados enviando/aceito pelo servidor/falhou/incerto.
- Falha após DATA sem resposta = **incerto**: nada de reenvio automático.
- Cópia em Enviados via APPEND só se o provedor não salvar sozinho (detectar por conta).
- Respostas a convites (ADR 0004): `multipart/alternative` com `text/calendar; method=REPLY`.

## Transporte e autenticação
- TLS com validação normal; sem fallback para texto puro; sem aceitar certificado inválido por padrão.
- OAuth 2.0 + PKCE no navegador externo (Gmail/Microsoft: verificar escopos e requisitos de verificação antes de anunciar suporte).

## Bibliotecas candidatas (avaliar na Fase 2)
async-imap (ou alternativa mantida), lettre, mail-parser, mail-builder, rustls, oauth2, keyring. POP3: avaliar crates; se nenhum for adequado, implementação própria com testes de protocolo.
