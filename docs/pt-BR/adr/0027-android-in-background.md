<a href="../../adr/0027-android-in-background.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0027-android-in-background.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0027 — Android: sincronização com o app fechado, avisos e backup no Drive

Status: aceito em 2026-12-26, com autorização do usuário para avançar da Fase 4 à 7 sem esperar os gates. **O gate da Fase 6 não foi aprovado**: falta usar num celular de verdade (docs/PENDING_TESTS.md).

## Contexto
A prévia do ADR 0024 só recebia mensagens com o app na tela e não tinha backup. O Android encerra ou congela apps fora da tela, e o perfil do MailFlow só pode estar aberto em um lugar por vez (bloqueio de instância).

## Alternativas
| Ponto | Opções | Escolha |
|---|---|---|
| Quando rodar | serviço permanente com IDLE; push do Google; **tarefa periódica do sistema** | não deixa processo residente, não depende de servidor nem do Google, e o Android decide a hora pela bateria |
| Biblioteca | WorkManager; **JobScheduler** | já faz parte do Android 7 em diante; nenhuma dependência nova |
| Onde rodar | no processo do app; **processo próprio (`:sync`)** | no mesmo processo, abrir a tela durante a tarefa registraria duas vezes o contexto do Android e disputaria o perfil |
| App aberto no meio da tarefa | esperar terminar; **a tarefa sai na hora** | a gravação resiste a interrupção (ADR 0007), então sair não perde mensagem e a tela abre logo |

## Decisão
- Desligado por padrão. Liga em Configurações, Avisos. A permissão de notificação só é pedida nesse momento.
- Tarefa a cada 15 minutos ou mais, com rede, mantida ao reiniciar o aparelho.
- **App fechado:** o processo próprio abre o perfil, sincroniza as contas que já completaram uma sincronização e não têm erro de senha ou certificado, organiza as conversas, faz uma rodada entre dispositivos e sai. Não envia por SMTP e não aplica ações no servidor.
- **App aberto fora da tela:** o perfil está ocupado. A tarefa se liga ao processo do app, o que o descongela, e ele mesmo sincroniza.
- **Abrir o app durante a tarefa:** o app deixa um pedido na pasta de cache; a tarefa o vê em até 50 ms e encerra. Se havia trabalho em andamento, o app confere todos os arquivos ao abrir, como depois de uma queda.
- **Aviso:** quantidade e até quatro remetentes. Na tela bloqueada, só a quantidade. Assunto e texto nunca aparecem. Conta o que chegou desde o último aviso ou uso do app, em conversa não lida e visível, com data dos últimos dois dias.
- **Backup:** a seção aparece no Android só com o Google Drive. A credencial é lida do arquivo escolhido e o login abre no navegador do celular. Volta por conta ou por conversa; trocar o perfil inteiro fica só no computador.
- Cópias de anexos sem rascunho que as cite são apagadas ao abrir o app (pendência do ADR 0024).

## Consequências e limites
- O horário é do Android: com pouco uso ou economia de bateria, pode demorar horas. Alguns fabricantes bloqueiam tarefas de apps pouco usados.
- "Forçar parada" nas configurações do Android cancela a tarefa até desligar e ligar os avisos.
- Mensagem na fila de envio espera o app abrir.
- Importar, exportar e backup em pasta continuam só no computador: dependem de escolher pastas do sistema.

## Evidência
Emulador do Android 15 (x86_64, imagem do Google) com GreenMail, compilação de teste:
- app fora da tela, congelado pelo sistema e fechado: a mensagem chegou e o aviso apareceu nos três casos;
- app aberto durante uma sincronização com 250 mensagens novas: a tarefa saiu, uma gravação incompleta foi descartada e, no fim, 330 mensagens no servidor e 330 no aparelho;
- a tarefa continuou agendada depois de reiniciar o emulador.

A compilação final (otimizada e reduzida) foi instalada por cima da de teste no emulador: abriu com os mesmos dados, ligou os avisos e avisou com o app fechado. Nela, o botão da credencial abriu o navegador, e um arquivo errado escolhido em Downloads foi lido e recusado.

**Não testado:** celular de verdade, economia de bateria, intervalo real ao longo de horas, Google Drive e login pelo navegador no Android.
