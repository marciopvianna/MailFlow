<a href="../../adr/0018-file-import.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0018-file-import.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0018: Importação de EML, MBOX e Thunderbird

- **Status:** aceito
- **Data:** 2026-12-19

## Contexto
Quem muda de programa traz e-mails em arquivos. A spec (§ importação) pede importação não destrutiva, que detecte repetidas, mostre resumo e preserve origem e datas. O `.eml` guardado é imutável, e uma mensagem só aparece nas conversas se pertencer a uma conta.

## Alternativas
- **Destino:** só contas conectadas deixaria de fora quem quer guardar um arquivo antigo sem conectar nada. Criar pastas de servidor fictícias misturaria o que existe no servidor com o que não existe, e a política de retenção depende dessa diferença. Escolhido: conta conectada **ou** uma conta local única, sem servidor.
- **Repetidas só por bytes:** o Thunderbird acrescenta cabeçalhos `X-Mozilla-*` e muda fins de linha, então quase tudo entraria em dobro. Escolhido: mesmo Message-ID, remetente e data; sem Message-ID, bytes iguais.
- **Biblioteca de MBOX:** o formato é pequeno, e a leitura precisa limitar memória e tratar separadores do Thunderbird. Escolhido um leitor próprio, em fluxo, com testes.
- **Recriar as pastas de origem:** uma conversa fica em uma pasta só, e mensagens da mesma conversa costumam estar em pastas diferentes. Escolhida uma pasta de destino por importação; o nome da origem fica guardado.

## Decisão
- `mailflow-engine::import`: `scan` lista as pastas de origem com contagens; `import` grava o que a conta não tem, pelo mesmo caminho durável da sincronização (ADR 0007).
- A origem é aberta só para leitura. Atalhos não são seguidos.
- Importadas contam como lidas. Lixeira, spam, rascunhos e modelos começam desmarcados. Mensagens apagadas no Thunderbird e ainda não compactadas ficam de fora e são contadas.
- Tabela `imported_messages` e coluna `mail_accounts.local` (migration 0012).
- Interromper mantém o que entrou; repetir continua de onde parou.
- Se depois a sincronização baixar a mesma mensagem, a conversa mostra a cópia do servidor.
- Responder a uma conversa do arquivo local sai pela primeira conta conectada.

## Consequências
- Os bytes guardados são os do MBOX, com os cabeçalhos que o programa de origem tenha acrescentado. Só se desfaz o escape `>From `.
- Duas mensagens diferentes com o mesmo Message-ID, remetente e data seriam tratadas como uma; a segunda não entra e é contada como repetida.
- Mensagem sem data aparece com a data da importação.
- Não importa contatos, filtros nem etiquetas do Thunderbird, nem os marcadores do Google Takeout. A conta local pode ser tirada da lista (ADR 0025).

## Evidência
Testes em `crates/mailflow-engine/tests/import.rs` e nos módulos `mbox` e `import`: perfil do Thunderbird fictício, subpastas, apagadas, repetição com marcas alteradas, Maildir, arquivos que não são e-mail, mensagem acima do limite, cancelar e continuar, origem inalterada.

Não testado: arquivos gerados por uma instalação real do Thunderbird, Google Takeout real, Linux.
