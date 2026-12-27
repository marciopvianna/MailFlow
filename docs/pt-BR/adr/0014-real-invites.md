<a href="../../adr/0014-real-invites.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0014-real-invites.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0014: convites reais e resposta iTIP

Status: aceito (2026-12-19). Backlog 3.9. Detalha o ADR 0004.

## Contexto
A Agenda e o cartão de convite da Fase 0 usavam dados sintéticos. Faltava ler o `text/calendar` dos `.eml`, decidir qual versão de cada evento vale e enviar a resposta.

## Alternativas
- **Leitura do `.ics`:** (a) biblioteca genérica de iCalendar; (b) leitor próprio, restrito ao que a tela mostra ou a resposta precisa. Escolhido (b): o conteúdo é não confiável, o subconjunto é pequeno e os limites ficam explícitos. Datas usam `chrono`.
- **Fuso:** (a) embutir a base IANA; (b) usar as regras `VTIMEZONE` do próprio arquivo. Escolhido (b). Sem regra, o horário supõe o fuso do computador e o cartão avisa.
- **Estado do convite:** (a) tabela mantida por evento recebido; (b) projeção recalculada a partir das mensagens. Escolhido (b): a ordem de chegada não importa e tudo pode ser refeito a partir dos `.eml`.

## Decisão
- `mailflow-mail::ical` lê REQUEST, CANCEL, REPLY e PUBLISH. Limites: 1 MiB por arquivo, 200 participantes, textos de 500 caracteres.
- `calendar_parts` guarda o que veio em cada `.eml`; `invites` é a projeção, uma linha por mensagem (migration 0009). `EXTRACT_V = 3` relê cada `.eml` uma vez.
- Um evento é (UID, ocorrência, **organizador**). Uma mensagem com o mesmo UID e outro organizador vira outro evento: não altera nem cancela o original.
- Vale a maior `SEQUENCE`; empate decide por `DTSTAMP` e data. Versão nova pede resposta de novo.
- A resposta de um participante só conta se o remetente do e-mail for ele.
- Responder envia `multipart/alternative` (texto + `text/calendar; method=REPLY`) ao organizador, pela fila normal, com `In-Reply-To`. Sem assinatura. O cartão mostra o resultado real do envio: aceita pelo servidor, na fila ou incerta. Recusada pelo servidor não conta como resposta.
- Nada é enviado sem clique. O cartão mostra o endereço de destino antes do clique. Não há confirmação de leitura nem resposta automática.
- Respostas recebidas e enviadas aparecem como linha compacta; o texto do e-mail abre em "Ver mensagem".
- Só pede resposta o convite em aberto, não cancelado, não substituído e não terminado.

## Consequências e limitações
- De uma série só aparece a próxima ocorrência, recalculada quando as conversas são organizadas. RDATE e frequências abaixo do dia não são lidas. Exceções dentro do mesmo arquivo são ignoradas (as enviadas em mensagem própria valem).
- A resposta vale para o evento ou a série inteira da mensagem, não para uma data escolhida.
- COUNTER (proposta de outro horário) aparece como aviso na conversa, com quem propôs e o horário; não muda o evento nem responde. ADD, REFRESH e DECLINECOUNTER são ignorados sem aviso; a mensagem continua na conversa e no original.
- O remetente do e-mail não é autenticado pelo app (SPF/DKIM ficam com o provedor). Quem falsificar o endereço do organizador pode alterar o convite, como em outros leitores.
- Convites em conversas só de Spam ou Lixeira não aparecem na Agenda.
- Sem CalDAV: aceitar aqui não cria o evento no Google Agenda nem em outro calendário.

## Evidência
- Unitários: leitura, fusos, recorrência, limites, versões, cancelamento e resposta forjados, regras da tela.
- GreenMail: convite chega, aparece na Agenda, a resposta sai pela fila, entra na mesma conversa e chega ao organizador com UID, SEQUENCE, PARTSTAT e In-Reply-To corretos.
- Interface com dados fictícios: aceito, incerto, recusado pelo servidor, cancelado, substituído, terminado, dia inteiro; claro e escuro.
- Cópia do banco da conta real (release, só tempos e contagens): 14.597 `.eml` relidos em 11,5 s (arquivos em cache do sistema), 0 ilegíveis, conversas e mensagens iguais antes e depois; 412 convites, 327 na versão vigente, 24 marcados como cancelados. 406 das 409 mensagens que citam `text/calendar` tiveram o calendário lido; as outras 3 não têm UID, sem o qual não dá para acompanhar nem responder.
- **Não testado:** resposta enviada por conta real e aceitação da resposta por Google Agenda e Outlook.
