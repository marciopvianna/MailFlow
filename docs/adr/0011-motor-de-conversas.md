# ADR 0011 — Motor de conversas sobre os `.eml` reais

- **Status:** aceita (Fase 3, 2026-12-18). Testado com GreenMail e na conta Gmail real do usuário (só contagens).

## Contexto
A Fase 2 guarda as mensagens (`.eml` + `mail_messages`), mas a interface ainda lia conversas sintéticas. A interface da Fase 0 já consome `accounts`, `conversations`, `messages` e `messages_fts` com paginação por cursor, filtros e busca, e foi medida e aprovada assim.

## Alternativas
1. Tabelas e commands novos só para conversas reais: duplica consultas, paginação, filtros e busca, e a UI precisaria de outra fonte de dados.
2. **Projeção das mensagens reais nas tabelas existentes** (escolhida): a UI não muda de contrato; linhas reais se distinguem por `accounts.mail_account_id`, `conversations.thread_key` e `messages.eml_id`.
3. Agrupar na hora da consulta: caro a cada rolagem e impossível de paginar por cursor sem materializar.

Agrupamento: (a) só por identificadores (Message-ID, In-Reply-To, References), parte de ligação do algoritmo de Zawinski; (b) também por assunto normalizado, como o Gmail. Escolhido (a): assunto igual não prova que é a mesma conversa ("Olá", "Reunião"), e juntar errado esconde mensagem dentro de outra conversa. Assunto pode entrar depois como sugestão, nunca como junção automática.

## Decisão
- Crate `mailflow-threading`: função pura `thread(items) -> threads` com union-find. Chave da conversa = raiz citada pela mensagem mais antiga (ou o próprio Message-ID); estável quando chegam respostas.
- Migration 0005: vínculos acima, `messages.indexed`, e em `mail_messages` os campos extraídos (refs, destinatários, prévia, primeiro anexo, `extract_v`).
- `Engine::index_account`, em três etapas retomáveis:
  1. extrair do `.eml`, lido e conferido pelo SHA-256 sem segurar o banco;
  2. agrupar a conta e gravar a projeção numa transação (`threads_apply`), preservando fixar, pasta e acompanhamento pela chave;
  3. indexar o texto na busca (FTS5 sem conteúdo, até 64 KiB de texto por mensagem).
- Entram nas conversas as mensagens com alguma localização fora de Spam, Lixeira e Rascunhos, e as enviadas pelo app. Cópia local de um envio e cópia do servidor com o mesmo Message-ID viram uma mensagem só (fica a do servidor).
- `messages.body_text` guarda só a prévia (200 caracteres sem linhas citadas). O texto completo é lido do `.eml` ao abrir a conversa (`messages_page`), fora da trava do banco. O HTML formal fica para o visualizador isolado (ADR 0009).
- Roda depois de cada sincronização e na abertura do app (uma por conta por vez). Eventos `mail_index_progress` e `conversations_changed` levam só contagens.
- Com a primeira conta real, os dados sintéticos são apagados (contas, conversas, mensagens, convites, entradas da busca e as pastas do gerador sem subpasta do usuário). O gerador só roda em perfil sem conta real.

## Consequências
- Mensagem que sai da projeção (foi para a Lixeira) some da lista e da busca; o `.eml` fica.
- Flags não são atualizadas depois do download (sem CONDSTORE): "não lidas" reflete o estado no momento do download.
- Mensagens sem Message-ID nem referências ficam sozinhas.
- Recalcular a conta inteira a cada sincronização custa uma leitura de `mail_messages` e uma transação; medir com contas grandes.
- Participantes são texto separado por vírgula (nome com vírgula se parte no painel de contexto).

## Evidência
- Unitários: `mailflow-threading` (6), plano de conversas (4), projeção e limpeza (2), extração MIME (1).
- GreenMail: `conversations_from_synced_mail_are_grouped_and_stable` (2 conversas, 3 mensagens, resposta minha não conta como não lida, prévia sem citação, busca, segunda execução sem mudanças).
- Conta Gmail real (2026-12-18, build release, só contagens):
  - **Volume e tempo:** 14.582 `.eml` extraídos, 9.422 conversas, 14.579 mensagens e todas indexadas na busca, em **cerca de 110 s** (extração ~95 s, agrupamento e gravação < 10 s, busca ~10 s).
  - **Distribuição:** 8.220 conversas de 1 mensagem, 609 de 2, 210 de 3, 98 de 4, 226 de 5 a 19 e 59 de 20 ou mais. A maior tem 143 mensagens em 645 dias, e todas citam a mesma raiz.
  - **Respostas sozinhas:** 714 respostas ficaram sem conversa porque a mensagem citada não está na conta. O Gmail as juntaria pelo assunto; aqui ficam sozinhas, por decisão.
  - **Conferências:** 0 mensagens sem Message-ID, 0 datas no futuro, 0 restos sintéticos.
  - **Memória** depois da indexação: **98,5 MB** (7 processos, working set privado).

## Adendo (2026-12-18): texto conversacional
Pedido do usuário: na conversa, só o texto que a pessoa escreveu, sem assinatura nem cabeçalhos de e-mail.
- `mailflow-mail::clean::conversational` remove anotações de link, histórico citado (cabeçalhos De/Enviada/Para, "Em … escreveu:", "On … wrote:", "Mensagem original", encaminhamentos, linhas `>`) e assinatura (`-- `, despedidas, "Enviado do meu…", avisos de confidencialidade, linhas e parágrafo final de contato).
- Na dúvida mantém. Mensagem que ficaria vazia volta inteira. Encaminhamento sem comentário mostra o conteúdo encaminhado.
- Usado na prévia da lista (`EXTRACT_V` 2, reextração automática) e no corpo da conversa. "Mostrar texto completo" lê o `.eml` sob demanda (`message_full_text`); nada é apagado.
- Medido na conta real (diagnóstico local, só contagens, 14.579 mensagens):
  - 76,7% limpas; o texto exibido caiu para 12,6% dos caracteres originais;
  - restos detectados: cabeçalho De/Para 0,9%, "escreveu/wrote" 0,2%, linha `>` 0,1%, link 0,1%, despedida nas 3 últimas linhas 1,1% e telefone nas 3 últimas linhas 2,9%;
  - nenhuma mensagem ficou vazia.
