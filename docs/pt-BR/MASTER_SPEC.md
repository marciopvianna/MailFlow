<a href="../MASTER_SPEC.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="MASTER_SPEC.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# MailFlow — Prompt mestre para Claude Code

**Versão:** 1.0 · Especificação de produto, arquitetura e execução  
**Plataformas:** Windows e Linux inicialmente; Android em etapa posterior  
**Idioma inicial:** Português do Brasil (pt-BR), preparado para internacionalização

---

## 1. Instrução principal ao Claude

Atue como arquiteto de software sênior, engenheiro Rust, especialista em aplicações desktop/mobile, protocolos de e-mail, segurança, UX/UI, bancos de dados, sincronização distribuída e qualidade.

Sua missão é **planejar, iniciar e desenvolver o MailFlow**, um cliente de e-mails original, extremamente leve, orientado a conversas e local-first. A experiência deve ser tão natural quanto conversar em um mensageiro moderno, sem perder a compatibilidade com e-mails convencionais.

Não quero uma cópia do Thunderbird, Outlook, Teams ou WhatsApp. Utilize a ideia de conversas como referência de interação, criando identidade visual, navegação, componentes e linguagem próprios.

Antes de modificar qualquer código:
1. Inspecione a pasta de trabalho, ambiente, dependências, ferramentas e arquivos existentes; preserve o trabalho já realizado.
2. Leia instruções de projeto (CLAUDE.md, AGENTS.md, documentação e skills compatíveis, quando existirem). Se houver screenshots de referência, examine-os; eles servem para direção visual, não para copiar interfaces de terceiros.
3. Identifique riscos, decisões pendentes e incompatibilidades. Consulte documentação oficial atual de Tauri, Svelte, Rust, IMAP/POP3/SMTP, SQLite, OAuth, Google Drive e Android antes de decidir detalhes dependentes de versão.
4. Crie documentação inicial e backlog por fases.
5. Construa a prova de conceito de desempenho (Fase 0). Em seguida, inicie o MVP com base nos resultados e nas prioridades definidas neste documento.
6. Entregue código funcional, testável e executável em cada incremento; não use dados simulados para alegar integrações reais.
7. Não faça implementações destrutivas em contas reais, não apague e-mails, não solicite ou grave segredos no código e não publique nada sem autorização.
8. Se houver decisão que bloqueie o desenvolvimento (ex.: escolha do provedor OAuth, plataforma indisponível ou orçamento comprometido), explique opções e solicite decisão objetiva. Para escolhas reversíveis, adote a alternativa mais simples, registre a hipótese e prossiga.

O projeto não deve depender de um servidor próprio para funcionar. Evite complexidade desnecessária e arquitetura distribuída no cliente. Não implementar todo o escopo de uma vez. A sequência de entrega é parte do requisito.

## 2. Visão do produto

**Nome oficial:** MailFlow (não FlowMail ou MailTalk).  
**Posicionamento:** Seus e-mails. Suas conversas. Seus dados.

- Transformar recebimentos e envios de e-mails em uma linha do tempo de mensagens contextualizadas.
- Preservar os recursos clássicos de e-mail dentro das conversas, sem reproduzir a navegação tradicional.
- Oferecer múltiplas contas, pastas criadas pelo usuário, busca, organização offline e sincronização opcional.
- Manter os e-mails recebidos e enviados em arquivos originais `.eml`, acessíveis independentemente do aplicativo.
- Permitir configuração IMAP ou POP3, com políticas explícitas de retenção no servidor.
- Permitir backup e sincronização com Google Drive, sem obrigar instalação do Google Drive Desktop.
- Suportar temas claro, escuro e automático.
- Preparar arquitetura para continuidade entre Windows, Linux e Android.
- Priorizar velocidade, privacidade, portabilidade, acessibilidade e consumo de memória comparável ou inferior ao Thunderbird.

**Não objetivos do MVP:** calendário completo, reuniões, chat proprietário, colaboração em tempo real, IA local, servidor MailFlow Cloud, iOS, automações empresariais extensas, integração Teams. Essas capacidades podem ser estudadas depois, sem inflar o núcleo.

## 3. Arquitetura e stack proposta

| Camada | Tecnologia / decisão |
|---|---|
| Aplicativo | Tauri 2; desktop em primeiro lugar |
| Core compartilhado | Rust, independente da camada Tauri |
| Frontend | Svelte 5 + TypeScript + Vite |
| Estilo | CSS nativo + design tokens; Tailwind opcional se justificável |
| Banco local | SQLite + FTS5, migrations versionadas |
| Fonte original de conteúdo | Arquivos .eml individuais no filesystem |
| Comunicação interna | Tauri IPC: commands tipados, eventos compactos |
| Concorrência | Tokio, operações assíncronas, filas limitadas, cancelamento |
| Rede e protocolos | IMAP, POP3, SMTP, TLS; adaptadores por provedor |
| Autenticação | OAuth 2.0 quando exigido; credenciais em cofre do SO |
| Backup / sync | Adaptador Google Drive API; armazenamento local independente |
| Mobile | Tauri Android com core Rust compartilhado; validar plugins e integrações nativas Android |
| Distribuição | Instaladores Windows/Linux; Windows portátil e alternativa Linux portátil quando viável |

O Tauri usa WebViews do sistema; não confundir tamanho do executável com memória total. A meta de 150 MB não é garantida pela escolha do framework. Se a prova de conceito falhar persistentemente, comparar uma solução nativa (Qt/C++ ou Slint/Rust, considerando licenças e esforço) e apresentar decisão antes de consolidar a UI. Não voltar automaticamente ao Electron.

Proibir no runtime padrão: servidor HTTP local desnecessário, Docker, Redis, Node.js auxiliar, Python auxiliar, processos residentes sem finalidade, WebGL e animações contínuas. Node pode ser utilizado no ambiente de build.

Arquitetura: **monólito modular, local-first, offline-first, orientado a eventos**. UI consome DTOs paginados; não manipula diretamente o banco, credenciais ou protocolos. Dependências apontam para o domínio por meio de traits; adaptadores implementam infraestrutura. Não criar um crate para cada arquivo: separar responsabilidades conforme complexidade real, mantendo fronteiras testáveis.

Bibliotecas candidatas (validar versões, manutenção, licenças, vulnerabilidades, tamanho e suporte Android): tokio, async-imap ou alternativa mantida, lettre, mail-parser, mail-builder, rusqlite ou alternativa SQLite adequada, rustls, serde, reqwest, oauth2, keyring, ammonia, uuid, sha2, tracing, biblioteca de virtualização Svelte e ícones leves. POP3 deve ter adaptador testado; se não houver biblioteca adequada, planejar implementação baseada no protocolo e testes rigorosos. Não escolher crate abandonado por conveniência. Verificar feature flags e dependências transitivas.

### 3.1 Fluxo de camadas

