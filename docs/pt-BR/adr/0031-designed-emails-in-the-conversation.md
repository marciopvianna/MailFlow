<a href="../../adr/0031-designed-emails-in-the-conversation.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0031-designed-emails-in-the-conversation.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0031: E-mails montados na conversa

Status: aceito em 2026-12-27. O usuário escolheu a opção A do mockup ("Montado na conversa").

## Contexto
Em avisos automáticos, boletins e ofertas, o desenho faz parte do conteúdo. A conversa mostrava só o texto deles, e o "Ver original" espremia as tabelas no celular, uma letra por linha. Links não abriam em lugar nenhum do app.

As regras do ADR 0009 continuam: iframe com `sandbox=""`, sem scripts, sem rede e sem nada do HTML pelo IPC. Sem scripts, o app não sabe a altura do conteúdo nem que alguém clicou num link.

## Quais e-mails
São exigidos dois sinais: um cabeçalho de **envio automático** (`List-Unsubscribe`, `List-Id`, `Feedback-Id`, `Precedence`, `Auto-Submitted`) ou um endereço `no-reply`, e **tabelas ou imagens** fora do histórico citado. Listas de discussão e respostas precisam de três tabelas ou mais, porque a assinatura das pessoas também tem tabela. Na dúvida, a mensagem continua como texto. A escolha é feita ao ler o `.eml`, sem nada novo no banco, e o "⋯" alterna entre o desenho e o texto.

## Como saber a altura
| Opção | Avaliação |
|---|---|
| `allow-scripts` ou `allow-same-origin` | enfraquece o isolamento do ADR 0009 |
| Altura fixa com rolagem própria | duas rolagens no celular |
| **Consultas CSS** (`@container`) | escolhida: um elemento do tamanho do conteúdo tem cerca de 200 faixas de altura, e só uma vale. Ela pede uma imagem em `/height/<vista>/<px>`, e o backend fica sabendo a altura |

Se a medida não vier, o e-mail rola dentro do próprio quadro. São aceitas no máximo 12 medidas por abertura, contra um e-mail cuja altura acompanhe a do quadro.

## Links
- Cada link `http`/`https` vira `/link/<vista>/<número>`. O endereço não vai no documento. Outros esquemas (`file:`, `javascript:`, `mailto:` etc.) são retirados.
- O clique é um pedido ao próprio visualizador, respondido com 204: o quadro não navega. A janela recebe um evento só com números.
- A janela pede o endereço ao backend, mostra o site e o endereço completo e só abre o navegador depois do sim. O backend lê o endereço de novo no `.eml`; a janela nunca informa um.
- "Cancelar inscrição" abre a página da empresa (`List-Unsubscribe`, só HTTPS), também depois de perguntar. O app não envia nada.

## A CSP mudou
O `img-src` agora permite, além de `data:`, o caminho `/height/` do visualizador. Esse caminho só aceita números e não alcança a rede.

## Confirmações
Ao testar a pergunta dos links, apareceu que as confirmações do app não eram mostradas desde 2026-12-18: o plugin de diálogos do Tauri troca o `window.confirm` por uma função assíncrona, e `if (confirm(…))` valia sempre "sim". Isso incluía excluir pasta ou rascunho, desconectar conta, reenviar mensagem incerta, enviar sem assunto e fixar um certificado. Agora usam uma pergunta do próprio app (`lib/ask.ts`), e um teste recusa o `confirm` do navegador.

## Consequências
- Cada e-mail montado na tela é mais um documento no WebView, então a memória sobe enquanto ele está visível.
- O fundo é o do e-mail, em geral branco, também no tema escuro.
- Um e-mail com larguras fixas que não encolhem rola de lado dentro do quadro.

## Evidência e limites
Windows, compilação 0.6.0, e-mails fictícios, WebView2 com cliques reais:
- Um aviso de CI e uma oferta de loja apareceram como foram montados, na altura exata, em 1280 px e com a conversa em 334 px. A oferta abriu cortada em 480 px, com as 2 imagens remotas bloqueadas.
- Um link abriu o endereço certo no navegador só depois do sim. Cancelar não abriu nada. Mesma pergunta na janela "Ver original".
- Um e-mail hostil (`javascript:`, `file:`, medidas forjadas, `<meta refresh>`, script) ficou dentro do quadro, com 420 px e rolagem própria.
- A mensagem de uma pessoa com assinatura em tabelas continuou como texto.
- Desconectar conta, descartar rascunho e enviar sem assunto voltaram a perguntar; Cancelar manteve tudo.
- `scripts/selftest-isolation.ps1` passou: 0 pedidos e 0 chamadas de IPC com o isolamento, 19 e 1 no controle.
- App com a conversa e a janela "Ver original" abertas: 118 MB de memória privada (uma leitura só, não um benchmark).

Android, compilação x86_64 no emulador: o aviso e a oferta couberam na largura com a altura certa, a oferta abriu cortada, o e-mail hostil ficou contido e o pessoal continuou como texto. Links e "Cancelar inscrição" perguntaram antes e abriram o Chrome. O botão Voltar vale Cancelar, e também sai da conversa. O primeiro teste tinha mostrado o cartão estreito e cortado à direita; agora ele usa a largura toda.

Não testado: e-mails reais, Linux, um telefone físico.
