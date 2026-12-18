<p align="center"><img src="packages/design-system/brand/app-icon.svg" width="96" alt="Ícone do MailFlow: avião de papel com rastro"></p>

# MailFlow

Cliente de e-mail desktop leve, com cara de conversa. Cada troca de e-mails vira uma linha do tempo, como num app de mensagens, sem caixas de entrada, enviados e lixeira na barra lateral. Os e-mails ficam no seu computador, com backup que você controla.

> **Estado: Fase 0 (viabilidade).** O app abre com **dados sintéticos** gerados localmente para medir desempenho e validar a interface. Ainda não conecta contas reais, não envia e não recebe e-mails. Veja o [roteiro](docs/ROADMAP.md).

## O que já existe

- Interface com faixa de navegação recolhível, lista de conversas virtualizada e linha do tempo virtualizada (até 500 mensagens numa conversa, carregadas sob demanda).
- Pastas personalizadas (criar e renomear), filtros e busca de texto completo (SQLite FTS5, sem acentos e sem diferença de maiúsculas).
- Agenda de convites `.ics` em lista e em grade mensal, com modo ampliado, e cartão de convite na conversa (respostas só mudam o estado local nesta fase).
- Tema claro, escuro ou do sistema e três densidades, salvos localmente.

## Pilha

[Tauri 2](https://tauri.app) + Rust (núcleo, SQLite com WAL e FTS5) e Svelte 5 + TypeScript na interface. Decisão registrada em [ADR 0001](docs/adr/0001-stack-tauri-svelte-rust.md).

## Como rodar

Requisitos: Rust estável (no Windows, toolchain MSVC e Visual Studio Build Tools com C++), Node 22+ e pnpm 10.

```sh
pnpm install
pnpm dev          # app em modo desenvolvimento
pnpm test         # testes da interface (vitest)
cargo test        # testes do núcleo e do armazenamento
pnpm build        # executável release em target/release/
```

Os dados sintéticos ficam fora do repositório: no Windows em `%LOCALAPPDATA%\MailFlow-dev`, no Linux em `~/.local/share/mailflow-dev`. Para usar outra pasta, defina `MAILFLOW_DATA_DIR`.

## Desempenho

Metas: até 100 MB sem contas e até 150 MB em uso normal, somando todos os processos do app (incluindo o WebView). Os números medidos, com método e limitações, estão em [docs/PERFORMANCE.md](docs/PERFORMANCE.md). Os scripts ficam em [scripts/](scripts/).

## Documentação

- [Produto](docs/PRODUCT.md), [Arquitetura](docs/ARCHITECTURE.md), [Interface](docs/UI_UX.md), [Design system](docs/DESIGN_SYSTEM.md)
- [Banco de dados](docs/DATABASE.md), [Armazenamento](docs/STORAGE.md), [Segurança](docs/SECURITY.md), [Plano de testes](docs/TEST_PLAN.md)
- [Especificação mestre](docs/SPEC_MESTRE.md) e [decisões (ADRs)](docs/adr/)

## Contribuir

O projeto avança por fases, cada uma com critérios de aceite e medições. As regras permanentes para quem contribui (pessoas ou agentes) estão em [CLAUDE.md](CLAUDE.md). Nunca inclua e-mails reais, senhas ou tokens em issues, testes ou commits.

## Licença

MailFlow é software livre, distribuído sob a [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). Você pode usar, estudar, modificar e redistribuir o programa; versões modificadas distribuídas precisam manter a mesma licença e disponibilizar o código-fonte. Não há garantia de qualquer tipo (ver seções 15 e 16 da licença).

Componentes de terceiros mantêm suas próprias licenças. Exemplo: a fonte Atkinson Hyperlegible Next, embutida via `@fontsource/atkinson-hyperlegible-next`, é distribuída sob a SIL Open Font License 1.1. O inventário completo de licenças (SBOM) será gerado antes da primeira distribuição (Fase 7).