```mermaid
flowchart TD
    UI["Svelte: desktop / mobile"] --> IPC["Tauri IPC / bridge nativo"]
    IPC --> APP["Application services"]
    APP --> DOMAIN["Core Rust: domínio e contratos"]
    APP --> MAIL["Mail Engine / Sync de provedor"]
    APP --> THREAD["Thread Engine"]
    APP --> STOR["Storage Engine"]
    APP --> BACK["Backup Engine"]
    APP --> SYNC["Device Sync Engine"]
    MAIL --> SERV["IMAP / POP3 / SMTP"]
    STOR --> DB["SQLite + FTS5"]
    STOR --> EML["Arquivos EML"]
    BACK --> EML
    BACK --> DR["Google Drive (backup)"]
    SYNC --> DB
    SYNC --> DR2["Google Drive (sync)"]
```

Cada dispositivo possui banco local independente. Nenhum dispositivo deve acessar diretamente o banco SQLite de outro.

### 3.2 Organização inicial do repositório

```text
MailFlow/
  apps/
    desktop/
      src/
        components/
        features/
          conversations/
          composer/
          accounts/
          folders/
          search/
          settings/
          backup/
          sync/
        stores/
        services/
        styles/
      src-tauri/
    mobile/                # etapa posterior; não bloquear MVP
  crates/
    mailflow-core/         # entidades, casos de uso, contratos, erros
    mailflow-mail/         # IMAP, POP3, SMTP, MIME, autenticação
    mailflow-storage/      # EML, SQLite, migrations, recuperação
    mailflow-threading/    # agrupamento, projeções de conversa
    mailflow-search/       # indexação e consulta
    mailflow-sync/         # sincronização entre dispositivos
    mailflow-backup/       # backup, manifestos, restauração
    mailflow-security/     # segredos, política HTML, criptografia
  packages/
    ui/
    design-system/
    contracts/
  tests/
    fixtures/
    integration/
    security/
    performance/
    e2e/
  benchmarks/
  docs/
    adr/
  scripts/
  Cargo.toml
  package.json
  README.md
  CLAUDE.md
```

Organizar em Cargo workspace e workspace frontend. Os paths são proposta inicial; documentar alterações. APIs de plataforma (filesystem, cofre, notificações, ciclo de vida) devem ser encapsuladas para não prender o core ao desktop.

## 4. UX/UI — experiência conversacional

### 4.1 Layout desktop

Construir interface original, Spatial UI equilibrado, com painéis discretos, tipografia de sistema, bordas suaves, uso inteligente do espaço e roxo como destaque inicial.

```text
┌───────────────────────────────────────────────────────────────────────────────┐
│ MailFlow      Pesquisar pessoas, conversas e mensagens      Conta   ⚙  ─ □ × │
├──────────────────┬──────────────────────────┬─────────────────────────────────┤
│ + Nova conversa  │ Conversas      [Filtros] │ Projeto Intelix       ⋯         │
│                  │                          │ 3 participantes                 │
│ Conversas        │ ● Projeto Intelix  10:32 │ ─────────────────────────────── │
│ Contatos         │   Segue documento...     │       Hoje                      │
│                  │                          │                                 │
│ PASTAS       +   │   Comercial        09:25 │ Cliente · 09:15                 │
│ Projetos         │   Proposta revisada       │ [Precisamos da integração...]   │
│   Intelix        │                          │                                 │
│ Clientes         │   Financeiro       Ontem │                    Você · 09:32 │
│ Financeiro       │   Fechamento             │      [Vamos analisar a API.]    │
│ Pessoal          │                          │                                 │
│                  │                          │ Cliente · 10:32                 │
│                  │                          │ [Segue documentação.]          │
│                  │                          │ [PDF  Documentacao.pdf  ↓]      │
│ Configurações ⚙  │                          │ ┌─────────────────────────────┐ │
│ Sync ●           │                          │ │ Responder...      📎  Enviar │ │
│                  │                          │ └─────────────────────────────┘ │
└──────────────────┴──────────────────────────┴─────────────────────────────────┘
```

Painéis lateral e lista redimensionáveis/retráteis, contexto da conversa opcional à direita (participantes, arquivos e informações). Não abrir uma WebView ou janela para cada mensagem. Priorizar leitura e composição.

**Regra de UX inegociável:** não exibir Enviados, Arquivados, Com estrela, Não lidos, Importantes, Caixa de entrada, Spam, Lixeira ou outras caixas clássicas como navegação fixa lateral. O menu lateral contém Conversas, Contatos, pastas personalizadas e Configurações/Contas; pode incluir indicador discreto de sincronização. Ações e estados clássicos continuam disponíveis em filtros contextuais, pesquisa, menus e gerenciamento avançado da conta. O usuário precisa conseguir recuperar arquivados, consultar spam/lixeira e desfazer ações sem transformar a navegação principal em um cliente convencional.

### 4.2 Lista e organização de conversas

- Exibir assunto/título de conversa, avatar/iniciais, remetente ou participantes, última mensagem, horário, quantidade de não lidas e indicadores úteis.
- Conversas unificadas, com seletor de todas as contas ou de uma conta específica; nunca misturar dados/identidades incorretamente.
- Ordenação por atividade recente, filtros rápidos na lista (não no menu lateral), pesquisa global e escopo por pasta.
- Navegação por teclado, scroll virtualizado, seleção múltipla, menu de contexto, estados vazios, erro de conexão e carregamento não bloqueante.
- Pastas/subpastas personalizadas: criar, renomear, reorganizar, excluir com confirmação quando necessário; arrastar conversa para pasta, fornecer alternativa por teclado/menu e opção de desfazer.
- Distinguir pastas locais/lógicas (podem reunir contas sem mover e-mails no servidor) de pastas sincronizadas IMAP (mudanças reais no servidor). Não mover mensagens entre contas silenciosamente. Ao mover conversa com mensagens espalhadas em pastas, definir escopo e mostrar prévia dos efeitos.
- Permitir fixar conversa, marcar para acompanhamento, marcar lido/não lido, arquivar, excluir e restaurar por ações contextuais.
- Manter acesso a rascunhos e fila de saída sem criar menu lateral de caixas clássicas.

### 4.3 Linha do tempo

- Mensagens recebidas alinhadas à esquerda e enviadas à direita, com separadores por data, remetente, hora, estado de envio e indicação de conta.
- Exibir anexos como pequenos cartões com nome, tamanho, tipo, download, exportação e abrir com segurança.
- Ações de mensagem: responder, responder a todos, encaminhar, copiar texto/link, marcar lido/não lido, ver cabeçalhos, ver original, exportar .eml e excluir.
- Ações de conversa: mover, arquivar, categorizar, marcar, participantes, buscar internamente e visualizar anexos.
- Colapsar blocos de citação e assinaturas repetidas apenas na apresentação. Nunca apagar informações do .eml; disponibilizar expansão e original sanitizado.
- Agrupamento de mensagens consecutivas quando útil, sem esconder diferenças de participantes ou destinatários.
- Mensagens antigas paginadas; preservar âncora de scroll ao carregar histórico. Não pré-renderizar centenas de e-mails HTML.

