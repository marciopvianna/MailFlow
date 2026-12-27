<a href="../../adr/0013-search.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0013-search.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0013: busca sobre mensagens reais

Status: aceito (2026-12-18). Backlog 3.8.

## Contexto
A busca da Fase 0 cobria título, nome do remetente e corpo. Com e-mails reais faltavam endereço, destinatários e nomes de anexo; o filtro ativo era ignorado; o trecho vinha só da prévia de 200 caracteres. Texto com pontuação (`nome@dominio`) era colado numa palavra só e nunca encontrava nada.

## Alternativas
- **Trecho:** (a) guardar o texto no banco e usar `snippet()` do FTS5, que duplicaria o texto já presente nos `.eml`; (b) ler o `.eml` só dos resultados exibidos. Escolhido (b).
- **Ordem:** relevância (`bm25`) ou recência. Mantida a recência, que permite cursor estável e é o esperado num cliente de e-mail.
- **Sintaxe:** expor a do FTS5 ou operadores próprios. Operadores próprios: nada digitado vira sintaxe do FTS5.

## Decisão
- Migration 0008 recria `messages_fts` com `title, sender, recipients, files, body` e reindexa a partir dos `.eml`.
- `mailflow-storage::search` interpreta o texto. Todos os termos são obrigatórios e a última palavra casa por prefixo. Operadores em português e inglês: `de/from`, `para/to`, `assunto/subject`, `anexo/filename`, `tem:anexo`, `antes/before` (exclusivo), `depois/after` (inclusivo), aspas para frase. Datas: `31/12/2025`, `2025-12-31`, `12/2025`, `2025`, no dia local.
- A busca vale para a conta, a pasta local e a pasta do servidor escolhidas. Spam e Lixeira só entram quando a pasta está escolhida.
- Trecho: se a prévia não mostra o termo, o command lê o `.eml` fora da trava do banco, por no máximo 250 ms por página; o que sobrar fica com a prévia. O resultado vai em pedaços `{text, hit}`, e a interface marca sem interpretar HTML.
- Enquanto há mensagens fora do índice, a tela avisa quantas faltam.

## Consequências
- O termo pode estar no histórico citado ou na assinatura, que a conversa omite: "Mostrar texto completo" exibe.
- Só os primeiros 64 KiB de texto são pesquisáveis. Conteúdo de anexos não é.
- Se o termo só aparece no destinatário ou no remetente, o trecho é a prévia, sem marca.
- Sem exclusão (`-palavra`) nem `OU`.

## Evidência
- Unitários: consulta, operadores e datas, trecho e marcação, nome de anexo, escopo por pasta.
- GreenMail: endereço com pontuação em `de:` e `para:`, e nome de anexo.
- Cópia do banco da conta real (release, 14.593 mensagens, só tempos e contagens):
  - reindexação completa em 22,0 s (arquivos em cache do sistema);
  - consulta com mediana de 5,6 a 34,5 ms; o pior caso, uma letra só (`a`), 71,8 ms (p95 74,8);
  - leitura de `.eml` para os trechos de uma página de 50: até 76 ms.
