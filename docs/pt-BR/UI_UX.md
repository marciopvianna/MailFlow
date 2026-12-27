<a href="../UI_UX.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="UI_UX.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# UI/UX

Tokens e componentes: [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md). Layout aprovado: ADR 0002.

O app existe em português, inglês e espanhol (ADR 0029).

## Navegação
- **Faixa lateral:** marca, Nova conversa, Conversas, Contatos, Agenda (com contador de convites sem resposta), Pastas (hierarquia; selo "IMAP" para pastas do servidor), Configurações, indicador de sync.
- **Proibido na faixa:** Caixa de entrada, Enviados, Arquivados, Spam, Lixeira, Rascunhos, Saída, Com estrela, Não lidos, Importantes.
- **Filtros rápidos na lista:** Todas, Não lidas, Fixadas, Acompanhar, Com anexo; menu **Mais** com Arquivadas, Rascunhos, Fila de saída, Enviadas por mim, Spam, Lixeira, Gerenciar pastas do servidor.
- Seletor de conta no topo da lista (Todas as contas / uma conta).

## Fluxos principais
1. **Ler conversa:** selecionar na lista → timeline carrega as 20 mais recentes; rolar para cima pagina por cursor mantendo a âncora.
2. **Responder:** composer em linha; Enter quebra linha; Ctrl+Enter envia; estados Enviando → Entregue ao servidor de envio / Falhou / Incerto. Nunca "lido" ou "entregue ao destinatário".
3. **Organizar:** arrastar conversa para pasta (com alternativa por menu/teclado e Desfazer); pastas locais vs IMAP claramente distintas.
4. **Buscar:** Ctrl+K foca a busca; resultados paginados de pessoas, conversas e mensagens.
5. **Agenda (ADR 0004):**
   - Item Agenda → coluna da lista mostra **Lista** (próximas reuniões por dia, a partir de hoje) ou **Mês** (grade com pontos por reunião; ponto limão = sem resposta; clicar no dia lista as reuniões dele).
   - **Ampliar calendário** (só no Mês): a conversa sai de cena e a grade ocupa a área, com as reuniões escritas dentro dos dias. Clicar numa reunião abre a conversa do convite e a grade volta ao tamanho normal. "Mostrar conversa" faz o mesmo sem abrir reunião. Sair da Agenda ou voltar à Lista desfaz a ampliação.
   - Clicar numa reunião (lista ou grade) abre a conversa onde o convite chegou.
6. **Responder convite:** cartão na timeline com Aceitar (primário, limão), Talvez, Recusar → vira "Você aceitou" + "Alterar resposta"; uma linha compacta registra a resposta na conversa ("Você aceitou o convite. A resposta foi enviada a Carlos Mota."). REPLY recebidos de outros aparecem como linhas compactas ("Ana Ribeiro aceitou o convite").

## Estados
Vazio (convite para agir, ex.: "Nenhuma conversa com esse filtro. Escolha Todas para ver tudo."), carregando (sem bloquear a UI), erro de conexão (o que houve + como resolver), offline, dados sintéticos (faixa de aviso fixa na Fase 0).

## Acessibilidade
Foco visível (anel limão escuro/claro), navegação por teclado em listas (setas, Enter, Home/End), alvos ≥ 36 px (44 px em toque), dias do calendário acionáveis por Enter/Espaço, rótulos ARIA em contadores ("2 não lidas"), contraste AA, zoom/DPI, `prefers-reduced-motion`.

## Android (fase 6)
Tela única com navegação de volta; faixa vira menu retrátil; Agenda em lista por padrão. Não é a redução dos três painéis.
