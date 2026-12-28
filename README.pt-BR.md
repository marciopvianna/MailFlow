<p align="center"><img src="packages/design-system/brand/app-icon.svg" width="96" alt="Ícone do MailFlow: avião de papel com rastro"></p>

<h1 align="center">MailFlow</h1>

<p align="center"><b>Seus e-mails, com cara de conversa.</b><br>Um app de e-mail para computador, leve e de código aberto.</p>

<p align="center"><a href="README.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="README.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a></p>

![Tela Conversas: lista de conversas à esquerda e uma troca de e-mails em balões à direita](docs/images/conversas.png)

Em vez de caixas de entrada, enviados e respostas espalhadas, o MailFlow junta cada troca de e-mails numa linha do tempo, como num app de mensagens. Você lê e responde no mesmo lugar, usando a conta de e-mail que já tem.

> **[Baixar o MailFlow](https://github.com/marciopvianna/MailFlow/releases)** para Windows, Linux ou Android (prévia). É uma versão de teste: leia as notas antes de instalar e não a use como único acesso aos seus e-mails.
>
> O app fala **português, inglês e espanhol**.

## O que ele faz

- **Conversas:** mensagens em balões, sem cabeçalhos e citações repetidas. Avisos e boletins aparecem como foram montados. O e-mail original continua a um clique.
- **Com quem você fala:** cargo, empresa, telefone e site, tirados da assinatura de cada pessoa e prontos para copiar.
- **Busca e filtros:** procure em todas as mensagens ou veja só as não lidas, fixadas, com anexos ou para acompanhar.
- **Pastas do seu jeito:** crie pastas e subpastas e arraste as conversas para elas.
- **Agenda:** os convites de reunião que chegam por e-mail aparecem num calendário, e você responde ali mesmo.
- **Backup criptografado:** uma cópia de tudo numa pasta que você escolhe, com restauração.
- **Vários aparelhos:** as mesmas pastas, marcas e rascunhos em todos, por uma pasta em comum ou pelo seu Google Drive, com tudo criptografado.
- **Importação e exportação:** traga mensagens antigas de arquivos EML e MBOX ou do Thunderbird, e leve as suas em `.eml` quando quiser.

## Com quem você fala

Abra os detalhes de uma conversa para ver o cargo, a empresa, o telefone e o site de cada pessoa.

![Conversa com o painel de detalhes aberto, mostrando cargo, empresa, telefone, e-mail e site de uma pessoa](docs/images/pessoas.png)

## Agenda

Aceite, recuse ou responda "talvez" sem sair da conversa.

![Tela Agenda: lista de reuniões por dia e um convite com os botões Aceitar, Talvez e Recusar](docs/images/agenda.png)

Ou veja o mês inteiro. Em verde-limão, o que ainda espera sua resposta.

![Agenda em calendário mensal, com as reuniões em cada dia e duas destacadas em verde-limão](docs/images/agenda-mes.png)

## Configurações

Contas, backup, privacidade e aparência num só lugar. Escolha o idioma, claro ou escuro, e uma de três combinações de cores.

![Tela Configurações: seção Aparência, com a escolha de idioma, tema e cores](docs/images/configuracoes.png)

<sub>As telas mostram o app real com pessoas e mensagens fictícias.</sub>

## Privacidade

- Seus e-mails ficam **no seu aparelho**. O MailFlow não tem servidor próprio: ele conversa direto com o seu provedor.
- As senhas ficam no cofre do sistema operacional, nunca em arquivos do app.
- As imagens externas dos e-mails só carregam se você permitir.
- Nada é apagado no servidor sem você mandar. A remoção automática vem desligada e só leva o que tem cópia conferida no backup.

## Em que pé está

| | |
|---|---|
| ✅ Pronto | Contas IMAP e POP3, conversas, envio, busca, pastas, agenda, backup local, importação e exportação |
| 🔨 Em teste | Dados da assinatura, backup no Google Drive, ações no servidor, remoção automática do servidor, sincronização entre aparelhos e Android |

O desenvolvimento e os testes são feitos no Windows. O Linux foi testado só em ambiente virtual. O Android foi testado só no emulador. No Gmail, a conexão usa uma senha de app. Veja o [roteiro](docs/pt-BR/ROADMAP.md), [o que mudou](CHANGELOG.pt-BR.md) e os [testes pendentes](docs/pt-BR/PENDING_TESTS.md).

## Participe

Ideias e problemas são bem-vindos nas [issues](https://github.com/marciopvianna/MailFlow/issues), em português ou inglês. Nunca inclua e-mails reais ou senhas.

Para compilar, entender a arquitetura ou contribuir com código, veja o [guia técnico](docs/pt-BR/DEVELOPMENT.md).

## Licença

Software livre sob a [GPL-3.0](LICENSE) (`GPL-3.0-only`).
