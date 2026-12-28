<a href="../BACKLOG.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="BACKLOG.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Backlog

Prioridade: P0 = bloqueia o gate da fase; P1 = esperado na fase; P2 = desejável. Tamanho relativo: P/M/G.

## Fase 0 — Viabilidade
| # | Item | Prio | Tam |
|---|---|---|---|
| 0.1 | Repositório, CLAUDE.md, docs iniciais, ADRs 0001–0004 | P0 | M |
| 0.2 | Workspace Cargo: `mailflow-core` (DTOs) e `mailflow-storage` (schema, migrations, sintético, consultas, FTS) | P0 | G |
| 0.3 | App Tauri 2 + Svelte 5: faixa (recolhível), lista, timeline, contexto, tema/densidade persistidos | P0 | G |
| 0.4 | Listas virtualizadas (conversas e timeline com paginação por cursor e âncora) | P0 | M |
| 0.5 | Pastas personalizadas (criar/renomear) e filtros com menu Mais | P1 | P |
| 0.6 | Busca FTS5 na UI | P1 | P |
| 0.7 | Agenda sintética: Lista, Mês, calendário ampliado com transição; cartão de convite e linhas de confirmação | P1 | M |
| 0.8 | Script de benchmark Windows (árvore de processos, start, idle, cenários) + microbench SQLite | P0 | M |
| 0.9 | Script Linux escrito (não executado aqui) | P2 | P |
| 0.10 | Testes unitários Rust/TS, clippy, fmt, svelte-check | P0 | M |

## Fase 1 — Fundação
| # | Item | Prio | Tam | Estado |
|---|---|---|---|---|
| 1.1 | Storage EML durável: journal, publicação sem sobrescrever, deduplicação, recuperação rápida/completa (ADR 0007) | P0 | G | feito; crash real testado nos 5 pontos |
| 1.2 | Perfil: pasta padrão/portátil/escolhida/variável, recusa de rede/removível/sincronizada, bloqueio de instância (ADR 0006) | P0 | M | feito; sem migração de dados (pendente para quando houver dados reais) |
| 1.3 | Cofre do SO (`mailflow-vault`, ADR 0008) | P0 | M | feito no Windows (cofre real testado); Linux só compila no CI |
| 1.4 | Visualizador isolado + WebView sem rede + autoteste no WebView2 (ADR 0009) | P0 | M | feito; WebKitGTK não testado |
| 1.5 | Eventos IPC (`storage_recovered`, `storage_warning`) e commands de armazenamento/cofre/app | P1 | P | feito |
| 1.6 | Tela Configurações (Aparência, Contas, Armazenamento, Segurança, Sobre) | P1 | M | feito |
| 1.7 | Teste de contraste automatizado (tokens reais, 2 temas) | P1 | P | feito; 2 problemas de foco corrigidos |
| 1.8 | CI Windows/Linux + auditoria de dependências | P1 | M | escrito; **primeira execução depende do push** |
| 1.9 | Ícones do app gerados do logo | P1 | P | já feito na Fase 0 |
| 1.10 | Migration 0002 (`eml_objects`, `storage_journal`) | P0 | P | feito |

Fora da Fase 1, de propósito: Contatos (Fase 3, precisa de contas reais); migração da pasta de dados com cópia/verificação; sanitizador HTML (Fase 3).

## Fase 2 — Mail Core
| # | Item | Prio | Tam | Estado |
|---|---|---|---|---|
| 2.1 | Modelo de conta validado (`mailflow-core`) | P0 | P | feito |
| 2.2 | TLS com certificado do sistema ou fixado; STARTTLS sem queda | P0 | M | feito; testado |
| 2.3 | IMAP somente leitura, POP3 próprio, SMTP com resultado incerto, MIME | P0 | G | feito; SMTP 587 STARTTLS sem teste no caminho feliz |
| 2.4 | Schema v3 e repositório | P0 | M | feito |
| 2.5 | Sincronização incremental idempotente (IMAP e POP3) | P0 | G | feito; testado no GreenMail |
| 2.6 | Fila de envio com backoff, recuperação e decisão do usuário | P0 | M | feito; testado |
| 2.7 | Contas na UI (cadastro, teste, fixação, sincronizar, envio de teste, desconectar) | P0 | M | feito; testado na UI contra GreenMail |
| 2.8 | Teste em conta Gmail real | P0 | P | feito: 14.559 mensagens, 0 duplicadas, 2ª sincronização sem novas, envio aceito |
| 2.11 | Gmail: baixar "Todos os e-mails" sem baixar de novo (`X-GM-MSGID`) | P0 | M | feito na Fase 3 (item 3.1) |
| 2.9 | OAuth 2.0 | P2 | G | adiado por decisão do usuário |
| 2.10 | CONDSTORE, IDLE e sincronização de marcas | P2 | M | Feito (itens 4.10 e ADR 0028), testado no GreenMail. QRESYNC dispensado: CONDSTORE já evita reler as marcas |