### 4.4 Composer

- Responder em linha, parecido com mensageiro, sem obrigar abrir modal.
- Nova conversa: escolher conta/remetente, destinatários (To/CC/BCC), assunto, texto, anexos e assinatura.
- Permitir expandir cabeçalhos e ferramentas de formatação de forma progressiva; editor leve que gere texto simples e HTML sanitizado quando necessário.
- Atalhos de envio explícitos/configuráveis; Enter para nova linha por padrão, para reduzir disparos involuntários.
- Autosave de rascunhos no disco; fila de envio offline persistente; estado enviando/enviado/falha/incerto; cancelar ou editar antes de transmissão quando viável.
- SMTP não garante entrega ao destinatário. Não exibir recibos de entrega/leitura que não existam. Em falha ambígua após SMTP DATA, não reenviar automaticamente sem estratégia de reconciliação/decisão do usuário.
- Confirmação se ausência de anexo citado, destinatário externo ou outra regra configurada; não prometer detecção infalível.

### 4.5 Temas e Design System

Tema claro, escuro e automático (acompanhar SO), atualização em tempo real, preferência persistida localmente e opcionalmente sincronizada. Não duplicar a interface. Usar CSS custom properties semânticas.

| Token | Escuro | Claro |
|---|---|---|
| background | #111119 | #F1F3F8 |
| surface | #191923 | #FFFFFF |
| message-received | #292936 | #F0F1F5 |
| message-sent / accent inicial | #8054DC | #8054DC |
| text-primary | #F4F4F8 | #20212B |
| text-secondary | #A0A0B2 | #646575 |
| border | #2C2C38 | #E1E3EB |

Validar contraste WCAG AA para textos, foco e controles; ajustar variantes de destaque se necessário, incluindo cores personalizadas. Não usar cor sozinha para transmitir estado. Fonte nativa, suporte a escala DPI, zoom, redução de movimento e navegação por teclado. Oferecer densidade compacta/normal/confortável, tamanho de fonte, animações e destaque personalizáveis. Transições CSS curtas via transform/opacity; transparência/blur desligados por padrão. HTML de e-mail tem três modos: conversacional, adaptado quando seguro/legível, e visualização da formatação original isolada. Não alterar EML.

### 4.6 Configurações

- Contas e identidades: adicionar, editar, desabilitar, testar conexão, descobrir parâmetros quando viável, assinatura, protocolo, SMTP, OAuth, certificados, política de retenção.
- Aparência: modos claro/escuro/sistema, densidade, fonte, cor, movimento.
- Armazenamento: caminho, espaço usado, exportação, cache, migração.
- Backup: destino local/Google Drive, frequência, escopo, criptografia, histórico, verificação, restauração.
- Dispositivos e sincronização: modo, lista de dispositivos, estado, último sync, revogar dispositivo, conflitos, limite de banda.
- Privacidade e segurança: conteúdo externo, links, logs, notificações.
- Diagnósticos: versão, memória, operações pendentes, exportação de diagnóstico com remoção de segredos/dados pessoais.

### 4.7 Onboarding e Android

Desktop: configurar primeira conta, importar EML/MBOX/Thunderbird, restaurar backup local ou Drive. Android: layout próprio de tela única com conversa, navegação de volta, menu retrátil para pastas, ações touch, teclado e compartilhamento nativo; temas equivalentes. Não simplesmente reduzir os três painéis desktop. Preparar componentes e tokens compartilháveis; implementar Android em fase posterior.

## 5. Mail Engine — protocolos e contas

Implementar contas independentes com identidade estável compartilhável entre dispositivos, remetentes e aliases explicitamente configurados. Não usar endereço digitado como única chave universal de conta.

### IMAP
- Listar pastas, descobrir pastas especiais, sincronizar cabeçalhos, corpos completos, flags, alterações, exclusões e mensagens enviadas conforme capacidades.
- Usar UID associado à pasta e UIDVALIDITY; tratar reinicialização/reindexação. UID isolado não identifica mensagens globalmente.
- IMAP IDLE quando suportado, reconexão, keepalive e polling com backoff como fallback. CONDSTORE/QRESYNC, MOVE, UIDPLUS, SPECIAL-USE quando anunciados e testados; definir fallback seguro.
- Gerenciar concorrência e operações por conta; não monopolizar conexão IDLE para tarefas incompatíveis.
- SMTP para envio; após envio, persistir EML e sincronizar cópia em pasta de enviados quando necessário. Verificar comportamento do provedor para evitar APPEND duplicado.
- IMAP padrão mantém mensagens no servidor. Modo arquivo exclusivamente local é opção avançada e explícita, com controles de segurança e sem confundir deleção remota com deleção local.
- Gmail pode ter múltiplas labels/localizações da mesma mensagem. Não replicar conteúdo físico apenas por múltiplas localizações. Tratar semântica de arquivo/lixeira do provedor.

### POP3
- Receber mensagens completas; usar UIDL quando disponível para downloads incrementais e reconciliação.
- Políticas: manter cópia no servidor (padrão), apagar após N dias, ou apenas local com remoção após persistência e proteção.
- POP3 não sincroniza flags/pastas de e-mail, nem enviados. SMTP é separado.
- Deleção POP3 via DELE/QUIT conforme protocolo; tratar desconexão, sessão abortada e estado incerto. Se UIDL não for confiável/disponível, restringir exclusão automática e explicar limitações.
- Com vários dispositivos, definir um dispositivo principal de recebimento por conta no MVP. Os demais consomem mensagens via sincronização, e podem enviar por SMTP autenticado. Troca do principal deve ser explícita, com prevenção de dupla exclusão. Se o principal estiver desligado, novos e-mails POP3 podem não aparecer até retorno; explicar na UI. Não simular sincronização instantânea.

### Segurança e resiliência de transporte
- TLS com validação normal do certificado, sem fallback silencioso para plaintext e sem aceitar certificado inválido por padrão.
- OAuth 2.0 com autenticação no navegador externo e PKCE/state onde aplicável; requisitos variam por provedor e plataforma. Gmail/Microsoft: validar permissões, escopos, aprovação e eventuais requisitos de verificação antes de oferecer suporte real. Não capturar credenciais em WebView de login.
- SMTP, IMAP e POP parametrizáveis; descoberta opcional via mecanismos suportados e confirmação de hostname/porta.
- Erros tipados e amigáveis; retries com jitter/backoff; timeouts, limites de concorrência e estado offline. Cancelar tarefas longas com segurança.
- Não expor senhas, tokens, bodies, assunto sensível ou destinatários em logs normais.

## 6. Thread Engine — semântica de conversa

Agrupar e-mails por thread respeitando:
1. IDs de thread do provedor, quando disponíveis e no escopo da conta.
2. Message-ID, In-Reply-To e References, normalização cuidadosa e tratamento de cabeçalhos ausentes/duplicados/malformados.
3. Assunto normalizado e participantes como sugestão heurística conservadora, com janela temporal e regras para evitar unir assuntos genéricos sem relação.

