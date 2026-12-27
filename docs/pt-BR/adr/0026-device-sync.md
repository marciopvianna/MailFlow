<a href="../../adr/0026-device-sync.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0026-device-sync.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0026 — Sincronização entre dispositivos

Status: aceito em 2026-12-26, com autorização do usuário para avançar da Fase 4 à 7 sem esperar os gates. **O gate da Fase 5 não foi aprovado**: falta usar em dois computadores de verdade e no Google Drive real (docs/PENDING_TESTS.md).

## Contexto
A spec §11 pede eventos imutáveis, ordem lógica, conflito determinístico e um só dispositivo principal em contas POP3, sem copiar o SQLite e sem depender de servidor próprio.

## Alternativas
| Ponto | Opções | Escolha |
|---|---|---|
| Transporte | servidor próprio; ponto a ponto; **pasta em comum ou Google Drive** | reaproveita o `Destination` do backup, não exige processo residente nem porta aberta |
| Dados | copiar o SQLite; biblioteca CRDT; **registros com última operação lógica** | os dados são poucos campos independentes; não justifica uma dependência |
| Achar mudança local | gatilho em cada comando; **comparar a tela com o último valor vigente** | um comando novo que esqueça o gatilho não perde mudança; custo medido abaixo |
| Rascunho editado em dois lugares | vale o último; **guardar os dois** | texto escrito pelo usuário não some |
| Chave | a do backup; **uma própria** | quem entra na sincronização não ganha o backup inteiro |

## Decisão
- Crate `mailflow-sync` (arquivos e rodada) e `mailflow_storage::sync` (registros, conflitos e projeção). Protocolo em docs/SYNC_PROTOCOL.md.
- Viajam: pastas do app; fixada, acompanhar, arquivada e pasta de cada conversa; rascunhos; remetentes com imagem liberada; lida e não lida de POP3; quem recebe cada conta POP3; nomes dos dispositivos; e, se ligado, os `.eml` de contas POP3, importados e enviados por conta POP3.
- Não viajam: senhas, contas, aparência, anexos de rascunho (aparece o nome, como faltando) e `.eml` de conta IMAP, que cada dispositivo busca no servidor.
- **POP3:** só o dispositivo principal baixa e só ele pode aplicar a retenção. Trocar é um clique em "Receber aqui". O outro já conhece os UIDL, então não baixa de novo.
- **Retenção (ADR 0022):** com a sincronização ligada, conta IMAP não remove nada, porque os outros leem de lá. Conta POP3 só remove com tudo publicado, a última rodada certa e neste dispositivo. As condições do backup continuam valendo.
- Mensagem enviada chega aos outros como mensagem guardada. Não passa pela fila: nenhum evento envia e-mail.
- Banco restaurado, ou cópia do perfil em uso, ganha identidade nova na primeira rodada; repetir a numeração faria os outros ignorarem as mudanças.

## Consequências e limites
- Retirar um dispositivo é cooperativo: ele para ao se conectar. Não apaga o que já está nele nem troca a chave. Aparelho perdido com a chave no cofre: criar outra sincronização.
- O lugar comum só cresce em mensagens; os lotes de eventos são consolidados. Sair não apaga os arquivos de lá.
- Mensagem enviada por conta IMAP cujo servidor não guardou cópia fica só onde foi enviada.
- Com o compositor aberto num rascunho que chega alterado, salvar depois grava por cima da versão recebida.
- Resposta a convite (`invite.responded`) não viaja como evento: o outro dispositivo a lê do e-mail de resposta, quando está no servidor.
- Rodada a cada 2 minutos com o app aberto; no Drive, uma listagem por rodada.

## Evidência
- `crates/mailflow-sync/tests/devices.rs`, 14 cenários com 2 ou 3 perfis: fora de ordem, repetido, pasta criada duas vezes, apagar contra renomear, rascunho simultâneo, queda em cada operação do destino, arquivo estragado ou com nome de outro dispositivo, consolidação, dispositivo atrasado, retirado, banco restaurado. Trabalho aleatório de 3 dispositivos convergiu em 60 de 60 sementes.
- `mailflow-drive`: dois dispositivos pelo Drive **simulado**, ao lado de um backup, sem um achar o outro.
- Duas janelas reais no Windows 10, com GreenMail e uma pasta local: criar, recusar chave errada, entrar, pasta e fixada nos dois sentidos, retirar e sair.
- Procurar mudanças numa caixa sintética de 15 mil conversas, com 5,9 mil valores sincronizados: 224 ms na primeira vez; sem mudança, mediana de 77 ms e pior de 92 ms (9 rodadas, compilação de teste).
- **Não testado:** dois computadores diferentes, pasta de rede, OneDrive ou Syncthing, Google Drive real, Linux e Android.
