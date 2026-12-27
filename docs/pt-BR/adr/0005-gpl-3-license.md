<a href="../../adr/0005-gpl-3-license.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0005-gpl-3-license.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0005 — Licença GPL-3.0-only

- **Status:** aceita (usuário, 2026-12-18)

## Contexto
O repositório será publicado como código aberto no GitHub. Era preciso escolher a licença antes do primeiro push.

## Alternativas
1. MIT / Apache-2.0 (permissivas): permitem forks fechados.
2. MPL-2.0 (copyleft por arquivo): meio-termo, menos proteção contra derivados fechados.
3. **GPL-3.0** (copyleft forte): derivados distribuídos devem permanecer livres. Escolhida pelo usuário.
4. AGPL-3.0: cobre uso via rede; irrelevante para um app local sem servidor.

## Decisão
GPL-3.0, identificador SPDX `GPL-3.0-only`. Texto oficial em `LICENSE` (gnu.org, SHA-256 `3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`). Declarada em `Cargo.toml` (`[workspace.package]`, herdada pelos crates) e nos `package.json`.

Confirmado pelo usuário em 2026-12-18: `GPL-3.0-only` (não `-or-later`).

## Consequências
- Toda dependência embutida precisa ser compatível com GPL-3.0. Compatíveis: MIT, BSD, Apache-2.0, ISC, Zlib, MPL-2.0, LGPL, OFL (fonte). Incompatíveis: GPL-2.0-only, licenças proprietárias, SSPL. Verificar na adoção de cada crate/pacote (Fases 2+) e automatizar com `cargo deny` / auditoria de licenças antes da Fase 7.
- Contribuições externas entram sob a mesma licença (inbound = outbound); sem CLA por enquanto.
- Instaladores e builds distribuídos devem incluir `LICENSE` e avisos de terceiros.

## Evidência
`LICENSE` com 674 linhas baixado de https://www.gnu.org/licenses/gpl-3.0.txt em 2026-12-18.