Manter ID interno estável e sincronizável para conversas; não derivar de título mutável. Suportar referências que cheguem fora de ordem, threads ramificadas, exclusão parcial, reindexação e operações de juntar/separar manualmente com registro. Não vazar mensagens entre contas por igualdade de Message-ID. Permitir visão agregada de contas sem perder origem da mensagem e identidade de resposta.

Cada mensagem mantém envelope, headers e arquivo original. Construir respostas com In-Reply-To/References apropriados e destinatários corretos. Citações simplificadas na linha do tempo não significam que a resposta SMTP tenha que descartar contexto necessário.

Criar testes com mensagens reais anonimizadas ou fixtures sintéticas: respostas em cadeia, forwards, encodings, assuntos multilíngues, IDs inexistentes, anexos inline, calendários MIME e múltiplas localizações.

## 7. Storage Engine — EML como fonte original

**Requisito central:** recebidos e enviados devem ser preservados como arquivos .eml completos, com cabeçalhos, corpo e partes MIME/anexos, em formato interoperável (RFC 5322/MIME). O usuário consegue copiar os arquivos para backup e abrir com outro cliente.

- Em desktop, por padrão armazenar EML completos das mensagens sincronizadas conforme política da conta. Para sincronização inicial muito extensa, usar fila de download com progresso explícito; não declarar a mensagem completamente armazenada enquanto só houver cabeçalho.
- Em Android, baixar EML completo sob demanda conforme política offline; o histórico pode existir como metadados até download. Não chamar prévia parcial de EML completo.
- Para enviados, persistir os bytes finais construídos e transmitidos, preservando metadados locais necessários (incluindo BCC sem expor aos destinatários). Reconciliar versão de enviados do servidor se existir; evitar reserialização que altere original recebido.
- Usar IDs seguros como nomes de arquivo, não assunto, remetente ou caminhos fornecidos pelo conteúdo. Separar por conta e ano/mês, com possibilidade de sharding adicional para diretórios enormes. Não separar fisicamente recebidos/enviados; guardar essa característica em metadados.
- Escrita por streaming em arquivo temporário na mesma partição, tamanho/sha-256 calculados por blocos, flush/fsync quando necessário, publicação atômica e durabilidade conforme SO, registro de estado no banco e reconciliação de órfãos pós-crash. Não reivindicar transação atômica única entre filesystem e SQLite; implementar journal/outbox e recovery testado.
- Arquivos .eml são imutáveis após persistência. Reprocessar metadados, não alterar bytes. Não confiar apenas em Message-ID como deduplicador; hash do conteúdo por escopo/conta e localizações do servidor.
- Não guardar binários grandes/BLOBs de anexo no SQLite. Extrair anexos sob demanda para cache limitado, limpar com segurança, evitar duplicação física desnecessária.

### 7.1 Diretórios e modo portátil

```text
MailFlow/
  MailFlow.exe
  data/
    database/
      mailflow.sqlite3
    accounts/
      <account-uuid>/
        messages/
          2026/
            12/
              <message-uuid>.eml
        drafts/
        metadata/
    cache/
      attachments/
      thumbnails/
      avatars/
    metadata/
    backups/
    config/
    logs/
```

Permitir armazenamento junto à instalação/executável (`MailFlow/data`) em modo portátil ou pasta de instalação escolhida pelo usuário se gravável. Em instalação convencional, não gravar em Program Files ou /usr sem permissões; usar diretórios por usuário (Windows: LOCALAPPDATA; Linux: XDG_DATA_HOME ou ~/.local/share/mailflow). Opção explícita de escolher pasta de dados em disco local. Android: armazenamento privado do app e exportação pelo Storage Access Framework/integração nativa, conforme APIs disponíveis.

Detectar permissões e espaço livre; oferecer migração segura do diretório (pausar operações, copiar, verificar, trocar referência, manter origem até confirmação). Atualização, desinstalação e reinstalação não devem apagar dados sem autorização explícita. Portable não significa credenciais portáteis: exigir nova autenticação se o cofre não for transferível. Definir bloqueio de instância/perfil e não suportar SQLite ativo em pastas sincronizadas por terceiros, rede ou mídia removível sem validação específica.

Exportação: mensagem, conversa, pasta ou todas as contas, .eml mantendo bytes, com opção de manifesto. Importação EML/MBOX/Thunderbird não destrutiva. Detectar repetição, mostrar resumo, preservar origem e datas.

## 8. SQLite + FTS5

Banco funciona como índice, projeções, configuração e metadados de MailFlow; preferir texto normalizado necessário à pesquisa, não duplicar todo HTML. Usar WAL em disco local suportado, foreign keys, índices, transações curtas, single writer ou estratégia de concorrência testada, busy timeout, migrations e backup consistente com SQLite Backup API ou mecanismo equivalente.

Modelo inicial:
- accounts, identities, account_capabilities
- folders, folder_mappings, conversations, conversation_folders, conversation_members
- messages (id, account_id, message_id_header, conversation_id, hash, eml_relative_path, size, availability, dates, flags)
- message_locations (account, mailbox, uidvalidity, uid, flags, provider identifiers)
- message_recipients, message_headers/index metadata, attachments
- contacts, tags, conversation_tags, notes, drafts
- sync_state (IMAP/POP3), operation_queue, outgoing_queue
- devices, sync_events, sync_cursors, sync_conflicts, tombstones
- backup_jobs, backup_objects, backup_manifests, settings
- messages_fts (FTS5; indexar assunto, remetentes e texto extraído conforme disponibilidade)

Documentar esquema e constraints; definir índices por consultas reais, relações e política de exclusão. Paginar por cursor e carregar DTOs mínimos. Não enviar todos os headers ou bodies para UI. Recuperar índice a partir do EML e restaurar pastas locais, notas e preferências a partir de metadados/manifestos versionados; se metadados faltarem, explicar o que não é reconstruível automaticamente. Não copiar SQLite aberto/WAL de forma ingênua. Verificar integridade e compatibilidade de schema durante restauração.

## 9. Política de retenção e prevenção de perda

Configuração por conta:
- Manter cópia no servidor (padrão seguro).
- Remover após prazo configurável.
- Manter exclusivamente local (modo avançado com confirmação explícita e aviso).

Se backup Drive estiver habilitado e houver política de remoção, **exigir backup verificado antes de apagar** por padrão. Se armazenamento falhar, disco encher, EML incompleto, hash não conferir, backup indisponível, quota estourada, token expirar ou estado for incerto, manter mensagem remota e reagendar. Para modo local sem backup, exigir consentimento explícito e alerta persistente de risco; jamais habilitar automaticamente. Proteger cópia remota até confirmar persistência local durável e condições configuradas.