## Fase 3 — Conversas
| # | Item | Prio | Tam | Estado |
|---|---|---|---|---|
| 3.1 | Gmail: "Todos os e-mails" ligado por `X-GM-MSGID` (vindo de 2.11) | P0 | M | feito; validado na conta real (14.558 ligadas, 21 baixadas, 0 duplicadas) |
| 3.1b | Progresso da sincronização visível em qualquer tela (indicador da barra lateral). Sugestão do usuário | P1 | P | feito |
| 3.2 | Motor de conversas sobre os `.eml` reais (Message-ID, In-Reply-To, References) | P0 | G | feito (ADR 0011); conta real: 9.422 conversas em ~110 s |
| 3.3 | Lista e linha do tempo com dados reais; pastas/marcadores do servidor como filtros e pastas | P0 | G | Feito: filtros no menu "Mais" (pastas de sistema e marcadores, com contagens), "No servidor" no painel de contexto, conversas só de Spam/Lixeira ocultas fora do filtro (ADR 0011 adendo 2). Mover/marcar no servidor: Fase 4 |
| 3.4 | Sanitizador HTML + exibição no visualizador isolado; imagens externas só com confirmação | P0 | G | Feito: sanitizador, "Carregar imagens" e "Sempre carregar deste remetente" (imagens baixadas pelo backend; ADR 0009 adendos) |
| 3.5 | **Ver e-mail original**: ação em cada mensagem da conversa que abre o HTML formal numa janela própria (como no Gmail), com o mesmo isolamento do visualizador (sandbox, sem rede, sem IPC). Pedido do usuário em 2026-12-18 | P1 | M | Feito (ADR 0009 adendo) |
| 3.6 | **Assinatura por conta** em Configurações → Contas, aplicada a todo e-mail enviado (texto e HTML formal). Pedido do usuário em 2026-12-18 | P1 | M | Feito: texto simples (depois de `-- `) ou HTML colado (envio multipart/alternative, versão texto derivada, pré-visualização isolada) |
| 3.7 | Compositor: responder, responder a todos, encaminhar, anexos, rascunhos | P0 | G | Feito (ADR 0012 e 0015). Mensagem nova e Cco testados só contra o GreenMail |
| 3.8 | Busca FTS sobre mensagens reais | P0 | M | Feito: operadores, escopo por conta/pasta, trecho com os termos marcados (ADR 0013) |
| 3.9 | Convites `.ics` reais, Agenda real e REPLY (ADR 0004) | P1 | G | Feito (ADR 0014). Resposta testada só contra o GreenMail; aviso de outro horário proposto (COUNTER) feito |
| 3.10 | Contatos a partir das mensagens | P2 | M | Feito (ADR 0016) |
| 3.11 | Fixar, acompanhar e mover conversas para pastas do app, também arrastando | P1 | M | Feito; só local. Mover e marcar no servidor: Fase 4 |
| 3.12 | Salvar anexos recebidos | P0 | P | Feito. Abrir direto do app: fora de propósito, o usuário salva e abre |
| 3.13 | Configurações redesenhadas. Pedido do usuário em 2026-12-19 | P1 | M | Feito |
| 3.14 | Botões da janela dentro do app, sem a barra do Windows. Pedido do usuário em 2026-12-19 | P1 | P | Feito e testado no Windows 10; Linux não testado |
| 3.15 | Contador de conversas não lidas ao lado de "Conversas", como na Agenda. Pedido do usuário em 2026-12-19 | P1 | P | Feito: mesma contagem do filtro "Não lidas", todas as contas; "999+" acima disso |
| 3.16 | Subpastas, até cinco níveis; a pasta mostra também o que está nas de dentro. Pedido do usuário em 2026-12-19 | P1 | M | Feito |
| 3.17 | Filtros da lista num botão dentro da busca e pastas no título, sempre em uma linha; a última escolha fica guardada. Pedido do usuário em 2026-12-19 | P1 | M | Feito (ideia C do mockup) |
| 3.18 | Excluir pasta personalizada (as conversas continuam) | P2 | P | Feito; as subpastas vão junto, com aviso antes |
| 3.19 | Avisos, boletins e ofertas mostrados como foram montados dentro da conversa, com links e cancelar inscrição (ADR 0031). Pedido do usuário em 2026-12-27 | P1 | M | Feito, testado com e-mails fictícios |
| 3.20 | Arrastar a conversa na lista: para a esquerda exclui, para a direita marca como lida. Com o dedo ou o mouse; com o mouse, arrastar até uma pasta continua movendo. Pedido do usuário em 2026-12-28 | P1 | P | Feito |
| 3.21 | Selecionar várias conversas, ou todas, e excluir, arquivar, marcar, pôr estrela, fixar, acompanhar ou mover. Pedido do usuário em 2026-12-28 | P1 | M | Feito; até 5.000 por vez. Não vale nos resultados da busca |

