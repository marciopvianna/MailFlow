<a href="../PENDING_TESTS.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="PENDING_TESTS.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Testes pendentes

O que o MailFlow 0.7.0 já faz, mas ninguém conferiu fora do ambiente de teste. Em 2026-12-26 o usuário autorizou concluir o roteiro e publicar com estes testes em aberto. **Os gates das Fases 4, 5, 6 e 7 só fecham depois deles.**

Use uma conta de teste sempre que o item mexer no servidor. Antes de começar, tenha uma cópia do que for importante.

## Comece por estes

Protegem contra perda de mensagens.

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | **Restaurar um backup seu.** Em Configurações, Backup, faça uma cópia numa pasta, salve a chave e restaure num dia da lista | As mensagens voltam para uma pasta nova, e as de agora continuam onde estão |
| [ ] | **Ações no Gmail.** Numa conta de teste, marque como lida, dê estrela, arquive, mova para um marcador e exclua | O mesmo aparece no site do Gmail. A excluída vai para a Lixeira de lá |
| [ ] | **POP3.** Conecte uma conta POP3 | As mensagens aparecem nas conversas, inclusive as que já tinham sido baixadas, e nada sai do servidor |
| [ ] | **Atualizar da 0.1.2.** Instale a 0.7.0 por cima no Windows | Contas, conversas e pastas continuam lá |

## Google Drive

É preciso uma credencial sua, gratuita. O app mostra os passos.

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | Entrar e fazer o primeiro backup no Drive | Surge uma pasta MailFlow-backup no Drive, com arquivos que não abrem sem a chave |
| [ ] | Cortar a internet no meio do envio e ligar de novo | O backup continua de onde parou |
| [ ] | Restaurar uma conversa a partir do Drive | A conversa volta, sem duplicar as que já existem |
| [ ] | Tirar o acesso do MailFlow na conta do Google | O app pede para entrar de novo e não perde o backup |

## Dois aparelhos

Em Configurações, Dispositivos.

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | Ligar dois computadores por uma pasta em comum (rede, OneDrive ou Syncthing) | Pastas, fixadas e rascunhos ficam iguais nos dois |
| [ ] | O mesmo, pelo Google Drive | Igual |
| [ ] | Editar o mesmo rascunho nos dois, sem internet, e depois conectar | Os dois textos ficam guardados |
| [ ] | Usar uma conta POP3 nos dois | Só um recebe do servidor, e o outro ganha as mensagens por ele |
| [ ] | Retirar um dos aparelhos | Ele para de sincronizar na próxima conexão |

## Celular Android

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | Instalar a 0.7.0 por cima da 0.1.2 ou mais nova | Os dados continuam lá. Vindo da 0.1.0 ou 0.1.1, é preciso desinstalar antes |
| [ ] | Abrir cada item das Configurações e voltar pelo gesto ou botão do Android | Volta para a lista de grupos, sem fechar o app |
| [ ] | Cadastrar uma conta do Google com os botões do passo a passo | As páginas do Google abrem no navegador. Ao voltar, o que foi digitado continua lá, e a senha de app conecta |
| [ ] | Conectar uma conta, ler, responder com anexo | Funciona como no computador |
| [ ] | Ligar os Avisos, fechar o app e esperar uma mensagem | O aviso chega. O Android pode demorar mais de 15 minutos |
| [ ] | Deixar um dia inteiro com os Avisos ligados | O gasto de bateria não chama atenção |
| [ ] | Abrir o app logo depois de um aviso | Abre normal, sem erro e sem mensagem faltando |
| [ ] | Fazer um backup num cartão de memória ou pendrive, depois fechar e abrir o app | A cópia continua na mesma pasta. Sem o cartão, o app avisa e não perde nada |
| [ ] | Abrir esse backup no computador, com a chave de recuperação | Voltam as mesmas mensagens |
| [ ] | Importar um .mbox e exportar uma conversa | As mensagens aparecem na pasta escolhida, e o .eml exportado abre em outro programa |
| [ ] | Backup e restauração de uma conversa pelo Google Drive | Igual ao computador |
| [ ] | Sincronizar com o computador pelo Google Drive | Pastas e marcas ficam iguais |

## Remoção automática do servidor

Vem desligada. Teste só com uma conta sem nada importante.

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | Ligar com prazo de 30 dias, com backup feito e chave confirmada | Só depois de 24 horas saem as mensagens antigas que têm cópia conferida. As não lidas e as com estrela ficam |
| [ ] | Desconectar o lugar do backup | Nada sai do servidor |

## Computadores e uso longo

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | Windows 11, e um Windows sem WebView2 | O instalador baixa o que falta, e o app abre |
| [ ] | Versão portátil em outro computador | Abre com as mensagens e pede as senhas de novo |
| [ ] | Um computador Linux de verdade, com `.deb` e AppImage | Abre, guarda a senha e sincroniza |
| [ ] | Deixar aberto por 24 horas | Continua recebendo, sem a memória crescer sem parar |
| [ ] | Colocar o computador para dormir e acordar | As mensagens novas aparecem em até 15 minutos |
| [ ] | Importar o seu perfil do Thunderbird | A quantidade de mensagens bate, e o Thunderbird não muda |
| [ ] | Abrir os detalhes de conversas suas e clicar nas pessoas | A assinatura é a da pessoa certa. O que o app não reconhece aparece como texto, e "Ver original" mostra só a assinatura |
| [ ] | Abrir boletins e avisos de verdade, no computador e no celular | Aparecem como a empresa montou, cabem na largura, e um link pergunta antes de abrir o navegador. As mensagens de pessoas continuam como texto |
| [ ] | Na lista, arrastar uma conversa para a esquerda e para a direita com o dedo, no celular; selecionar várias e excluir | Para a esquerda exclui, com Desfazer; para a direita marca como lida; rolar a lista continua funcionando. As excluídas estão na Lixeira do servidor |
| [ ] | Responder a um convite de reunião real | Quem convidou recebe a resposta |
| [ ] | Usar com o Narrador ou o NVDA, e com o TalkBack no celular | Dá para ler e responder uma conversa sem ver a tela |

## Idiomas

| Feito | Teste | O que deve acontecer |
|---|---|---|
| [ ] | **Usar o app em inglês e em espanhol.** Em Configurações, Aparência, Idioma | Os textos mudam na hora e soam naturais para quem fala o idioma. As traduções não foram revisadas por falantes nativos |
| [ ] | Instalar num Windows em inglês e num em espanhol | O instalador e o app abrem no idioma do sistema |
| [ ] | Trocar o idioma no Linux e num celular Android | Telas, avisos e janelas de arquivo seguem a escolha |
| [ ] | Ler e responder e-mails reais em espanhol | As citações somem do balão, e a assinatura é da pessoa certa |

## Bloqueado

- **Assinatura digital no Windows:** depende de comprar um certificado. Até lá, o SmartScreen avisa ao instalar.

## Quando algo falhar

Anote o que fez, o que apareceu e a versão (Configurações, Sobre) e abra uma [issue](https://github.com/marciopvianna/MailFlow/issues). Não inclua endereços, assuntos ou senhas.