```mermaid
flowchart TD
    A["Receber mensagem completa"] --> B["Salvar EML e verificar integridade local"]
    B --> C["Registrar transação / estado persistido"]
    C --> D{"Política permite remover?"}
    D -->|Não| K["Manter no servidor"]
    D -->|Sim| E{"Backup exigido?"}
    E -->|Sim| F["Publicar backup e manifestos"]
    F --> G{"Verificado e recuperável?"}
    G -->|Não| K
    G -->|Sim| H["Registrar autorização de remoção"]
    E -->|Não, consentimento explícito| H
    H --> I["Excluir alvo exato conforme protocolo"]
    I --> J["Reconciliar confirmação / estado incerto"]
```

IMAP: garantir que UIDVALIDITY/UID continuam válidos; excluir somente alvo desejado; não usar EXPUNGE abrangente se puder apagar mensagens de outras operações. Se não houver forma segura, bloquear remoção automática. Não confundir política de arquivamento local com intenção de excluir o histórico. POP3: DELE e QUIT; confirmar/reconciliar. Operações idempotentes, auditáveis sem revelar conteúdo; nenhum teste destrutivo contra contas pessoais.

## 10. Backup Engine — local e Google Drive

Backup é recuperação histórica; **não é o mesmo que sincronização**. Implementar módulos e estruturas independentes. Adaptadores com contrato genérico para futuras opções OneDrive, S3/MinIO, WebDAV e NAS.

### Google Drive
- Integração direta com API oficial, sem Google Drive Desktop, sem serviço próprio obrigatório; OAuth desktop/mobile, escopo mínimo necessário (avaliar pasta app-created e drive.file; explicar restrições e verificar requisitos de consentimento/produção).
- Não compartilhar tokens de terceiros entre dispositivos. Chaves/refresh tokens no cofre do SO.
- Permitir habilitar/desabilitar por conta; escolher destino suportado pela autorização; backup manual e periódico; escopo de mensagens, metadados, configurações e anexos já incorporados.
- Arquivos individuais .eml para exportação/acesso direto (se usuário escolher sem criptografia e aceitar exposição); backup incremental por objetos/lotes compactados e criptografados como padrão recomendado. Não duplicar anexos já inseridos no EML.
- Manifesto versionado contendo hashes, tamanhos, IDs de objetos, conta, datas, versão do formato, chave/algoritmo identificado (sem segredo) e dependências de snapshots. Publicar manifesto somente após objetos presentes/validados. Uma política de retenção não pode remover objetos referenciados por backups preservados.
- Upload em streaming, resumable upload onde suportado, limitação de conexões/banda, retry/backoff para quotas, cancelamento e retomada. Google Drive admite nomes repetidos; usar IDs e identificadores de conteúdo, não confiar em nomes/pasta como unicidade.
- SHA-256 local + validação da cópia remota com mecanismos do provedor quando disponíveis; se não fornecer checksum confiável, validar por leitura de volta. Com criptografia, checar objeto armazenado e autenticação/integridade do plaintext restaurado. Teste periódico de restauração.
- Criptografia autenticada no cliente, bibliotecas auditadas, gerenciamento/rotação de chaves, recuperação por segredo próprio do usuário e confirmação de recuperação antes de permitir remoção remota. Nunca inventar algoritmo criptográfico; não guardar chave junto dos arquivos criptografados, senhas ou token dentro de backup. Documentar consequência da perda da chave. Formato aberto e documentado, com ferramenta de recuperação/exportação planejada.
- Retenção configurável e protegida; backup excluído somente por ação/política auditada. Exclusão sincronizada de e-mail não apaga imediatamente backups históricos.

```text
Google Drive / MailFlow/
  backups/
    <profile-id>/
      objects/
      manifests/
      snapshots/
  sync/
    <profile-id>/
      accounts/
      objects/
      events/
        <device-id>/
      snapshots/
      devices/
```

É uma estrutura lógica, que pode ser ajustada às restrições de API. Separar backup e sync inclusive quando compartilham mecanismo de upload. Não usar Drive como banco SQL ou filesystem montado para acesso ao DB.

### Restauração
Restauração seletiva ou completa em área de staging; conferir versão, tamanho, manifestos, hashes, chaves e espaço; reindexar, restaurar metadados e manter perfil anterior até confirmação. Proibir path traversal, expansão descontrolada, arquivos executáveis inesperados e overwrite inseguro. Exigir nova autenticação de contas quando necessário. Restaurar dados entre Windows e Linux e, onde aplicável, Android. Testes incluem backup interrompido, manifesto ausente, corrupção, chave incorreta, falha de quota e recuperação de dispositivo perdido.

## 11. Device Sync Engine — Windows, Linux e Android

### 11.1 Modos

| Modo | Fonte de mensagens | Organização MailFlow |
|---|---|---|
| Local sem sync | Provedor + EML local | SQLite local |
| IMAP tradicional | Servidor IMAP como autoridade para mensagens/flags/pastas do provedor | Local |
| IMAP + Drive metadados | IMAP para mensagens ainda no servidor | Drive sync para pastas locais, notas, estado específico |
| Drive sync completo | Provedor + objetos EML no Drive para mensagens locais/removidas e enviados quando necessário | Drive sync |
| Cloud futuro opcional | Serviço de sync definido depois | Eventos em tempo real |

Quando uma conta mantém IMAP no servidor, os dispositivos se conectam diretamente ao provedor; não duplicar todos os EML no canal de sync somente para reproduzir IMAP. Backup continua opcional/independente. Para POP3/local-only, a nuvem é a fonte remota das mensagens que já foram removidas do servidor, enquanto o core mantém cópia local. Exigir proteção verificável e publicação de sync antes de remoção quando sincronização completa estiver habilitada.

Cada dispositivo tem ID, perfil vinculado, banco, credenciais próprias, último checkpoint, fila persistente e política de cache. Android pode ler metadados e carregar mensagens sob demanda, sem baixar dezenas de GB de histórico.

### 11.2 Protocolo de sync

Não sincronizar o arquivo SQLite, WAL ou diretório vivo. Usar objetos EML imutáveis, snapshots consistentes de metadados e **eventos imutáveis de ações** em lotes por dispositivo.

Exemplo de envelope (ilustrativo, versionar contrato final):
```json
{
  "schema_version": 1,
  "event_id": "019c7f81-a901-7000-8000-000000000001",
  "device_id": "windows-001",
  "device_sequence": 42,
  "profile_id": "profile-uuid",
  "account_id": "account-uuid",
  "event_type": "conversation.folder.changed",
  "entity_id": "conversation-uuid",
  "logical_clock": 121,
  "occurred_at": "2026-12-17T22:45:00Z",
  "payload": {
    "folder_id": "folder-uuid"
  }
}
```

Eventos: message.received/sent/read/deleted, conversation.folder.changed/status.changed/note.updated/thread.merge/thread.split, folder.created/renamed/deleted, draft.updated, contact.updated, settings.updated. Não sincronizar logs, tokens ou preferências estritamente locais. IDs estáveis e escopo de perfil/conta. Eventos de mensagem referenciam objeto publicado/verificado antes do evento; chegada fora de ordem deve gerar pendência, não corrupção.

