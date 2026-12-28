<a href="CHANGELOG.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="CHANGELOG.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/). Versões seguem [SemVer](https://semver.org/lang/pt-BR/) a partir da primeira versão pública.

As notas de cada versão estão em [docs/releases](docs/pt-BR/releases/).

## Ainda não publicado

- Arrastar uma conversa na lista: para a esquerda exclui, para a direita marca como lida.
- Selecionar várias conversas, ou todas da lista, para excluir, arquivar, marcar como lida ou não lida, pôr estrela, fixar, acompanhar ou mover para uma pasta. Excluir e arquivar podem ser desfeitos.
- A lista fica onde estava depois de uma ação, em vez de voltar ao topo.

## 0.6.0 (2026-12-28)

- Avisos, boletins e ofertas aparecem na conversa como foram montados, ajustados à largura da tela. O menu "⋯" troca para só o texto.
- Os links desses e-mails e do "Ver original" abrem no navegador, depois que o app mostra o endereço.
- "Cancelar inscrição" abre a página da empresa, quando o e-mail informa uma.
- **Corrigido, importante:** as perguntas de confirmação do app não apareciam, e a ação seguia. Isso incluía desconectar conta, excluir pasta ou rascunho, reenviar mensagem, enviar sem assunto e confiar num certificado.
- Corrigido: no celular, o "Ver original" espremia as tabelas, uma letra por linha.

## 0.5.0 (2026-12-27)

- Android: importar `.eml` e MBOX, exportar para uma pasta, salvar uma mensagem ou todos os anexos e fazer backup numa pasta, cartão de memória ou pendrive. Um backup feito no celular abre no computador.
- Corrigido: com o app em inglês ou espanhol, um assunto igual a um texto do app, como "Com anexos", aparecia traduzido.
- Corrigido: não era possível salvar os anexos de e-mails importados.

## 0.4.2 (2026-12-27)

- Contas do Google: o cadastro e a troca de senha mostram como criar a senha de app, com os botões que abrem as páginas certas. O app avisa quando a senha digitada não é uma senha de app e aceita o código com espaços.
- Windows: o app usa cerca de 18 MB a menos de memória, desenhando sem a placa de vídeo.
- Corrigido: em janela estreita, os dados da conta em Configurações apareciam espremidos.

## 0.4.1 (2026-12-27)

- Segurança, só no Linux: atualizado o componente que conversa com o cofre de senhas do sistema (`zbus`, RUSTSEC-2026-0724). As senhas salvas continuam funcionando.

## 0.4.0 (2026-12-27)

- O app agora fala português, inglês e espanhol. Ele segue o sistema, e dá para escolher em Configurações, Aparência.
- Instalador do Windows nos três idiomas.
- Citações e assinaturas de e-mails em espanhol são reconhecidas, e a pesquisa aceita operadores em espanhol.
- Corrigido: o seletor de contas podia aparecer vazio no topo da lista.
- Documentação em inglês e português.

## 0.3.0 (2026-12-27)

- Computador: os detalhes da conversa mostram a assinatura de cada pessoa, com cargo, empresa, telefone, e-mail e site, e botão de copiar. "Ver original" mostra a assinatura como foi enviada.

## 0.2.1 (2026-12-26)

- Android: Configurações virou uma lista em grupos, com a situação de cada item. Cada um abre em tela própria, e o Voltar retorna à lista.

## 0.2.0 (2026-12-26)

- Corrigido: mensagens de contas POP3 eram baixadas, mas não apareciam nas conversas.
- Sincronização de pastas, marcas e rascunhos entre aparelhos, por pasta ou Google Drive.
- Mensagem nova em segundos com o app aberto (IMAP IDLE).
- Estrela e mover também no servidor; excluir pastas; propostas de outro horário nos convites.
- Android: receber com o app fechado, avisos e backup no Google Drive.
- Windows: versão portátil. Aviso de versão nova, desligado por padrão.
- Correções de acessibilidade para teclado e leitores de tela.

## 0.1.2 (2026-12-26)

- Android com assinatura definitiva: as próximas versões instalam por cima.
- Reconectar uma conta não repete mais as conversas.
- Escolha das pastas de Lixeira e Arquivo quando o servidor não informa.
- Contas desconectadas e importados podem sair da lista sem apagar nada.

## 0.1.1

- Android: ícone do MailFlow no lugar do padrão.

## 0.1.0

- Primeira versão para Windows, Linux e Android (prévia).

## Antes da 0.1.0

### Fase 4: Proteção

- Backup local em Configurações → Backup: cópia incremental, compactada e criptografada numa pasta à escolha, todo dia, toda semana ou manual, com cada lote lido de volta e conferido (migration 0011, ADR 0017).
- Chave de recuperação guardada no cofre do sistema e com o usuário, com confirmação; "Conferir tudo" abre a cópia inteira.
- Restauração para um dia anterior ou em outro computador, sempre numa pasta nova, com volta ao perfil anterior.
- Contador de conversas não lidas na barra lateral.
- Filtros da lista num botão dentro da busca, com contagens; pastas e subpastas no menu do título. A última escolha volta ao reabrir, e a busca respeita o filtro em uso.
- Importação de EML, MBOX, Maildir e perfis do Thunderbird em Configurações → Importar, para uma conta ou um arquivo separado, sem repetir o que já existe (migration 0012, ADR 0018).
- Subpastas: "+" em cada pasta, até cinco níveis; abrir uma pasta mostra também o que está nas de dentro.

### Fase 3: Conversas

- Motor de conversas sobre os `.eml` reais: extração, agrupamento por Message-ID/In-Reply-To/References e busca FTS, retomáveis (ADR 0011). Gmail "Todos os e-mails" sem baixar duas vezes (X-GM-MSGID, ADR 0010 adendo).
- Linha do tempo só com o texto escrito em cada mensagem, sem histórico citado nem assinatura; "Mostrar texto completo" quando algo foi omitido.
- "Ver original": abre o e-mail formal (HTML sanitizado com ammonia) numa janela própria, no visualizador isolado; imagens externas bloqueadas e contadas (ADR 0009 adendo).
- Progresso da sincronização e da organização das conversas no indicador da barra lateral, com botão "Verificar novos e-mails".
- Responder, responder a todos e encaminhar na conversa, com citação, encadeamento (In-Reply-To/References), Cc e anexos (ADR 0012).
- "Carregar imagens" e "Sempre carregar deste remetente" no e-mail original e na pré-visualização da assinatura; as imagens são baixadas pelo app e embutidas, e a janela continua sem rede.
- Assinatura por conta (Configurações → Contas), em texto simples ou HTML colado, com pré-visualização isolada; com HTML o envio vai em texto + HTML.
- Pastas e marcadores do servidor como filtros no menu "Mais" da lista (Caixa de entrada, Com estrela, Enviados, Spam, Lixeira, marcadores), com contagem de conversas e não lidas; o painel de contexto mostra onde a conversa está no servidor. Conversas só de Spam/Lixeira ficam fora da lista padrão e da busca (migration 0007, ADR 0011 adendo 2).
- Busca em assunto, remetente, destinatários, nomes de anexo e texto, com operadores (`de:`, `para:`, `assunto:`, `anexo:`, `tem:anexo`, `antes:`, `depois:`, `"frase exata"`), limitada à conta ou pasta escolhida e com o termo marcado no trecho (migration 0008, ADR 0013).
- Corrigido: busca por texto com pontuação (endereço de e-mail, palavra com hífen) nunca encontrava nada.
- Ações da mensagem (Responder, Encaminhar, Mostrar texto completo, Ver original) num botão "⋯" ao lado do balão, com transição curta e uso por teclado.
- Sincronização IMAP abre só as pastas que mudaram: o estado de todas vem de um comando (LIST-STATUS) ou de um STATUS por pasta. Numa pasta alterada, só os UIDs novos são listados; a lista inteira só é comparada quando a contagem não fecha. Tempos por etapa em `logs/sync.log` (só números).
- Compositor redesenhado: uma caixa com abas, destinatários, texto que cresce com o conteúdo, anexos e rodapé.
- Largura da lista de conversas ajustável arrastando a divisória, pelas setas do teclado ou com duplo clique para o padrão.
- A lista de conversas pode ser encolhida até um quadro só com iniciais, horário e não lidas; a lupa no topo expande de novo.
- A resposta da conversa vai a todos por padrão. O botão "⋯" ao lado do anexo troca para Responder ou Encaminhar, e o rascunho guarda modo e destinatários ao trocar de conversa.
- Sincronização sem novidades no Gmail usa 1 comando em vez de 4, e "Todos os e-mails" deixa de ser reaberta sempre (ADR 0010).
- Convites `.ics` reais na conversa e na Agenda: versões novas, cancelamentos, dia inteiro, fuso e repetição. Aceitar, Talvez e Recusar enviam a resposta por e-mail ao organizador e mostram o resultado do envio (migration 0009, ADR 0014).
- Configurações em seções (Contas, Aparência, Armazenamento, Privacidade, Sobre), com o estado de cada uma na lista e um editor por vez em cada conta. Trocar a senha testa a conexão antes.
- Sem a barra do Windows: minimizar, maximizar e fechar ficam dentro da janela; os cabeçalhos arrastam a janela e o duplo clique maximiza.
- Mensagem nova, Cco e rascunhos guardados sozinhos no computador, em Mais, Rascunhos (migration 0010, ADR 0015).
- Contatos a partir das mensagens, com busca, conversas de cada pessoa e sugestões ao digitar destinatários (ADR 0016).
- Fixar, acompanhar e mover conversas para pastas do app, por clique direito, pelo "⋯" da conversa ou arrastando até a pasta, com Desfazer. Só neste computador: nada muda no servidor.
- Salvar um anexo ou todos, com nome de arquivo seguro e a marca de origem da internet do Windows. A conversa mostra todos os anexos da mensagem, não só o primeiro.
- O quadro da lista mostra as iniciais da pessoa, não do assunto, e cada pessoa tem sempre a mesma cor.
- Encaminhar deixa de descartar anexos marcados como "inline" que não são imagens (comum no Apple Mail).
- Testes de integração do motor não colidem mais quando começam no mesmo instante (pasta temporária e usuário por UUID).

### Fase 2: Mail Core (gate aprovado em 2026-12-18)

- Contas reais IMAP ou POP3 + SMTP com senha ou senha de app, em Configurações → Contas, com predefinições Gmail e GMX, teste de conexão e fixação de certificado (ADR 0010).
- Crates `mailflow-mail` (TLS, IMAP, POP3 próprio, SMTP, MIME) e `mailflow-engine` (sincronização incremental e fila de envio).
- Nada é apagado no servidor; mensagens que somem ficam marcadas, nunca removidas localmente.
- Envio com estados aceito, falhou e incerto; incerto nunca é reenviado sem decisão do usuário.
- Migration 0003 (schema v3). Deduplicação de `.eml` só contra um gêmeo íntegro no disco (corrige perda possível com gêmeo corrompido).
- Dados do WebView2 dentro do perfil (`cache/webview`).
- Testes de integração contra GreenMail em Docker, também no CI Linux.
- Validado em conta Gmail real: 14.559 mensagens sem duplicar, segunda sincronização sem novas, envio aceito.
- Corrigido: botão preso em "Sincronizando…" depois da sincronização automática.

### Fase 1: fundação (gate aprovado em 2026-12-18)

- Perfil de dados: pasta padrão, modo portátil (arquivo `portable`), pasta escolhida em Configurações (nova ou vazia, vale no próximo início) e `MAILFLOW_DATA_DIR`; recusa de unidade de rede, mídia removível e pastas sincronizadas; bloqueio de instância (ADR 0006).
- Armazenamento `.eml` durável com journal, publicação sem sobrescrever, deduplicação e recuperação rápida/completa; migration 0002 (ADR 0007).
- Cofre do SO no crate `mailflow-vault` (ADR 0008).
- Visualizador isolado (`mfview`, iframe sandbox, CSP de resposta) e WebView sem rede no release; autoteste no WebView2 real (ADR 0009).
- Tela Configurações (Aparência, Contas, Armazenamento, Segurança, Sobre); eventos `storage_recovered` e `storage_warning`.
- Teste automatizado de contraste dos tokens; foco na faixa cobalto passa a usar o limão; novo token `--mf-control-line`.
- CI no GitHub Actions (Windows e Linux) com auditoria de dependências.

### Licença

- Projeto licenciado sob GPL-3.0-only (`LICENSE`, ADR 0005). Gate da Fase 0 aprovado em 2026-12-18.

### Fase 0: viabilidade

- Regras permanentes do projeto (`CLAUDE.md`) e documentação técnica inicial em `docs/`, com ADRs 0001 a 0004.
- Workspace Rust: `mailflow-core` (contratos e validação) e `mailflow-storage` (SQLite com WAL, FTS5, migrations versionadas e gerador sintético determinístico).
- App desktop Tauri 2 + Svelte 5: lista e linha do tempo virtualizadas, pastas personalizadas, filtros, busca, Agenda de convites `.ics` (lista, mês e modo ampliado), cartão de convite, tema e densidade.
- Identidade visual "Cobalto e limão" e logotipo avião de papel (`packages/design-system`).
- Segurança: CSP restritiva, capability mínima (`core:default`), erros de armazenamento não expostos à interface.
- Benchmarks: `mailflow-sqlbench` (consultas), `scripts/bench-windows.ps1` (memória da árvore de processos, início, CPU), `scripts/bench-linux.sh` (escrito, não executado) e referência do Thunderbird sem contas.
- WebView2 iniciado com `--js-flags=--optimize-for-size`, que reduziu a memória ociosa medida em cerca de 35 MB.
