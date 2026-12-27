<a href="../../adr/0025-stored-accounts-and-chosen-folders.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0025-stored-accounts-and-chosen-folders.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0025: contas guardadas e pastas indicadas

- **Status:** aceita (2026-12-26). Revisa a frase "Remover conta só desconecta" do ADR 0010 e fecha a pendência da conta local do ADR 0018.

## Contexto
Desconectar uma conta mantém as mensagens. Ao conectar a mesma caixa de novo, o MailFlow criava outra conta, baixava tudo outra vez e repetia cada conversa na lista. Também não havia como tirar da lista o que foi importado. E, quando o servidor não informa qual é a Lixeira ou o Arquivo, excluir e arquivar eram recusados sem saída.

## Alternativas
- **Conversas repetidas:** juntar as duas contas depois exigiria mover arquivos e refazer identidades. Escolhido: a mesma caixa (protocolo, servidor e usuário) volta para a mesma conta.
- **Remover importados:** apagar os arquivos contraria a prioridade 1, porque pode ser a única cópia. Escolhido: tirar da lista, com volta.
- **Lixeira sem indicação:** adivinhar pelo nome ("Trash", "Lixeira") erra em outro idioma e move e-mail para o lugar errado. Escolhido: o usuário indica.

## Decisão
- Conectar uma caixa que já esteve aqui reativa a conta, com pastas, fixadas e assinatura. Uma caixa já conectada não entra em dobro.
- Ao voltar, o que esperava na fila do servidor é cancelado, e o envio parado vira "falhou", para o usuário decidir. A remoção automática do servidor continua desligada.
- `conversations.hidden` vira máscara: 1 = só Spam ou Lixeira; 2 = conta fora da lista. Vale para contas desconectadas e para os importados. Fora da lista também é fora da busca e dos contatos. Importar mais devolve os importados à lista.
- `mailboxes.user_role` (migration 0016) guarda a indicação. O que o servidor informa vale mais. A Caixa de entrada e as pastas com outro papel não podem ser indicadas.

## Consequências
- Trocar o endereço do servidor ou o protocolo cria outra conta, com repetição. Tirar a antiga da lista resolve.
- Não há como apagar do disco pela interface.
- Conversas que só estão na pasta indicada como Lixeira saem da lista.

## Evidência
Testes no GreenMail, que não informa papéis: conta reconectada sem baixar nada, exclusão antiga que não sai, indicação que sobrevive à sincronização, arquivar e excluir para as pastas indicadas. Testes de banco e de importação para o resto. Não testado em conta real.