- Outbox persistida na transação de alterações locais; upload idempotente, cursor por dispositivo, replay, validação e deduplicação. Não usar somente timestamp para unicidade/ordenação. Relógio lógico + sequência por dispositivo, tie-break determinístico e política por entidade. Persistir mudanças e cursor na mesma transação.
- Usar API de alterações do Drive se suportada e adequada ao escopo, polling incremental/backoff; lidar com cursor inválido e rebootstrap. Não depender de criação atômica de arquivo por nome, bloqueios distribuídos inexistentes ou leitura consistente instantânea.
- Definir autoridade por campo: server para flags/localizações IMAP quando conectadas, MailFlow para pastas lógicas/notas, dispositivo para cache/preferências locais. Evitar loops entre servidor, eventos e ações remotas.
- Conflitos: última operação lógica para estados simples; tags/pastas com semântica explícita de conjunto ou pasta única; notas/rascunhos com versões concorrentes preservadas e resolução visível; operações destrutivas com tombstone e confirmação de escopo. Não ressuscitar itens apagados por eventos atrasados. Não apagar tombstones/snapshots sem política que considere dispositivos offline antigos e rebootstrap.
- Não prometer exactly-once na rede; obter efeito idempotente no receptor. Não disparar SMTP pela mera recepção de evento de mensagem enviada. Se dispositivos editarem mesmo rascunho, evitar envio duplicado e pedir confirmação do conflito.
- Exclusões: distinguir apagar cache, remover do dispositivo, retirar da pasta, arquivar localmente, excluir do servidor e excluir em todos os dispositivos. Backup histórico não participa da propagação automática.
- Vincular dispositivo via autenticação própria do Google e confirmação de perfil; QR Code opcional de pareamento com segredo temporário, autenticação e expiração. Não colocar senhas, refresh tokens, chaves abertas ou dados sensíveis em QR Code. Revogar sessão/dispositivo e informar que revogação não apaga cópias já baixadas; considerar rotação de chaves.
- Sincronização de conteúdo depende de quota, rede e autenticação. A sincronização via Drive é eventual, não promessa de tempo real. Estado/progresso e conflitos devem aparecer nas configurações.

### 11.3 Android

- Core Rust compartilhado. Adaptadores nativos conforme necessidade: armazenamento privado/SAF, Android Keystore, OAuth redirect, tarefa de fundo, notificações, compartilhamento e ciclo de vida.
- Validar compatibilidade Tauri de plugins/targets; não exigir que biblioteca de desktop funcione sem adaptação no Android.
- Usar tarefas de fundo compatíveis com Android (ex.: WorkManager) e políticas de bateria; intervalos são preferências, não garantias. Sync no foreground e botão de atualização manual. Evitar foreground service constante, wake locks e polling agressivo. Notificações push instantâneas sem backend não são garantidas.
- Wi-Fi para transferências grandes, limites em rede móvel, histórico offline escolhido pelo usuário, limpeza de cache sem perda remota, anexos sob demanda.
- Se EML contém anexos, não prometer download separado de suas partes de um único objeto Drive sem mecanismo de range/índice/objeto apropriado. No MVP, baixar EML integral para visualizar conteúdo completo e deixar claro o tamanho; IMAP pode buscar partes seletivamente quando suportado.
- Para POP3, dispositivo principal desktop pode ficar desligado; mensagens já publicadas continuam no Drive, mensagens novas dependem de recebimento pelo principal. Avaliar promoção de Android ou serviço opcional em fase futura.
- Configurar SMTP independentemente em Android. Enviados publicados no sync quando habilitado; preservar cópia verificada no dispositivo de origem até upload.

## 12. Segurança e privacidade (obrigatórias)

Elaborar threat model e revisar cada fronteira: arquivo EML, HTML, anexos, URLs, IPC, banco, OAuth, Drive, restauração, atualizações.
- Conteúdo vindo de e-mail nunca é código confiável. Sanitizar HTML, remover JavaScript, formulários ativos, iframes/objetos/plugins, handlers, URLs perigosas, CSS que exporte dados, navegação e recursos externos não autorizados.
- Visualização original significa fidelidade visual segura, não executar HTML sem sanitização. Exibir em contexto isolado/sandbox sem capabilities IPC, sem acesso a arquivos locais ou segredos e sem origem privilegiada; bloquear scripts, navegação e recursos remotos. Validar comportamento real em WebView2 e WebKitGTK. Não considerar CSP ou sanitizador isoladamente suficientes.
- Bloquear pixels de rastreamento e imagens externas por padrão; confirmação explícita de carregamento; evitar DNS/prefetch remoto automático. Abrir links externos via sistema com validação de protocolo e avisos para risco. Não injetar strings de e-mail como HTML na UI.
- Anexos: nomes sanitizados, caminhos relativos controlados, sem execução automática; abrir externamente somente ação do usuário; limitar decompression bombs e conteúdo gigante; downloads em staging.
- Tauri capabilities/allowlist mínimo, commands validados, eventos sem segredos, CSP restritiva, devtools desabilitadas no release conforme estratégia. Não expor comandos privilegiados a conteúdo isolado.
- Cofre do SO (Windows, Linux Secret Service e Android Keystore/integração própria), fallback seguro se cofre indisponível (solicitar desbloqueio/autenticação, nunca senha em texto puro). Permissões locais restritas. Criptografia de backup por padrão recomendada, criptografia opcional de armazenamento local sem sacrificar portabilidade documentada dos EML. Explicar trade-off; EML em claro exige proteção do SO.
- Validar DTOs, consultas parametrizadas e limites de tamanho/recurso. Erros não vazam conteúdo sensível.
- Telemetria desativada por padrão. Se futura, opt-in e sem dados de e-mail. Logs rotativos com redaction.
- Builds/updates assinadas, verificação de origem, controle de versões e rollback quando suportado. Auditar dependências com ferramentas aplicáveis; SBOM e licenças antes de distribuir.
- Não adicionar IA ao core agora. Em fase futura, opt-in por recurso/provedor, consentimento antes de enviar conteúdo e sem clientes residentes ou treinamento implícito.

## 13. Desempenho: leveza como critério de arquitetura

**Meta central:** até 150 MB de RAM em uso normal no desktop, comparável ou menor que o Thunderbird em condições equivalentes. Meta desejada 80–120 MB, não garantia. Medir memória de todos os processos incluindo WebView2/WebKitGTK, processos filhos e overhead atribuível. Não medir só o executável Rust. A meta normal deve ser distinta de stress/picos transitórios; registrar o pior pico, duração e recuperação. Não ocultar estouro.

