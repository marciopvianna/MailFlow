<p align="center"><img src="packages/design-system/brand/app-icon.svg" width="96" alt="Ícone do MailFlow: avião de papel com rastro"></p>

# MailFlow

Cliente de e-mail desktop leve, com cara de conversa. Cada troca de e-mails vira uma linha do tempo, como num app de mensagens, sem caixas de entrada, enviados e lixeira na barra lateral. Os e-mails ficam no seu computador, com backup que você controla.

> **Estado: Fase 4 (Proteção), em andamento.** Conecta contas IMAP ou POP3 + SMTP (senha ou senha de app), guarda as mensagens em `.eml` locais e mostra as conversas reais: ler, escrever, responder, encaminhar, buscar, convites `.ics`, contatos e pastas do app. Faz backup local criptografado e restaura. Importa EML, MBOX e pastas do Thunderbird. Nada é apagado no servidor. Testado contra um servidor local (GreenMail) e, em parte, numa conta Gmail real; os limites estão nos [ADRs](docs/adr/). Veja o [roteiro](docs/ROADMAP.md).

## Telas

Interface real do app, com pessoas e mensagens fictícias.

**Conversas:** cada troca de e-mails vira uma linha do tempo.

![Tela Conversas: lista de conversas à esquerda e a troca de e-mails em balões à direita](docs/images/conversas.png)

**Agenda:** os convites `.ics` recebidos por e-mail, com a resposta dentro da conversa.

![Tela Agenda: lista de reuniões por dia e um convite com os botões Aceitar, Talvez e Recusar](docs/images/agenda.png)

**Configurações:** contas, aparência, armazenamento, backup, importação e privacidade.

![Tela Configurações: seção Aparência, com a escolha de tema e do espaço na lista](docs/images/configuracoes.png)

## O que já existe

- Interface com faixa de navegação recolhível, lista de conversas virtualizada e linha do tempo virtualizada (até 500 mensagens numa conversa, carregadas sob demanda).
- Pastas personalizadas (criar e renomear), filtros e busca de texto completo (SQLite FTS5, sem acentos e sem diferença de maiúsculas).
- Agenda de convites `.ics` em lista e em grade mensal, com modo ampliado, e cartão de convite na conversa (a resposta vai por e-mail ao organizador).
- Tema claro, escuro ou do sistema e três densidades, salvos localmente.
- Tela Configurações com aparência, armazenamento (pasta, espaço, integridade dos arquivos) e teste do cofre do sistema.
- Armazenamento de `.eml` à prova de queda: cada mensagem é gravada inteira ou não é gravada, e a verificação no início corrige o que um travamento deixar para trás ([ADR 0007](docs/adr/0007-armazenamento-eml-duravel.md)).
- Senhas e tokens só no cofre do sistema (Gerenciador de Credenciais no Windows, Secret Service no Linux) ([ADR 0008](docs/adr/0008-cofre-de-credenciais.md)).
- Contas de e-mail em Configurações → Contas: teste de conexão, certificado fixado quando o servidor usa um autoassinado, sincronização, envio de teste e desconexão que mantém as mensagens ([ADR 0010](docs/adr/0010-mail-core.md)).
- Conteúdo de e-mail exibido isolado, sem scripts e sem rede; a janela do app não acessa a internet ([ADR 0009](docs/adr/0009-visualizador-isolado.md)).

## Pilha

[Tauri 2](https://tauri.app) + Rust (núcleo, SQLite com WAL e FTS5) e Svelte 5 + TypeScript na interface. Decisão registrada em [ADR 0001](docs/adr/0001-stack-tauri-svelte-rust.md).

## Como rodar

Requisitos: Rust estável (no Windows, toolchain MSVC e Visual Studio Build Tools com C++), Node 22+ e pnpm 10.

```sh
pnpm install
pnpm dev          # app em modo desenvolvimento
pnpm test         # testes da interface (vitest)
cargo test        # testes do núcleo, armazenamento (inclui crash real) e cofre em memória
pnpm build        # executável release em target/release/

cargo test -p mailflow-vault -- --ignored                                     # cofre real do SO
powershell -ExecutionPolicy Bypass -File scripts\selftest-isolation.ps1     # isolamento no WebView2 (após pnpm build)

# integração de e-mail contra o GreenMail (servidor de teste local, só para testes)
docker compose -f tests/greenmail/compose.yaml up -d
cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1
cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1
docker compose -f tests/greenmail/compose.yaml down
```

Os dados ficam fora do repositório: no Windows em `%LOCALAPPDATA%\MailFlow-dev`, no Linux em `~/.local/share/mailflow-dev` (o banco em `database/mailflow.sqlite3`). Outras opções:

- **Modo portátil:** crie um arquivo vazio chamado `portable` ao lado do executável; os dados vão para a pasta `data` ao lado dele.
- **Outra pasta:** em Configurações → Armazenamento (pasta nova ou vazia; vale no próximo início).
- **Testes e benchmarks:** variável `MAILFLOW_DATA_DIR`.

Pastas de rede, mídia removível e pastas sincronizadas (OneDrive, Google Drive, Dropbox e similares) são recusadas, porque podem corromper o banco. Só uma instância pode abrir o mesmo perfil.

## Desempenho

Metas: até 100 MB sem contas e até 150 MB em uso normal, somando todos os processos do app (incluindo o WebView). Os números medidos, com método e limitações, estão em [docs/PERFORMANCE.md](docs/PERFORMANCE.md). Os scripts ficam em [scripts/](scripts/).

## Documentação

- [Produto](docs/PRODUCT.md), [Arquitetura](docs/ARCHITECTURE.md), [Interface](docs/UI_UX.md), [Design system](docs/DESIGN_SYSTEM.md)
- [Protocolos de e-mail](docs/MAIL_PROTOCOLS.md), [Banco de dados](docs/DATABASE.md), [Armazenamento](docs/STORAGE.md), [Segurança](docs/SECURITY.md), [Plano de testes](docs/TEST_PLAN.md)
- [Especificação mestre](docs/SPEC_MESTRE.md) e [decisões (ADRs)](docs/adr/)

## Contribuir

O projeto avança por fases, cada uma com critérios de aceite e medições. As regras permanentes para quem contribui (pessoas ou agentes) estão em [CLAUDE.md](CLAUDE.md). Nunca inclua e-mails reais, senhas ou tokens em issues, testes ou commits.

## Licença

MailFlow é software livre, distribuído sob a [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). Você pode usar, estudar, modificar e redistribuir o programa; versões modificadas distribuídas precisam manter a mesma licença e disponibilizar o código-fonte. Não há garantia de qualquer tipo (ver seções 15 e 16 da licença).

Componentes de terceiros mantêm suas próprias licenças. Exemplo: a fonte Atkinson Hyperlegible Next, embutida via `@fontsource/atkinson-hyperlegible-next`, é distribuída sob a SIL Open Font License 1.1. O inventário completo de licenças (SBOM) será gerado antes da primeira distribuição (Fase 7).
