<a href="../../adr/0015-drafts-new-message-and-bcc.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0015-drafts-new-message-and-bcc.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0015: mensagem nova, rascunhos e Cco

Status: aceito (2026-12-19). Backlog 3.7. Completa o ADR 0012.

## Contexto
O compositor só respondia e encaminhava, e o rascunho existia apenas enquanto o app estava aberto.

## Alternativas
- **Onde guardar o rascunho:** (a) na pasta Rascunhos do servidor; (b) como `.eml` local; (c) numa tabela do banco. Escolhido (c). (a) exige gravar e apagar mensagens no servidor a cada pausa na digitação, o que a política de não remover nada remotamente ainda não permite. Em (b), os `.eml` são imutáveis e um rascunho muda o tempo todo.
- **Anexos do rascunho:** (a) copiar os arquivos; (b) guardar o caminho. Escolhido (b): sem cópias escondidas. Se o arquivo sumir, o app avisa ao reabrir.
- **Cco:** (a) cabeçalho `Bcc` na cópia guardada; (b) só no envelope SMTP. Escolhido (b): a cópia transmitida e a guardada são os mesmos bytes, e um `Bcc` esquecido exporia as pessoas.

## Decisão
- Tabela `drafts` (migration 0010). Grava 0,5 s depois da última tecla, ao trocar de tela e ao fechar a janela pelo botão do app. Rascunho sem conteúdo é apagado.
- O rascunho guarda modo, mensagem respondida e destinatários. Ao reabrir, valem os guardados, não os padrões do modo: uma resposta para uma pessoa não volta endereçada a todos.
- As gravações seguem uma fila. O rascunho é gravado por inteiro antes do envio, e o backend só o apaga depois que a mensagem está na fila com o `.eml` gravado. Se o envio falhar, o rascunho continua.
- Uma conversa mostra o rascunho mais recente dela. Todos ficam em Mais, Rascunhos (a barra lateral não ganha item novo).
- Mensagem nova ocupa o lugar da conversa e usa a mesma fila de envio. Com mais de uma conta, o campo De escolhe quem envia.
- Para, Cc e Cco entram no envelope, cada endereço uma vez. Só com Cco, o cabeçalho `To` leva `undisclosed-recipients:;`.
- Antes de enviar, o app pergunta se o texto fala em anexo e não há nenhum, e se a mensagem nova está sem assunto.

## Consequências e limitações
- Rascunhos são deste computador: não aparecem no celular nem no webmail, e os de lá não aparecem aqui.
- Fechar com Alt+F4 pode perder até 0,5 s de digitação.
- Quem recebeu em Cco não aparece na mensagem enviada; a informação fica só na fila de envio local.
- Mensagem em texto simples. Formatação no texto digitado não existe.

## Evidência
- Unitários: gravação, limites, fila de gravações (nada é gravado depois do envio), Cco fora dos cabeçalhos.
- GreenMail `bcc_is_delivered_and_never_shown`: a mensagem chega a quem está em Para e em Cco, uma vez para cada, sem o endereço oculto em nenhuma das cópias.
- Interface com dados fictícios: escrever, fechar, reabrir, falhar, reenviar e trocar de conversa com resposta para uma pessoa.
- **Não testado:** envio de mensagem nova e com Cco por conta real.
