<a href="CLAUDE.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="CLAUDE.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# MailFlow — regras permanentes do projeto

Especificação oficial: [docs/MASTER_SPEC.md](docs/pt-BR/MASTER_SPEC.md). Em caso de conflito, as decisões registradas em [docs/adr/](docs/pt-BR/adr/) prevalecem sobre a spec (ex.: ADR 0002 substitui os tokens da §4.5; ADR 0004 revisa o não objetivo de calendário).

## Prioridades (nesta ordem)
1. Não perder e-mails. Nenhuma remoção remota sem as condições da política de retenção (spec §9) satisfeitas e testadas.
2. Não expor dados: nada de segredos, bodies, assuntos ou destinatários em logs, eventos IPC, commits ou fixtures.
3. Não confundir backup com sincronização (módulos, formatos e pastas separados).
4. Não reintroduzir navegação clássica: a barra lateral contém **apenas** Conversas, Contatos, Agenda (convites .ics), pastas personalizadas e Configurações/Contas, mais um indicador de sync. Caixa de entrada, Enviados, Arquivados, Spam, Lixeira, Rascunhos, Saída, Com estrela, Não lidos, Importantes ficam em filtros, menus e pesquisa.
5. Leveza antes de efeito visual. Meta: ≤ 150 MB de RAM total (todos os processos, incluindo WebView) em uso normal.
6. Não afirmar suporte, integração ou desempenho sem teste executado. Distinguir sempre: medido, mock, não testado, bloqueado.

## Processo
- Trabalhar por fases (docs/ROADMAP.md). **Não iniciar a próxima fase sem gate aprovado pelo usuário.**
- Cada entrega termina com: objetivo e escopo; alterações e decisões (com alternativas); comandos; testes executados e resultado real; medições de desempenho, limitações e riscos; critérios concluídos/pendentes; próximo passo.
- Decisão reversível: escolher a opção mais simples, registrar a hipótese e seguir. Decisão bloqueante: apresentar opções e pedir decisão.
- Decisões de arquitetura viram ADR em `docs/adr/NNNN-titulo.md` (contexto, alternativas, decisão, consequências, status, evidência).
- A documentação existe em inglês (padrão) e português (`docs/pt-BR/`). Uma mudança entra nos dois idiomas no mesmo commit; `node scripts/docs-idiomas.mjs` confere os pares e os links.
- Consultar documentação oficial atual antes de decisões que dependem de versão (Tauri, Svelte, IMAP/POP3/SMTP, SQLite, OAuth, Google Drive, Android).
- Commits pequenos e coerentes; nada de TODO crítico, placeholder vendido como funcionalidade ou erro silencioso.

## Stack (ADR 0001, status no próprio ADR)
- Tauri **2.x estável** (não usar 3.x alpha), core Rust independente do Tauri, Svelte 5 + TypeScript + Vite, CSS nativo com tokens, SQLite + FTS5 (rusqlite `bundled`).
- Proibido no runtime: servidor HTTP local (exceção única: a volta do login OAuth do Google em 127.0.0.1, só durante o login; ADR 0021), Docker, Redis, Node/Python auxiliares, processos residentes sem finalidade, WebGL, animações contínuas. Node só no build.
- Não voltar ao Electron. Se a meta de memória falhar de forma persistente, ADR comparando Slint/Qt antes de consolidar a UI.

## Arquitetura
- Monólito modular local-first. UI consome DTOs paginados por cursor via commands tipados; nunca acessa banco, credenciais ou protocolos.
- Crates em `crates/` só quando há responsabilidade real (não criar crate vazio). Dependências apontam para `mailflow-core` (traits); adaptadores implementam infraestrutura.
- Nunca enviar bodies completos, anexos ou base64 pelo IPC. Eventos são resumos/diffs.

## Armazenamento e e-mail
- `.eml` completos são a fonte original e **imutáveis** após persistidos: reprocessar metadados, nunca reescrever bytes.
- Escrita: temporário na mesma partição → hash/tamanho por blocos → fsync → rename atômico → registro no banco; recuperação de órfãos testada.
- Nome de arquivo = UUID; nunca assunto/remetente/caminho vindo do conteúdo. Sem BLOBs de anexo no SQLite.
- IMAP: identidade = (conta, mailbox, UIDVALIDITY, UID). Sem EXPUNGE abrangente. POP3: UIDL; sem exclusão automática se UIDL não for confiável.
- SMTP não garante entrega: nunca exibir recibo inexistente; falha ambígua após DATA não reenvia automaticamente.
- Convites .ics: só leitura/resposta iTIP (REPLY). Sem CalDAV no MVP.

## Segurança
- HTML de e-mail é sempre não confiável: sanitizar, visualizar isolado sem IPC, bloquear scripts, navegação e recursos remotos; imagens externas só com confirmação.
- Conteúdo de e-mail só pelo protocolo `mfview` em iframe `sandbox=""` (sem `allow-scripts`/`allow-same-origin`): sem sandbox o iframe recebe o IPC do Tauri (ADR 0009). O WebView do release roda sem rede; recurso remoto confirmado é buscado pelo backend. Rodar `scripts/selftest-isolation.ps1` após mudar o visualizador, a CSP ou o WebView2.
- Credenciais só no cofre do SO; nunca em texto puro, código, logs ou backups.
- Capabilities Tauri mínimas, CSP restritiva, devtools desligadas no release.
- Nunca rodar testes destrutivos contra contas reais/pessoais; só contas de teste autorizadas.

## Desempenho
- Listas e timeline virtualizadas; paginação por cursor; HTML original só sob demanda; caches LRU limitados por bytes.
- Medir antes/depois de cada dependência relevante. Relatar mediana, p95 e pico, incluindo processos filhos da WebView. Nunca ocultar estouro.

## Ambiente de desenvolvimento (Windows)
- Repositório em disco local, fora de pastas sincronizadas por terceiros como Google Drive, OneDrive ou Dropbox (ADR 0003). Dados de dev/benchmark em `%LOCALAPPDATA%\MailFlow-dev`, nunca no repo.
- Ferramentas: Rust stable MSVC (`%USERPROFILE%\.cargo\bin`), VS Build Tools 2022 (C++), Node 22, pnpm 10 (`%APPDATA%\npm`).
- Comandos: ver [docs/DEVELOPMENT.md](docs/pt-BR/DEVELOPMENT.md). Linux e Android não estão disponíveis nesta máquina: não inventar resultados para eles.

## Design (ADR 0002, docs/DESIGN_SYSTEM.md)
- Paleta Cobalto e limão via CSS custom properties em `packages/design-system/tokens.css`; claro/escuro/sistema sem duplicar a UI.
- Faixa de navegação sólida cobalto, aba ativa fundida à lista, painéis encostados com linhas finas. Sem sombras decorativas, degradês, cartões flutuantes, blur ou transparência por padrão.
- Limão (#D4EC5A) só para o que pede atenção (não lidas, ação principal, convite sem resposta); texto sobre limão sempre grafite.
- Fonte Atkinson Hyperlegible Next embutida localmente (sem rede). Logo: avião de papel (`packages/design-system/brand/`).
- Animações curtas via transform/opacity/grid-template-columns, desligadas em `prefers-reduced-motion`.
