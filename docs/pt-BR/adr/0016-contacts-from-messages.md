<a href="../../adr/0016-contacts-from-messages.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0016-contacts-from-messages.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0016: contatos a partir das mensagens

Status: aceito (2026-12-19). Backlog 3.10.

## Contexto
Faltavam a tela Contatos e sugestões ao digitar um destinatário.

## Alternativas
1. Importar do Google (People API): exige OAuth, adiado, e manda dados para fora.
2. Agenda de contatos editável: mais uma coisa para manter, sem pedido do usuário.
3. **Projeção das mensagens guardadas** (escolhida): nada é digitado, nada sai do computador e tudo pode ser refeito.

## Decisão
- `contacts` (migration 0010) é refeita por inteiro depois de cada organização das conversas. Entram quem escreveu para o usuário e quem recebeu dele. Quem só aparece em cópia de terceiros, as contas do próprio usuário e as conversas só de Spam ou Lixeira ficam de fora.
- Nome: o que a própria pessoa usou no e-mail mais recente; sem ele, o usado ao escrever para ela. Um nome que contém `@` é descartado, porque serviria para disfarçar o endereço. Controles e caracteres invisíveis são removidos.
- "Com quem falo" (já recebeu algo do usuário) é o padrão; "Todos" inclui boletins e avisos automáticos.
- Sugestões, até 8: primeiro para quem o usuário escreve.

## Consequências e limitações
- A mesma pessoa com dois endereços aparece duas vezes.
- Sem foto, telefone, edição ou grupos.

## Evidência
- Unitários: contagem, nomes, exclusões, filtro, paginação, sugestões.
- Cópia do banco da conta real (release, só contagens e tempos): 14.595 mensagens, 1.810 contatos, 742 em "Com quem falo"; refazer tudo 63 ms (mediana de 5); primeira página 0,1 ms; sugestão 0,3 ms; conversas do contato mais frequente 75 ms. Conversas e mensagens iguais antes e depois.
