<a href="../../adr/0008-credential-vault.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0008-credential-vault.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0008 — Cofre de credenciais do sistema operacional

- **Status:** aceita para Windows; Linux testado em contêiner (2026-12-27), nunca num computador de verdade

## Contexto
Credenciais só no cofre do SO, nunca em texto puro, código, logs ou backups (spec §12). Sem cofre disponível, pedir nova autenticação.

## Alternativas
1. `keyring` 4.x: a própria documentação orienta apps a usar `keyring-core` + o crate de cada cofre.
2. **`keyring-core` 1.1 + `windows-native-keyring-store` 1.1 (sem features padrão) + `zbus-secret-service-keyring-store` 2.0 (`crypto-rust`, sem tokio nem OpenSSL; 1.0 até a versão 0.4.0)** (escolhida), num crate próprio `mailflow-vault`.
3. Chamar `CredWriteW`/Secret Service diretamente: mais código próprio de segurança sem ganho.
4. Arquivo criptografado com senha mestra: contraria a spec como padrão.

## Decisão
- Serviço `app.mailflow.desktop`; usuário `<uuid-da-conta>:<tipo>` (`password` ou `oauth-refresh`). Nunca o endereço de e-mail como identificador.
- Entradas criadas com `Entry::new_in_store` (sem estado global), segredo de até 8 KiB, erros estáveis (`vault_unavailable`, `vault_locked`, `vault_failure`, `invalid_input`) sem segredo nem identificador.
- `vault_status` faz ida e volta com valor descartável; a tela Configurações → Segurança expõe o teste. Nenhuma credencial real existe na Fase 1.

## Riscos
- O `cargo audit` (2026-12-27) apontou uma vulnerabilidade média no `zbus` 5.19 (RUSTSEC-2026-0724, só Linux, negação de serviço local). Corrigida na 0.4.1 com o `zbus-secret-service-keyring-store` 2.0 (`crypto-rust`), que usa o `zbus` 6. Isso também tirou os crates dessa pilha marcados como sem manutenção em 2026-12-18.
- Persistência no Windows usa o padrão do crate (Enterprise; em máquina fora de domínio equivale à local). Revisar antes de guardar credenciais reais (Fase 2).
- Segredos ficam em `String` sem zeroização na memória.

## Evidência
`crates/mailflow-vault/tests/native.rs` (ignorado por padrão): gravar, ler numa nova instância, apagar e confirmar ausência no Gerenciador de Credenciais real do Windows. **Passou** em 2026-12-18; `cmdkey /list` sem sobras. Testes unitários com o cofre em memória do `keyring-core`.

Linux, 2026-12-27, contêiner Ubuntu 24.04 com GNOME Keyring: o mesmo teste **passou** com a versão 2.0 do store. A 2.0 leu os quatro tipos de credencial gravados pela 1.0, e a 1.0 leu o que a 2.0 gravou: atualizar e voltar mantêm as senhas. KDE Wallet e KeePassXC: não testados.