Validação: com a conta Gmail real do usuário (autorizada por ele em 2026-12-18), só leitura; conferência por contagens e pela própria interface, sem copiar conteúdo para o repositório.

## Fase 4 — Proteção (em andamento; gate da Fase 3 aprovado em 2026-12-19)
| # | Item | Prio | Tam | Estado |
|---|---|---|---|---|
| 4.1 | Backup local incremental, compactado e criptografado; chave de recuperação; automático ou manual; conferência (ADR 0017) | P0 | G | Feito |
| 4.2 | Restauração completa em perfil novo, com volta ao anterior | P0 | G | Feito |
| 4.3 | Importação de EML, MBOX, Maildir e Thunderbird (ADR 0018) | P0 | G | Feito e testado com arquivos fictícios; falta um perfil real do Thunderbird |
| 4.8 | Remover a conta local de importados pela interface | P2 | P | Feito como "Tirar da lista", sem apagar arquivos; vale também para contas desconectadas (ADR 0025) |
| 4.9 | Investigar a alta provável de memória na Fase 4 | P1 | P | Medido: cerca de 5 MB a mais que na Fase 3, 124 MB em repouso no cenário pequeno. Na 0.2.0 deu 119 MB, no limite da meta de 120 MB (PERFORMANCE.md). Causa não isolada. Reduzido no Windows em 2026-12-27: o WebView desenha sem a placa de vídeo, por decisão do usuário. O cenário pequeno foi de 121 para 103 MB em repouso; a animação da Agenda pode engasgar em tela muito grande com computador fraco |
| 4.4 | Backup no Google Drive (OAuth, envio retomável, conferência) | P0 | G | Feito e testado contra um Drive simulado (ADR 0021); falta validar com credencial e conta reais |
| 4.5 | Ações no servidor: marcar lida, arquivar, mover, excluir para a Lixeira | P1 | G | Feito, inclusive excluir uma só mensagem; testado no GreenMail e na janela (ADR 0019). Estrela e mover para pasta ou marcador do servidor: feitos, testados no GreenMail. Falta validar em conta real |
| 4.10 | Trazer marcas mudadas em outro aparelho, com CONDSTORE | P1 | M | Feito para lida e não lida, testado no GreenMail; falta conta real |
| 4.11 | Indicar a pasta de Lixeira ou Arquivo quando o servidor não informa | P1 | P | Feito em Configurações, na conta; testado no GreenMail (ADR 0025) |
| 4.12 | Conta removida e adicionada de novo repete as conversas na lista | P2 | M | Feito: a mesma caixa volta para a mesma conta (ADR 0025) |
| 4.14 | Mensagens de conta POP3 eram baixadas e guardadas, mas não apareciam nas conversas | P0 | P | Corrigido; o teste no GreenMail agora confere a conversa, não só o arquivo. As já baixadas aparecem na próxima organização |
| 4.13 | Duas aparências corporativas, claras e escuras | P2 | P | Feito: Grafite e gelo, Pinho e latão (ADR 0020) |
| 4.6 | Política de retenção: remover do servidor só com backup verificado e chave confirmada (spec §9) | P0 | G | Feito, desligado por padrão, testado só no GreenMail (ADR 0022). Bloqueado no Gmail até haver uma conta de teste |
| 4.7 | Exportar `.eml` em aberto; restaurar só uma conta ou conversa | P2 | M | Feito (ADR 0023) |