| Cenário desktop de referência | Meta proposta |
|---|---|
| Sem contas, em repouso | ≤ 100 MB |
| 1 conta, 1.000 e-mails | ≤ 120 MB |
| 3 contas, 50.000 e-mails no disco | ≤ 150 MB em uso normal |
| Conversa com 500 mensagens | ≤ 150 MB em uso normal |
| Pesquisa em 100.000 mensagens indexadas | ≤ 150 MB em uso normal |
| Bandeja, sem WebView ativa quando tecnicamente possível | ≤ 60 MB |
| CPU em repouso após sync | 0–1% como meta, definir normalização |
| Inicialização quente até UI utilizável | < 2 segundos como meta |
| Execução 24h | Sem crescimento persistente; comparar baseline após operações |
| Instalador Windows sem WebView2 embutido | < 25 MB como objetivo secundário |

Protocolo de benchmark reproducível:
- Release builds, Windows e Linux reais, versões de SO, WebView, hardware, RAM, dataset, contas e condições documentadas.
- Windows: contabilizar processos associados, private working set e outra métrica útil documentada; Linux: PSS/RSS conforme disponibilidade, evitar dupla contagem de memória compartilhada; indicar quais serviços compartilhados foram incluídos. Comparar métricas equivalentes no mesmo SO.
- Medir cold/warm start, idle estabilizado, scroll, abertura, busca, renderização HTML, sync inicial/incremental, anexos grandes, backup simultâneo, restauração, bandeja, reconexão e teste 24h. Reportar mediana, p95, pico, CPU, I/O, disco e latência, com séries quando útil.
- Repetir cenários com dataset sintético determinístico e comparar Thunderbird mesmas contas/dataset, condições e configuração. Não alegar números sem executar testes.
- Android: estabelecer orçamento separado após protótipo (RAM, bateria, dados, disco, tempo de abertura); não aplicar números desktop automaticamente.

Técnicas:
- Virtualização das listas e timeline; início com últimas 20 mensagens, prefetch pequeno; paginar por cursor.
- Renderizar texto simplificado; HTML original só mediante solicitação, com uma visualização reutilizável; liberar recursos ao sair.
- Nenhum body/anexo grande na store global. Limites em buffers/filas e caches LRU por total de bytes, não apenas contagem. Streaming para parse/gravação/backup/hash/extração quando biblioteca suporta; impor limites e medir quando não suporta.
- Sincronização incremental, conexões limitadas por conta e globais; backpressure, agendamento de indexação e backup para ociosidade quando possível; concorrência configurável.
- Evitar indiscriminadamente imagens, thumbnails grandes, efeitos visuais caros, múltiplas WebViews e rerender global. Não enviar arquivos em base64 pelo IPC.
- Bandeja do sistema: quando suportado, destruir/recriar UI para liberar memória mantendo core de sync/notificação; medir liberação real. Oferecer sair totalmente e não iniciar junto do SO por padrão sem escolha.
- SQLite consultas indexadas, cache ajustado, transações pequenas e EXPLAIN QUERY PLAN para pontos críticos; sem carregar todo índice na RAM.
- Medir antes/depois de cada dependência significativa e estabelecer budget por módulo.

Se prova de conceito exceder 150 MB em repouso/uso normal total, identificar causa, reduzir UI/dependências, medir de novo; se persistir, registrar ADR comparando alternativas nativas. Não declarar meta atendida sem evidência, nem truncar funcionalidades essenciais de segurança para economizar RAM.

## 14. Contratos de aplicação

Definir commands tipados, DTOs versionáveis e eventos compactos. Proposta:
- accounts_list/create/update/test/disable/remove; credentials via fluxo dedicado.
- conversations_list(cursor, filter, account, folder), conversation_get, messages_page, message_preview, message_original_safe, message_export.
- composer_save_draft, send_message, retry_pending, cancel_pending, attachments_add/download/export.
- folders_list/create/rename/move/delete, conversation_move, mark_read, archive, delete, undo quando viável.
- search(query, scope, cursor), sync_status/start/pause, storage_status/migrate/export/import.
- backup_configure/run/status/verify/restore_preview/restore_confirm.
- devices_list/link/revoke, device_sync_configure, conflicts_list/resolve.
- settings_get/update, theme_changed, diagnostics_export.

Eventos: conversation_updated, message_persisted, send_status, operation_progress, sync_status, backup_status, auth_required, storage_warning, conflict_detected. Emitir diffs/resumos limitados, não conteúdo completo. Paginação e cancelamento. Erros estáveis com código, ação sugerida e correlação sem segredos. Permissões validadas no backend, não apenas na UI.

## 15. Testes, engenharia e definição de pronto

- Unitários Rust, Svelte/TypeScript; testes de propriedades para threading/merge/idempotência quando útil.
- Integração com servidores de e-mail de teste e mocks/proxies de Drive; fixtures MIME variadas; testes reais somente com contas de teste autorizadas. Não usar produção.
- E2E: adicionar conta, enviar/receber, responder/encaminhar, pastas drag and drop, pesquisa, temas, anexos, exportação, backup/restore, offline e reconexão.
- Crash/fault injection em cada ponto de escrita EML/SQLite/upload/remoção (kill, disco cheio, erro de permissão, rede interrompida, SMTP ambíguo, UIDVALIDITY mudando, cursor perdido, Drive quota, token revogado).
- Sync: 2–3 dispositivos, eventos concorrentes, duplicados, fora de ordem, relógios diferentes, dispositivos offline, exclusão tardia, conta principal POP3 desligada, revogação, rebootstrap.
- Security: XSS em e-mail, links perigosos, tentativa de IPC a partir do conteúdo, tracking pixel, CSS exfiltration, anexos/path traversal, malicious MIME, restauração adulterada e bomba de descompressão.
- Acessibilidade: foco, tab, teclado, contraste, texto ampliado, screen reader, DPI, reduced motion; dark/light screenshots com estados de erro/loading/empty e conversas longas.
- CI: cargo fmt --check, clippy com regras acordadas, cargo test, typecheck, lint, build, audit de dependências/segredos/licenças, smoke tests e artefatos de release. Usar runners por SO, sem afirmar que Linux valida Windows/Android. Não exigir ferramentas indisponíveis sem documentar.
- Registrar resultados reais com logs/relatórios e artefatos; distinguir mock, integração, ambiente não testado e bloqueio.
- Revisar mudanças pequenas e commits coerentes. Não deixar TODO crítico em produção, dados hardcoded de usuário, placeholders apresentados como funcionalidade ou erros silenciosos.

