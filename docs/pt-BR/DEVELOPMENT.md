<a href="../DEVELOPMENT.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="DEVELOPMENT.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

<p align="center"><img src="../../packages/design-system/brand/app-icon.svg" width="96" alt="Ícone do MailFlow: avião de papel com rastro"></p>

# MailFlow: guia técnico

Para quem quer compilar, entender ou contribuir. A apresentação do app está no [README](../../README.pt-BR.md).

Cliente de e-mail desktop leve, com cara de conversa. Cada troca de e-mails vira uma linha do tempo, como num app de mensagens, sem caixas de entrada, enviados e lixeira na barra lateral. Os e-mails ficam no seu computador, com backup que você controla.

> **Estado: Fase 4 (Proteção), em andamento.** Conecta contas IMAP ou POP3 + SMTP (senha ou senha de app), guarda as mensagens em `.eml` locais e mostra as conversas reais: ler, escrever, responder, encaminhar, buscar, convites `.ics`, contatos e pastas do app. Faz backup local criptografado e restaura. Importa EML, MBOX e pastas do Thunderbird, e exporta `.eml`. Só apaga no servidor se a política de retenção for ligada. Testado contra um servidor local (GreenMail) e, em parte, numa conta Gmail real; os limites estão nos [ADRs](adr/). Veja o [roteiro](ROADMAP.md).

## O que já existe

- Interface com faixa de navegação recolhível, lista de conversas virtualizada e linha do tempo virtualizada (até 500 mensagens numa conversa, carregadas sob demanda).
- Pastas personalizadas (criar e renomear), filtros e busca de texto completo (SQLite FTS5, sem acentos e sem diferença de maiúsculas).
- Agenda de convites `.ics` em lista e em grade mensal, com modo ampliado, e cartão de convite na conversa (a resposta vai por e-mail ao organizador).
- Tema claro, escuro ou do sistema e três densidades, salvos localmente.
- Tela Configurações com aparência, armazenamento (pasta, espaço, integridade dos arquivos) e teste do cofre do sistema.
- Armazenamento de `.eml` à prova de queda: cada mensagem é gravada inteira ou não é gravada, e a verificação no início corrige o que um travamento deixar para trás ([ADR 0007](adr/0007-durable-eml-storage.md)).
- Senhas e tokens só no cofre do sistema (Gerenciador de Credenciais no Windows, Secret Service no Linux) ([ADR 0008](adr/0008-credential-vault.md)).
- Contas de e-mail em Configurações → Contas: teste de conexão, certificado fixado quando o servidor usa um autoassinado, sincronização, envio de teste e desconexão que mantém as mensagens ([ADR 0010](adr/0010-mail-core.md)).
- Conteúdo de e-mail exibido isolado, sem scripts e sem rede; a janela do app não acessa a internet ([ADR 0009](adr/0009-isolated-viewer.md)).

## Pilha

