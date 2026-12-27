<a href="../../adr/0021-google-drive-backup.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0021-google-drive-backup.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0021 — Backup no Google Drive

- **Status:** aceita (exceção do servidor local aprovada pelo usuário em 2026-12-24), implementada (Fase 4, item 4.4). **Testada só contra um Drive simulado**; nenhuma conta real foi usada.

## Contexto
A spec §10 pede backup direto na API do Google Drive, sem o Drive para computador, com envio retomável e permissão mínima. O contrato `Destination` do ADR 0017 já previa outro destino.

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Permissão | `drive` (tudo), `drive.appdata` (pasta oculta), **`drive.file`** | `drive.file`: só arquivos criados pelo MailFlow, classificada pelo Google como não sensível, e a pasta fica visível para o usuário |
| Volta do login | esquema próprio de URL, copiar e colar, **127.0.0.1** | 127.0.0.1, recomendado pelo Google para computador; o Google já não aceita copiar e colar |
| Credencial | embutir no app; **o usuário cria a dele** | Do usuário: o repositório é público e o app ainda não é distribuído. Uma credencial oficial pode entrar depois |
| Achar arquivos | por nome e pasta; **propriedades privadas do app** | Propriedades: o Drive aceita nomes repetidos |
| Conferir o envio | baixar tudo de novo; **SHA-256 informado pelo Google** | SHA-256. Se o Google não o informar, o arquivo é baixado e conferido |

## Decisão
- Crate `mailflow-drive`: login, API e destino. Usa `ureq` e `rustls`, que o app já tinha.
- **Exceção à regra de não ter servidor HTTP local:** escuta em 127.0.0.1, porta sorteada, aberta só durante o login e por no máximo cinco minutos. Só aceita a resposta com o `state` sorteado; o resto recebe 404. Fecha antes de trocar o código pelo token.
- PKCE S256. Credencial e token de renovação no cofre do SO, sob o id do backup. O token de acesso fica só na memória.
- Envio em partes de 8 MiB, lidas do disco. Após uma falha, o app pergunta ao Google quanto chegou e continua dali. Espera entre tentativas: 1 a 32 s, com variação.
- Leitura interrompida continua por `Range`. Falta de rede é "sem conexão", nunca "cópia danificada".
- Parar de usar apaga a credencial e o token deste computador; as cópias ficam no Drive.

## Consequências
- O usuário precisa criar uma credencial. O modo pessoal do Google Cloud faz isso quase num passo e não vence em 7 dias.
- Em outro computador é preciso o mesmo JSON. Saída alternativa: baixar a pasta pelo site e restaurar como pasta local.
- A permissão deixa o MailFlow apagar os próprios arquivos. Ele só apaga pontos antigos, conforme a regra do ADR 0017, um envio que não conferiu ou uma versão substituída.
- Enviar um pacote exige lê-lo três vezes do disco (hash, envio e conferência).

## Evidência
- `crates/mailflow-drive/tests/drive.rs`, com servidor simulado: ida e volta idêntica; conexão cortada no meio da parte; resposta perdida sem duplicar; sessão perdida; arquivo corrompido recusado; token vencido e acesso retirado; API desativada; espaço esgotado em cada gravação; sem rede; pacote apagado refeito; backup apagado não é recriado; cancelar durante a espera; respostas forjadas no login.
- Google real, com credencial inventada (`--ignored`): conexão segura e recusa reconhecidas.
- Tela conferida na janela do app, com perfil de teste.
- **Não testado:** login real, envio real, velocidade, memória durante o envio, Linux.

Fontes: [OAuth para computador](https://developers.google.com/identity/protocols/oauth2/native-app), [envio retomável](https://developers.google.com/workspace/drive/api/guides/manage-uploads), [permissões](https://developers.google.com/workspace/drive/api/guides/api-specific-auth), [modo pessoal](https://support.google.com/cloud/answer/15544987#personal-mode-onboarding), [limites](https://developers.google.com/workspace/drive/api/guides/limits). Consultadas em 2026-12-24.