Critérios mínimos de aceite MVP desktop:
1. Instala e abre no Windows e Linux suportados, sem servidor próprio.
2. Conta IMAP ou POP3 e SMTP configuráveis, autenticação segura, receber/enviar/responder/encaminhar reais em ambiente de teste.
3. Conversas cronológicas corretas, visual conversacional, ações clássicas funcionais e **sem caixas clássicas fixas na lateral**.
4. Pastas locais, gestão e drag/drop; distinção clara de pastas IMAP.
5. EML completos de recebidos/enviados localmente; exportação, recuperação do índice e política de retenção testada sem perda.
6. Modo claro/escuro/sistema e preferências persistentes.
7. Backup local e Google Drive com verificação e restauração testada; separação de sync/backup.
8. Pesquisa FTS5 e navegação offline, filas confiáveis.
9. Segurança demonstrada pelos testes; dados jamais apagados automaticamente sem condições satisfeitas.
10. Benchmarks comparáveis ao Thunderbird, meta 150 MB validada ou desvio explicitamente documentado e aceito antes de afirmar desempenho.
11. Caminho de dados configurável e portátil; atualizações preservam dados.
12. Core e contratos preparados para Android/sync, sem alegar que app Android existe antes da respectiva fase.

## 16. Roadmap incremental (ordem de execução)

| Fase | Escopo | Gate de saída |
|---|---|---|
| 0 — Viabilidade | Setup, Tauri+Svelte, janela/painéis virtuais com dados sintéticos, SQLite/FTS, benchmark Windows/Linux e alternativa nativa se necessário | Medições e ADR de stack; riscos claros |
| 1 — Fundação | Workspace Rust, IPC, design system claro/escuro, navegação, config, cofre, storage EML, migrations, testes | UI navegável, arquivos duráveis e isolamento testado |
| 2 — Mail Core | IMAP/POP3/SMTP, MIME, OAuth/credenciais, sync incremental, recuperação, fila de envio | Recebimento/envio teste real sem perda ou duplicação conhecida |
| 3 — Conversas | Thread Engine, composer, anexos, respostas, encaminhar, busca, pastas, drag/drop, filtros | Experiência conversacional utilizável com dados reais de teste |
| 4 — Proteção | Backup local/Drive, criptografia, verificação/restore, importação EML/MBOX/Thunderbird, retenção local-only | Restore provado e remoção condicionada testada; não ativar deleção antes deste gate |
| 5 — Sync entre dispositivos | Protocolo de eventos, conflitos, snapshots, Drive sync, principal POP3, teste 2 desktops | Convergência eventual, segurança e idempotência demonstradas |
| 6 — Android | Build mobile, UI adaptativa, background, cofre, notificações, histórico sob demanda, vinculação | Teste Windows/Linux ↔ Android em IMAP e POP3/local-only |
| 7 — Release | Assinaturas, instaladores, portátil, atualização, documentação, acessibilidade, benchmarks finais | Build validado, relatório e lista de limitações |
| Futuro | MailFlow Cloud opcional/self-hosted (Axum, PostgreSQL, S3/MinIO, WebSocket e FCM conforme necessidade), IA opcional, iOS, novos provedores | ADR e decisão comercial independente |

Fases 1–4 compõem MVP desktop. Fase 5 deve ser testada no desktop antes de avançar para Android. A implementação de Drive pode começar com backup local e mocks, mas só declarar suporte Drive depois de integração real. Definir milestones pequenas, dependências, prioridades P0/P1/P2 e estimativas relativas; evitar cronogramas fictícios.

## 17. Documentação e entregáveis obrigatórios

Criar e manter:
- README.md: propósito, stack, pré-requisitos e instruções build/run/test Windows/Linux, Android quando implementado.
- CLAUDE.md: regras permanentes do projeto, execução, qualidade, segurança, memória, EML, navegação e testes.
- docs/PRODUCT.md: PRD, personas/cenários, requisitos e não objetivos.
- docs/ARCHITECTURE.md: camadas, diagramas, contratos, fronteiras.
- docs/UI_UX.md e docs/DESIGN_SYSTEM.md: fluxos, layout, estados, tokens, acessibilidade.
- docs/STORAGE.md e docs/DATABASE.md: formato EML, caminhos, schemas, índices, recovery.
- docs/MAIL_PROTOCOLS.md: IMAP/POP3/SMTP, capacidades e políticas.
- docs/BACKUP_RESTORE.md e docs/SYNC_PROTOCOL.md: formatos, eventos, conflitos, criptografia, versão, recuperação e limitações.
- docs/SECURITY.md: threat model, secrets, HTML/IPC, privacidade e checklist.
- docs/PERFORMANCE.md: metodologia, budgets, medições, baseline Thunderbird e regressões.
- docs/TEST_PLAN.md: matriz de cenários, fixtures, CI.
- docs/ROADMAP.md, docs/BACKLOG.md, docs/adr/, CHANGELOG.md.
- Scripts e testes executáveis, fixtures sintéticas e migrations. Não inserir segredos ou e-mails pessoais no Git.
- Exemplo de configuração sem credenciais; .gitignore para data/, caches, targets/builds, tokens, dumps e backups.

Cada ADR contém contexto, alternativas, decisão, consequências, status e evidência. Documentação acompanha o código, sem duplicação desnecessária. Identificar decisões ainda não validadas como propostas.

## 18. Primeira execução esperada do Claude

Ao receber este prompt:

1. Analise o ambiente e informe o que pode realmente executar. Verifique Rust/Cargo, Node/pnpm ou gerenciador escolhido, ferramentas Tauri específicas do SO, WebView, compiladores, SQLite e permissões. Não instale dependências do sistema nem altere configuração global sem autorização quando necessário.
2. Entregue um resumo arquitetural, uma lista curta de riscos/decisões e um backlog estruturado, mantendo MailFlow como nome oficial.
3. Registre as decisões no repositório. Crie a documentação inicial e a estrutura mínima (não dezenas de módulos vazios sem utilidade).
4. Implemente a Fase 0: uma janela funcional com Svelte, lista de conversas virtualizada e timeline virtualizada, pastas personalizadas, configuração de aparência (claro/escuro/sistema), uma base sintética determinística SQLite/FTS5 e comandos Rust/IPC mínimos. Simular o UX sem logins por enquanto; rotular claramente os dados como sintéticos.
5. Adicione script de benchmark, instruções de execução por SO e capture os resultados possíveis. Não invente dados de Windows se estiver em Linux, nem Android se não tem SDK/emulador. Mostre picos e processos filhos.
6. Execute os testes, corrija falhas, registre o que falta e apresente gate de saída: stack confirmada ou decisão pendente.
7. Inicie a próxima fase somente quando os critérios essenciais da prova de conceito estiverem satisfeitos ou eu aprovar a exceção. Proponha o próximo incremento concreto, com arquivos e testes previstos.

Formato do retorno de cada etapa:
- Objetivo e escopo realizado.
- Alterações e decisões (inclua alternativas relevantes).
- Comandos necessários para executar.
- Testes executados e resultado real.
- Medição de desempenho (se aplicável), limitações e riscos.
- Critérios de aceite concluídos/pendentes.
- Próximo passo.

**Prioridades permanentes:** não perder e-mails, não expor dados, não confundir backup com sync, não reintroduzir navegação clássica, não sacrificar leveza por efeitos visuais, não afirmar suporte ou desempenho não testados. Entregue um produto original, incrementalmente funcional e fácil de manter.

Comece agora pela inspeção do projeto e pela Fase 0.