[Tauri 2](https://tauri.app) + Rust (núcleo, SQLite com WAL e FTS5) e Svelte 5 + TypeScript na interface. Decisão registrada em [ADR 0001](adr/0001-stack-tauri-svelte-rust.md).

## Como rodar

Requisitos: Rust estável (no Windows, toolchain MSVC e Visual Studio Build Tools com C++), Node 22+ e pnpm 10.

```sh
pnpm install
pnpm dev          # app em modo desenvolvimento
pnpm test         # testes da interface (vitest)
cargo test        # testes do núcleo, armazenamento (inclui crash real) e cofre em memória
pnpm build        # executável release em target/release/
pnpm --filter mailflow-desktop tauri build --bundles nsis            # instalador do Windows
pnpm --filter mailflow-desktop tauri build --bundles deb,appimage    # pacotes de Linux, no Linux
pnpm --filter mailflow-desktop tauri android build --apk --target aarch64   # SDK 36, NDK 27 e JDK 21

cargo test -p mailflow-vault -- --ignored                                     # cofre real do SO
powershell -ExecutionPolicy Bypass -File scripts\selftest-isolation.ps1     # isolamento no WebView2 (após pnpm build)

# integração de e-mail contra o GreenMail (servidor de teste local, só para testes)
docker compose -f tests/greenmail/compose.yaml up -d
cargo test -p mailflow-mail --test greenmail -- --ignored --test-threads=1
cargo test -p mailflow-engine --test greenmail -- --ignored --test-threads=1
docker compose -f tests/greenmail/compose.yaml down
```

Os dados ficam fora do repositório: no Windows em `%LOCALAPPDATA%\MailFlow-dev`, no Linux em `~/.local/share/mailflow-dev` (o banco em `database/mailflow.sqlite3`). A compilação de release usa `MailFlow-perfil` e `mailflow`, e começa vazia. Outras opções:

- **Modo portátil:** crie um arquivo vazio chamado `portable` ao lado do executável; os dados vão para a pasta `data` ao lado dele.
- **Outra pasta:** em Configurações → Armazenamento (pasta nova ou vazia; vale no próximo início).
- **Testes e benchmarks:** variável `MAILFLOW_DATA_DIR`.

Pastas de rede, mídia removível e pastas sincronizadas (OneDrive, Google Drive, Dropbox e similares) são recusadas, porque podem corromper o banco. Só uma instância pode abrir o mesmo perfil.

### Teste de 24 horas (Windows)

```powershell
pnpm --filter mailflow-desktop tauri build --no-bundle
cargo build -p mailflow-engine --example conta-de-teste
powershell -ExecutionPolicy Bypass -File scripts\bench-24h.ps1 -Background
```

[scripts/bench-24h.ps1](../../scripts/bench-24h.ps1) abre uma cópia do app de release com uma conta fictícia e a mantém aberta por 24 horas. A cada 14 minutos, mais ou menos, repete o uso comum, e uma mensagem nova chega a cada 2 minutos. Uma vez por minuto grava memória, identificadores, threads, CPU, se a janela responde e quantas mensagens chegaram.

- Precisa de Java e do `greenmail-standalone-2.1.8.jar` (Maven Central) em `%LOCALAPPDATA%\MailFlow-dev\greenmail`. O servidor só escuta em 127.0.0.1.
- O perfil real não é usado. Os dados do teste e a senha fictícia, guardada no cofre do Windows durante o teste, são apagados no fim.
- O computador não suspende durante o teste, mas reiniciar o interrompe. `-Summarize <arquivo-samples.csv>` resume o que foi gravado, e `-Clean` apaga o que sobrou.
- Para terminar antes, crie um arquivo vazio chamado `parar` em `%LOCALAPPDATA%\MailFlow-dev\bench\24h`.

## Desempenho

Metas: até 100 MB sem contas e até 150 MB em uso normal, somando todos os processos do app (incluindo o WebView). Os números medidos, com método e limitações, estão em [docs/PERFORMANCE.md](PERFORMANCE.md). Os scripts ficam em [scripts/](../../scripts/).

## Documentação

- [Produto](PRODUCT.md), [Arquitetura](ARCHITECTURE.md), [Interface](UI_UX.md), [Design system](DESIGN_SYSTEM.md)
- [Protocolos de e-mail](MAIL_PROTOCOLS.md), [Banco de dados](DATABASE.md), [Armazenamento](STORAGE.md), [Segurança](SECURITY.md), [Plano de testes](TEST_PLAN.md)
- [Especificação mestre](MASTER_SPEC.md) e [decisões (ADRs)](adr/)

Cada documento existe em inglês (o padrão) e em português, com o mesmo nome, em [docs/pt-BR](.). Uma mudança entra nos dois idiomas no mesmo commit; `node scripts/docs-idiomas.mjs` confere os pares e os links. Os comentários do código e as mensagens de commit são em português.

## Textos e idiomas

O app fala português, inglês e espanhol ([ADR 0029](adr/0029-app-languages.md)). O texto em português é a chave:

- **Numa tela:** escreva `t('Texto em português')` e acrescente a mesma chave em `en.ts` e `es.ts`, em [lib/i18n](../../apps/desktop/src/lib/i18n/). Para quantidades, use `count()`. O `pnpm check` falha enquanto faltar tradução.
- **Mensagem de erro no Rust:** escreva em português e acrescente nos mesmos dois arquivos. O `pnpm test` falha se você esquecer.
- **Texto que aparece fora da janela:** `mailflow_core::lang::tr(pt, en, es)`.

Para percorrer as telas num idioma, use `node scripts/acessibilidade.mjs <executável> <axe.min.js> es`.

## Contribuir

O projeto avança por fases, cada uma com critérios de aceite e medições. As regras permanentes para quem contribui (pessoas ou agentes) estão em [CLAUDE.md](../../CLAUDE.pt-BR.md). Nunca inclua e-mails reais, senhas ou tokens em issues, testes ou commits.

## Licença

MailFlow é software livre, distribuído sob a [GNU General Public License v3.0](../../LICENSE) (`GPL-3.0-only`). Você pode usar, estudar, modificar e redistribuir o programa; versões modificadas distribuídas precisam manter a mesma licença e disponibilizar o código-fonte. Não há garantia de qualquer tipo (ver seções 15 e 16 da licença).

Componentes de terceiros mantêm suas próprias licenças. Exemplo: a fonte Atkinson Hyperlegible Next, embutida via `@fontsource/atkinson-hyperlegible-next`, é distribuída sob a SIL Open Font License 1.1. O inventário completo de licenças sai em cada release (`TERCEIROS.md` e `SBOM.cdx.json`, por `scripts/licencas.py`).

## Chave de assinatura do Android

`scripts/chave-android.ps1` cria e confere a chave. O arquivo fica em `%USERPROFILE%\MailFlow-chave-android`, e a senha, no Gerenciador de Credenciais do Windows. Nenhum dos dois entra no repositório.

Para o GitHub Actions assinar, cadastre dois segredos em **Settings → Secrets and variables → Actions**:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\chave-android.ps1 copiar-chave   # ANDROID_KEYSTORE_BASE64
powershell -ExecutionPolicy Bypass -File scripts\chave-android.ps1 copiar-senha   # ANDROID_KEYSTORE_PASSWORD
```

Sem eles, a release para antes de publicar. Guarde uma cópia do arquivo e da senha fora deste computador, em lugares diferentes: sem os dois, o app instalado não pode mais ser atualizado.
