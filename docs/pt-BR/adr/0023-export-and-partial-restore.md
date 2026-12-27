<a href="../../adr/0023-export-and-partial-restore.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0023-export-and-partial-restore.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0023 — Exportar `.eml` e restaurar só uma parte

- **Status:** aceita, implementada (Fase 4, item 4.7).

## Contexto
A restauração do ADR 0017 monta um perfil inteiro. Quem perdeu uma conversa não quer trocar de perfil. E os e-mails precisam poder sair do MailFlow num formato aberto (spec §7).

## Alternativas
| Questão | Opções | Escolha |
|---|---|---|
| Restaurar em parte | perfil temporário para o usuário comparar; **acrescentar ao perfil em uso** | Acrescentar só o que falta, pelo mesmo caminho da importação (ADR 0018) |
| Nome dos arquivos | assunto; **data e identificador** | Data e identificador: nada do conteúdo vira nome de arquivo. O assunto vai na lista |
| Formato | MBOX; ZIP; **uma pasta com um `.eml` por mensagem** | `.eml`: bytes originais, abrem em qualquer programa |

## Decisão
- **Exportar** uma mensagem, uma conversa, uma pasta do MailFlow, uma conta ou tudo. Os bytes são os guardados, com o hash conferido um a um. Vai para uma pasta nova, com `lista.csv` (arquivo, data, conta, remetente, assunto, SHA-256). Campos que uma planilha leria como fórmula recebem um apóstrofo. Spam e Lixeira só entram quando pedidos um a um.
- **Restaurar em parte:** o banco do ponto escolhido é aberto numa cópia temporária, apagada no fim e no início do app. O usuário escolhe a conta e, se quiser, procura a conversa. Só os pacotes necessários são lidos.
- As mensagens voltam para a mesma conta; se ela não existe mais, para a de mesmo endereço; senão, para o arquivo local. O que já existe não entra de novo. Nada é enviado ao servidor.

## Consequências
- A pasta exportada não é criptografada. A tela avisa.
- Mensagem que está na Lixeira do MailFlow conta como existente: não reaparece na lista.
- Fixar, pasta e acompanhar não voltam na restauração em parte; na completa, sim.

## Evidência
- `crates/mailflow-engine/tests/export.rs`: bytes idênticos; arquivo estragado fica de fora e é contado; pasta existente nunca é sobrescrita; com todos os arquivos perdidos, uma conversa volta do backup, e repetir não duplica.
- `crates/mailflow-backup/tests/backup.rs`: leitura parcial, e pacote danificado informado.