## Fase 5 — Sincronização (iniciada em 2026-12-26 por autorização do usuário, sem os gates)
| # | Item | Prio | Tam | Estado |
|---|---|---|---|---|
| 5.1 | Eventos imutáveis, relógio lógico, cursores, conflitos determinísticos | P0 | G | Feito (ADR 0026); 60 rodadas aleatórias com 3 dispositivos simulados convergiram |
| 5.2 | Lugar comum: pasta ou Google Drive, criptografado | P0 | G | Feito; pasta local testada em duas janelas, Drive só no simulador |
| 5.3 | Um dispositivo recebe cada conta POP3; mensagens vão aos outros | P0 | M | Feito |
| 5.4 | Retenção espera a sincronização | P0 | P | Feito |
| 5.5 | Tela Dispositivos: começar, entrar, chave, retirar, sair | P0 | M | Feito |
| 5.6 | Dois computadores de verdade e Drive real | P0 | P | **Pendente do usuário** |

## Fase 6 — Android (iniciada em 2026-12-26 por autorização do usuário, sem os gates)

| # | Item | P | Tam. | Estado |
|---|---|---|---|---|
| 6.1 | Tela de uma coluna, cofre no Keystore, anexos e certificados (ADR 0024) | P0 | G | Feito |
| 6.2 | Receber com o app fechado, congelado ou fora da tela (ADR 0027) | P0 | G | Feito, testado no emulador |
| 6.3 | Avisos de mensagem nova, sem assunto, desligados por padrão | P1 | M | Feito, testado no emulador |
| 6.4 | Backup e restauração em parte pelo Google Drive | P1 | M | Feito; login e Drive reais não testados |
| 6.5 | Apagar cópias de anexos que nenhum rascunho usa | P2 | P | Feito |
| 6.6 | Importar, exportar e backup em pasta pelo celular (ADR 0030) | P2 | M | Feito, testado no emulador com dados fictícios |
| 6.7 | Uso num celular de verdade, com a sincronização entre ele e o computador | P0 | P | **Pendente do usuário** |
| 6.8 | Configurações em lista de grupos. Escolha do usuário entre três mockups, em 2026-12-26 | P1 | P | Feito; testado no app do Windows em tamanho de celular, falta no aparelho |
| 6.9 | Assinatura das pessoas no painel de detalhes da conversa, no computador. Escolha do usuário entre três mockups, em 2026-12-27 | P1 | M | Feito; testado com mensagens fictícias, falta com e-mails reais |

## Fase 7 — Release (iniciada em 2026-12-26 por autorização do usuário, sem os gates)

| # | Item | P | Tam. | Estado |
|---|---|---|---|---|
| 7.1 | Instaladores Windows e Linux, APK assinado, somas e publicação automática (ADR 0024) | P0 | G | Feito |
| 7.2 | Versão portátil para Windows (ADR 0028) | P1 | P | Feito |
| 7.3 | Aviso de versão nova, sem instalar sozinho | P1 | P | Feito |
| 7.4 | Acessibilidade: axe-core em todas as telas e cores, foco pelo teclado | P0 | M | Feito; falta usar leitores de tela de verdade |
| 7.5 | Lista de licenças e SBOM CycloneDX | P1 | P | Feito |
| 7.6 | Benchmarks finais no Windows | P0 | M | Feito (PERFORMANCE.md); a execução de 24 h tem roteiro (`scripts/bench-24h.ps1`), falta o resultado |
| 7.7 | Assinatura digital do Windows | P1 | P | **Bloqueado:** exige certificado pago |
| 7.8 | Testes com contas e aparelhos reais (PENDING_TESTS.md) | P0 | M | **Pendente do usuário** |
| 7.9 | App em português, inglês e espanhol, com a opção nas Configurações (ADR 0029). Pedido do usuário em 2026-12-27 | P1 | G | Feito; falta revisão das traduções por falantes nativos |
