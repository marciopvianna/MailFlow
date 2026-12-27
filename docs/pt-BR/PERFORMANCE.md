<a href="../PERFORMANCE.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="PERFORMANCE.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Desempenho

Metas e protocolo vêm da [especificação §13](MASTER_SPEC.md). Este documento registra o **método**, as **medições reais** e as **limitações**. Número que não foi medido não entra aqui.

## Metas (desktop)

| Cenário | Meta |
|---|---|
| Sem contas, em repouso | ≤ 100 MB |
| 1 conta, 1.000 e-mails | ≤ 120 MB |
| 3 contas, 50.000 e-mails | ≤ 150 MB em uso normal |
| Conversa com 500 mensagens | ≤ 150 MB em uso normal |
| Busca em 100.000 mensagens | ≤ 150 MB em uso normal |
| CPU em repouso | 0 a 1 % |
| Início quente até a UI utilizável | < 2 s |

Memória sempre somada sobre **todos os processos do app**: `mailflow-desktop.exe` e os processos `msedgewebview2.exe` filhos (navegador, GPU, renderizador, rede, armazenamento, crashpad).

## Método (Windows)

- **Build:** release (`pnpm build`, LTO, `codegen-units=1`, `strip`).
- **Script:** [scripts/bench-windows.ps1](../../scripts/bench-windows.ps1). Ele abre o app com `MAILFLOW_BENCH=1` e, a cada ~500 ms, lê a árvore de processos (`Win32_Process`) e soma o `WorkingSetPrivate` de cada processo (`Win32_PerfRawData_PerfProc_Process`). Também registra `PrivateBytes` (memória comprometida) e o tempo total de CPU.
- **Roteiro dentro do app** ([lib/bench.ts](../../apps/desktop/src/lib/bench.ts)), igual em todas as execuções:
  1. espera 3 s;
  2. rola a lista por 2.000 linhas, carregando páginas de 100;
  3. abre a conversa de 500 mensagens e carrega todas, rolando ao topo;
  4. busca "proposta";
  5. abre a Agenda em modo Mês ampliado;
  6. volta às Conversas;
  7. fica ocioso 30 s.

  Cada etapa grava uma marca em `bench-marks.log` e segura o estado por 1,5 s, para as amostras caírem na fase certa.
- **Ocioso:** mediana das amostras entre 10 s e 30 s depois da marca `idle_start`. CPU ociosa = ΔCPU de todos os processos / (tempo × 12 núcleos lógicos).
- **Início:** tempo do início do processo Rust até a marca `ui_ready`, que é gravada dois quadros depois da primeira página da lista pintada. A coluna "lançamento até a UI" inclui também o `Start-Process`.
- **Início quente:** o primeiro lançamento de cada cenário gera os dados e não é medido. O cache de arquivos do Windows não é esvaziado, porque isso exige reiniciar. Início a frio não foi medido.
- **Três execuções por cenário.**

## Ambiente da medição de 2026-12-18

| Item | Valor |
|---|---|
| SO | Windows 10 Pro 22H2 (10.0.19045) |
| CPU / RAM | AMD Ryzen 5 5600 (6 núcleos, 12 threads) / 15,9 GB |
| WebView2 | 159.0.4402.55 (Evergreen) |
| Build | release, commit da Fase 0 (a medição da Fase 1 está na seção própria) |
| Flags do WebView2 | `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --js-flags=--optimize-for-size` |
| Dados | sintéticos e determinísticos (semente 20261218), gerados por `mailflow-storage` |

## Resultados (Windows)

Arquivos brutos: [benchmarks/results/windows-20261218-023909-summary.csv](../../benchmarks/results/windows-20261218-023909-summary.csv) e as amostras `-samples.csv` (uma linha a cada ~600 ms).

| Cenário | Início (mediana; mín.–máx.) | Ocioso (mediana; faixa das 3 execuções) | Pico máximo | CPU ociosa | Meta | Situação |
|---|---|---|---|---|---|---|
| Sem contas (`empty`) | 391 ms; 365–405 | **71,4 MB**; 71,3–71,6 | 73,1 MB | ≤ 0,01 % | ≤ 100 MB | atendida |
| 1 conta, 1.000 mensagens (`small`) | 405 ms; 402–409 | **119,7 MB**; 117,4–121,0 | 157,8 MB (transitório, ver abaixo) | ≤ 0,02 % | ≤ 120 MB | **no limite**: 1 de 3 execuções acima (121,0) |
| 3 contas, 50.000 mensagens (`standard`) | 392 ms; 386–397 | **126,8 MB**; 124,8–127,5 | 137,0 MB | ≤ 0,03 % | ≤ 150 MB | atendida |
| 3 contas, 100.000 mensagens (`large`) | 411 ms; 407–436 | **118,8 MB**; 117,7–120,1 | 126,4 MB | ≤ 0,01 % | ≤ 150 MB | atendida |

Picos por fase, maior valor entre as 3 execuções:

| Cenário | Lista rolada | Conversa de 500 msgs | Busca | Agenda ampliada |
|---|---|---|---|---|
| small | 88,5 MB | 109,7 MB | 126,5 MB | 130,1 MB |
| standard | 130,9 MB | 126,2 MB | 136,8 MB | 136,3 MB |
| large | 125,1 MB | 122,7 MB | 126,4 MB | 122,9 MB |

**Pico transitório de 157,8 MB** (`small`, execução 3, em t = 12,5 s). Foi uma única amostra, logo depois de voltar da Agenda para as Conversas, quando a lista e a linha do tempo são remontadas. Duração: menos de 1,2 s (a amostra seguinte, 0,6 s depois, já marcava 132,7 MB). Recuperação: 129 MB em 4 s e 117 MB ao fim do ocioso. Nas outras 11 execuções o pico não passou de 137 MB.

**Composição típica** (`small`, ocioso depois do roteiro): renderizador ~52 MB, processo de GPU ~30 MB, navegador WebView2 ~24 MB, rede ~6 MB, armazenamento ~3 MB, crashpad ~2 MB, `mailflow-desktop.exe` ~5 MB. A memória quase não muda com o volume de dados (1k a 100k mensagens), porque a lista e a linha do tempo são virtualizadas. O custo vem da base do WebView depois que a interface é usada.

**Memória comprometida (PrivateBytes)** chega a 375–414 MB com dados e 188 MB sem contas. Ela inclui reservas do V8 e da GPU que não estão residentes na RAM. Fica registrada como métrica auxiliar; a métrica das metas é o working set privado.

Tempos do roteiro (mediana):

| Operação | small | standard | large |
|---|---|---|---|
| Carregar a conversa de 500 msgs inteira (páginas de 50 rolando ao topo) | 148 ms | 153 ms | 152 ms |
| Rolar 2.000 linhas da lista (rolagem programada, um quadro por tela) | 143 ms\* | 1.743 ms | 1.719 ms |

\* A base `small` tem menos de 2.000 conversas, então a rolagem termina antes.

### Redução aplicada: `--js-flags=--optimize-for-size`

Medição pontual no cenário `small`, depois do roteiro, com o mesmo método por processo:

| Flags do WebView2 | Renderizador | Total |
|---|---|---|
| padrão do Tauri | 90 MB | 163 MB |
| + `--enable-low-end-device-mode` | 56 MB | 124 MB |
| + `--js-flags=--optimize-for-size` (**adotado**) | 55 MB | 125 MB |
| padrão + `--disable-gpu` | 90 MB | 139 MB |
| `optimize-for-size` + `--disable-gpu` (adotado em 2026-12-27, ver o item 4.9) | 54 MB | 103 MB |

Adotei `optimize-for-size` porque mexe só no heap do JavaScript. `low-end-device-mode` dá o mesmo ganho, mas também altera rasterização e caches.

`--disable-gpu` economiza mais ~18 MB, porque o processo de GPU cai de 30 para 10 MB. Em troca, toda a composição passa para a CPU. Fluidez e CPU durante a rolagem e a animação da Agenda **não foram medidas** com essa opção, por isso ela não foi adotada.

## Fase 1: nova medição (2026-12-18, 09:16–09:28)

Mesmo método, máquina e roteiro da Fase 0. Mudanças no executável desde então: perfil com bloqueio e verificação de integridade no início (em thread própria), cofre, protocolo `mfview`, tela Configurações e **WebView sem rede** (`--proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback>`). Arquivo bruto: [windows-20261218-091651-summary.csv](../../benchmarks/results/windows-20261218-091651-summary.csv).

| Cenário | Início (mediana; mín.–máx.) | Ocioso (mediana; faixa) | Pico máximo | Fase 0 (ocioso) | Meta | Situação |
|---|---|---|---|---|---|---|
| `empty` | 398 ms; 384–419 | **72,3 MB**; 72,3–75,6 | 77,0 MB | 71,4 MB | ≤ 100 MB | atendida |
| `small` | 385 ms; 375–437 | **120,2 MB**; 115,2–120,5 | 142,0 MB | 119,7 MB | ≤ 120 MB | **no limite**: 2 de 3 execuções acima (120,2 e 120,5) |
| `standard` | 388 ms; 380–407 | **121,8 MB**; 118,9–127,0 | 131,4 MB | 126,8 MB | ≤ 150 MB | atendida |
| `large` | 411 ms; 404–411 | **124,6 MB**; 124,2–125,9 | 139,5 MB | 118,8 MB | ≤ 150 MB | atendida |

CPU ociosa ≤ 0,08 % em todas as execuções. Picos por fase (maior das 3): conversa de 500 mensagens 134,2 / 122,7 / 130,3 MB e busca 142,0 / 129,5 / 139,5 MB (small / standard / large).

Leitura: a fundação não mudou a memória de forma mensurável. As diferenças de −5 a +6 MB entre as fases ficam dentro da variação entre execuções da mesma fase (até 8 MB em `standard`). O cenário `small` continua encostado na meta de 120 MB. A opção de reduzir sem alterar a interface continua sendo `--disable-gpu` (cerca de −18 MB, custo de CPU e fluidez não medido); decisão pendente, a tomar com medição de rolagem.

Ressalva: durante parte desta medição rodei `cargo test` (cerca de 1 min de CPU) em paralelo. Os números de memória são da árvore de processos do app e não incluem o compilador. Os tempos de início podem ter sido afetados; o maior deles (437 ms) ainda está muito abaixo da meta de 2 s.


## Fase 2: nova medição (2026-12-18, 11:06–11:14)

Mesmo método e roteiro, só `empty` e `small` (os cenários com dados sintéticos não exercitam e-mail real). Mudanças no executável: crates `mailflow-mail` e `mailflow-engine` (rustls, async-imap, mail-send, mail-parser), runtime tokio com laço de fundo a cada 60 s, tela de Contas e dados do WebView2 em `cache/webview`. Nenhuma conta cadastrada. Arquivo bruto: [windows-20261218-110620-summary.csv](../../benchmarks/results/windows-20261218-110620-summary.csv).

| Cenário | Início (mediana; mín.–máx.) | Ocioso (mediana; faixa) | Pico máximo | Fase 1 (ocioso) | Meta | Situação |
|---|---|---|---|---|---|---|
| `empty` | 433 ms; 426–439 | **75,3 MB**; 73,4–76,3 | 77,8 MB | 72,3 MB | ≤ 100 MB | atendida |
| `small` | 397 ms; 376–412 | **121,7 MB**; 118,5–124,2 | 165,7 MB (transitório) | 120,2 MB | ≤ 120 MB | **estourada**: 2 de 3 execuções acima (121,7 e 124,2) |

CPU ociosa ≤ 0,07 %. Picos por fase em `small`: conversa de 500 mensagens 110,4 MB, busca 137,5 MB. O pico de 165,7 MB foi da primeira execução (as outras duas: 137,5 e 139,8 MB), no mesmo ponto de remontagem da lista descrito na Fase 0.

Leitura: +1,5 a +3 MB na mediana, dentro da variação entre execuções, mas o cenário `small` passou da meta de 120 MB na mediana. Não oculto: a meta de 1 conta / 1.000 e-mails está **estourada por 1,7 MB** nesta medição. A redução sem mexer na interface continua sendo `--disable-gpu` (cerca de −18 MB, medido na Fase 0; custo de CPU e fluidez não medido). Decisão do usuário pendente.

**Medição pontual com conta real de teste** (GreenMail, release, depois de cadastrar, sincronizar 12 mensagens, enviar e desconectar pela UI; sem o roteiro do benchmark): 7 processos, **107 MB** de working set privado somado, mesmo método do script. Conta Gmail real (build de desenvolvimento, durante a primeira sincronização de cerca de 14,5 mil mensagens, amostras a cada 5–8 s): cerca de **129 MB** em regime, pico observado **149 MB** (núcleo Rust 12–41 MB). Medição pontual, sem o script; repetir no release.
## Fase 3: medição de fechamento (2026-12-19)

Release com tudo da Fase 3, Windows 10, 2.000 mensagens sintéticas, sem conta conectada, uma execução com três leituras:

| Medida | Resultado |
|---|---|
| Working set privado, 7 processos (incluindo o WebView) | 78,7 MB |
| Private bytes | 200,9 MB |

As três leituras saíram iguais, com o app ocioso; não há mediana de várias execuções nem pico em uso. Isolamento do visualizador: 0 requisições, 0 pré-conexões e 0 chamadas IPC no modo de produção.

Numa cópia de um banco real com 14.595 mensagens: migration 0010 em 0,01 s; atualização dos contatos 63 ms (mediana); sugestão de endereço 0,3 ms. Sincronização do Gmail sem novidades: 12,1 s e 11,9 s.

## Fase 4: backup (2026-12-19)

Motor em release, sem a interface, com 14.602 mensagens reais (3,9 GB): primeira cópia 138,3 s; segunda 1,6 s; conferência completa 7,4 s; restauração 41,0 s; pico de 31 MB de memória privada. Uma execução de cada. Detalhes no [ADR 0017](adr/0017-encrypted-local-backup.md). Contagem de não lidas no mesmo banco (9.435 conversas): cerca de 13 ms. Aplicativo em release com 2.000 mensagens sintéticas, todos os processos: 87,9 e 94,0 MB de memória privada residente em duas execuções (78,7 MB no fim da Fase 3); a memória durante um backup pela interface não foi medida.

Com os filtros novos e a importação, mesmo cenário (2.000 mensagens sintéticas, três leituras por execução, 2026-12-19): 104,5 a 106,5 MB, 95,7 a 100,8 MB e 115,5 a 117,2 MB em três execuções. O executável de 2026-12-18, medido alternadamente na mesma hora, deu 93,3 a 106,8 MB e 83,5 MB em duas. A variação entre execuções é grande; a alta é provável, sem causa isolada, e fica abaixo da meta de 150 MB. Memória durante uma importação pela interface: não medida.

### Alta de memória desde a Fase 3 (item 4.9, 2026-12-26)

Fim da Fase 3 (`3b93845`) contra a versão atual (`f72ed0d`), no mesmo computador, cenário `small` (1 conta, 1.000 mensagens). Seis execuções de cada, na ordem antiga, atual, atual, antiga.

| Working set privado, todos os processos | Fim da Fase 3 | Atual |
|---|---|---|
| Ocioso, mediana (faixa) | 118,9 MB (116,8 a 121,6) | **124,3 MB** (120,4 a 130,1) |
| Pico na busca, mediana | 138,2 MB | 146,6 MB |
| Pico total, mediana (máximo) | 148,7 MB (159,8) | 152,6 MB (163,7) |

A alta existe e é de cerca de 5 MB em repouso, muito menor que a suspeita de 2026-12-19. **O cenário `small` passou da meta de 120 MB** e continua abaixo da meta geral de 150 MB em repouso; os picos passam dela por instantes nas duas versões. A causa não foi isolada por processo.

## Versão 0.2.0: medição final no Windows (2026-12-26)

Executável de release da 0.2.0, mesmo método e roteiro, três execuções por cenário, dados sintéticos e nenhuma conta conectada. Mesmo computador das medições anteriores. Arquivo bruto: [windows-20261226-121231-summary.csv](../../benchmarks/results/windows-20261226-121231-summary.csv).

| Cenário | Início (mediana; mín.–máx.) | Ocioso (mediana; faixa) | Pico (mediana; máximo) | Meta | Situação |
|---|---|---|---|---|---|
| `empty` | 370 ms; 368–373 | **74,9 MB**; 73,8–76,6 | 76,2 MB; 77,8 | ≤ 100 MB | atendida |
| `small` | 370 ms; 359–398 | **119,2 MB**; 118,6–123,7 | 143,4 MB; 160,8 | ≤ 120 MB | atendida na mediana, no limite: 1 de 3 execuções acima |
| `standard` (50.000) | 411 ms; 367–424 | **123,1 MB**; 123,0–124,9 | 131,0 MB; 132,5 | ≤ 150 MB | atendida |
| `large` (100.000) | 413 ms; 378–458 | **125,3 MB**; 114,1–125,7 | 140,0 MB; 143,5 | ≤ 150 MB | atendida |

CPU ociosa de no máximo 0,03 %. Conversa de 500 mensagens: pico de 141,0 MB no pior caso. Com três execuções não há p95 útil; a tabela traz a faixa inteira.

Limites desta medição:

- Uma das três execuções de `small` passou de 150 MB por instantes (160,8 MB).
- O `small` ficou 5 MB abaixo da medição do item 4.9, feita no mesmo dia. A diferença cabe na variação entre execuções e **não prova que a alta foi corrigida**.
- Outro processo do MailFlow, de um teste, ainda estava aberto no primeiro minuto, durante o cenário `empty`. Ele não entra na soma de memória, mas pode ter afetado o tempo de início desse cenário.
- Contas conectadas, com a escuta de mensagens novas ligada, não entram no roteiro. A execução de 24 h também não foi feita.

## Versão 0.4.0: idiomas do app (2026-12-27)

Executável release da 0.4.0, mesmo método, computador e dados sintéticos, três execuções por cenário. Arquivos brutos: [português](../../benchmarks/results/windows-20261227-091928-summary.csv) e [inglês](../../benchmarks/results/windows-20261227-092748-summary.csv).

| Cenário | Idioma | Início (mediana; mín–máx) | Ocioso (mediana; faixa) | Pico (mediana; máximo) | Meta | Situação |
|---|---|---|---|---|---|---|
| `empty` | português | 393 ms; 352–504 | **77,3 MB**; 74,8–77,8 | 78,5 MB; 79,1 | ≤ 100 MB | atendida |
| `small` | português | 433 ms; 392–504 | **121,1 MB**; 119,3–121,8 | 142,0 MB; 143,0 | ≤ 120 MB | **passou 1,1 MB** |
| `small` | inglês | 354 ms; 347–355 | **122,6 MB**; 119,1–124,3 | 143,9 MB; 144,4 | ≤ 120 MB | **passou 2,6 MB** |
| `standard` (50.000) | português | 373 ms; 361–378 | **122,9 MB**; 117,1–127,2 | 138,5 MB; 153,6 | ≤ 150 MB | atendida em repouso; uma execução passou por instantes |
| `standard` (50.000) | inglês | 353 ms; 348–362 | **125,0 MB**; 122,3–127,3 | 138,8 MB; 139,2 | ≤ 150 MB | atendida |

O inglês usou de 1,5 a 2,1 MB a mais que o português, que não precisa de dicionário. A diferença é menor que a variação entre execuções. O instalador do Windows foi de 6,27 para 6,33 MB. O cenário `large` e o espanhol não foram medidos nesta versão.

## Processo gráfico do WebView (item 4.9, 2026-12-27)

A redução que faltava decidir era `--disable-gpu`: o WebView deixa de usar a placa de vídeo e desenha pela CPU. O roteiro ganhou uma etapa de fluidez, depois do repouso: 5 s de rolagem contínua da lista e 5 s abrindo e fechando a Agenda ampliada, a cada 60 quadros. "Lento" é um intervalo acima de 25 ms entre quadros. Arquivos brutos: [140009](../../benchmarks/results/windows-20261227-140009-summary.csv), [140350](../../benchmarks/results/windows-20261227-140350-summary.csv), [140731](../../benchmarks/results/windows-20261227-140731-summary.csv), [141151](../../benchmarks/results/windows-20261227-141151-summary.csv), [141442](../../benchmarks/results/windows-20261227-141442-summary.csv).

**Uso comum:** cenário `small`, janela de 1280×800, 12 núcleos lógicos, três execuções de cada. Mediana (faixa).

| Medida | Atual | `--disable-gpu` | `--enable-low-end-device-mode` |
|---|---|---|---|
| Ocioso | 121,2 MB (119,9–121,4) | **102,1 MB** (100,5–103,7) | 121,4 MB (119,8–122,2) |
| Pico | 143,1 MB (141,7–144,6) | **121,0 MB** (121,0–123,1) | 144,9 MB (144,4–146,5) |
| CPU na rolagem | 2,8 % | 5,3 % | 5,6 % |
| CPU na Agenda | 3,3 % | 6,8 % | 4,0 % |
| Quadros lentos | 0 | 0 | 0 |

**Caso difícil:** cenário `standard`, janela maximizada em 3440×1440, app limitado a 2 núcleos lógicos, duas execuções de cada (os dois valores).

| Medida | Atual | `--disable-gpu` |
|---|---|---|
| Ocioso | 133,0 e 134,4 MB | 122,6 e 131,7 MB |
| Pico | 163,5 e 170,5 MB | 158,8 e **202,9 MB** |
| CPU na rolagem | 7,1 e 7,2 % | 9,4 e 10,2 % |
| Quadros lentos na rolagem | 0 e 0 | 0 e 0 |
| Quadros lentos na Agenda | 0 de 640 e 0 de 641 | **50 de 432 e 48 de 437** |

A CPU é a parte dos 12 núcleos; com o limite de 2 núcleos, o máximo possível é 16,7 %.

Leitura: numa janela comum a economia é de cerca de 19 MB em repouso e 22 MB no pico, sem perda visível. Numa janela muito grande em computador fraco, a economia cai para 1 a 12 MB, a animação da Agenda engasga e um dos picos foi maior. O modo de pouca memória não ajuda e fica descartado. **Adotado em 2026-12-27, por decisão do usuário.**

Medição do executável já com a opção, três execuções por cenário ([arquivo bruto](../../benchmarks/results/windows-20261227-143509-summary.csv)):

| Cenário | Ocioso (mediana; faixa) | Pico (mediana; máximo) | Meta | Situação |
|---|---|---|---|---|
| `empty` | **64,6 MB**; 64,5–71,9 | 73,7 MB; 80,0 | ≤ 100 MB | atendida |
| `small` | **103,4 MB**; 103,1–103,4 | 123,8 MB; 124,1 | ≤ 120 MB | atendida em repouso |
| `standard` (50.000) | **107,3 MB**; 100,0–112,7 | 125,9 MB; 128,2 | ≤ 150 MB | atendida |

Nenhum quadro lento na rolagem. O autoteste de isolamento passou nos três modos com a opção ligada. O cenário `large` não foi medido.

Limites: um só computador, com placa de vídeo dedicada; o limite de núcleos imita um computador fraco, mas não um lento. Consumo de bateria, vídeo integrado e e-mails com HTML pesado não foram medidos.

## Consultas SQLite

[`mailflow-sqlbench`](../../crates/mailflow-storage/src/bin/mailflow-sqlbench.rs), em release, 50 execuções por consulta depois de um aquecimento. Saídas completas: [50k](../../benchmarks/results/sqlbench-50k-20261218.txt) e [100k](../../benchmarks/results/sqlbench-100k-20261218.txt).

| Consulta | 50k msgs: mediana / p95 | 100k msgs: mediana / p95 |
|---|---|---|
| Conversas: primeira página (100) | 0,086 / 0,096 ms | 0,090 / 0,110 ms |
| Conversas: página 21 por cursor | 0,172 / 0,182 ms | 0,176 / 0,189 ms |
| Conversas: pasta com subpasta | 0,206 / 0,249 ms | 0,205 / 0,225 ms |
| Mensagens: 50 por cursor | 0,076 / 0,086 ms | 0,076 / 0,085 ms |
| Busca "proposta" (termo comum) | 7,0 / 7,6 ms | 15,7 / 17,8 ms |
| Busca "relatorio semanal" (sem acento) | 1,1 / 1,1 ms | 2,1 / 3,3 ms |
| Agenda, 60 dias | 0,011 / 0,013 ms | 0,013 / 0,023 ms |

Todas as consultas de lista, mensagens e agenda usam **índice de cobertura** (`EXPLAIN QUERY PLAN`). Banco de 15,5 MB com 50k mensagens e 30,8 MB com 100k.

A busca por um termo muito comum cresce de forma linear com o número de ocorrências, porque o resultado é ordenado por recência e não por relevância. Ainda está bem abaixo de 100 ms, mas é o ponto a observar com 500k mensagens (Fase 3).

## Referência: Thunderbird

[scripts/bench-thunderbird-empty.ps1](../../scripts/bench-thunderbird-empty.ps1) cria um perfil novo e temporário (`-profile <pasta> -no-remote`), sem contas, espera 40 s e mede 20 s com o mesmo método de árvore de processos. O perfil real do usuário não é usado.

| App | Cenário | Ocioso (mediana das 3 execuções) | Pico | Processos |
|---|---|---|---|---|
| Thunderbird 162.0 | sem contas | 212,0 MB (210,2–212,7) | 216,6 MB | 6 |
| MailFlow Fase 0 | sem contas | 71,4 MB (71,3–71,6) | 73,1 MB | 7 |

As duas medições têm limites que impedem tirar conclusões mais amplas:

- **Telas diferentes.** A tela do Thunderbird durante a medição não foi inspecionada (perfil novo, possivelmente com o assistente de conta aberto). O MailFlow mostra a interface vazia.
- **Comparação com 50.000 mensagens: pendente.** Ela exige importar um mbox equivalente no Thunderbird e abrir a pasta pela interface, o que não foi automatizado.

## Linux

Medição avulsa de 2026-12-24, em contêiner Ubuntu 24.04 com tela virtual e desenho por software: PSS de 244 a 248 MB, sem contas ou com 2.000 mensagens fictícias. **Acima da meta.** Falta medir num computador real.

[scripts/bench-linux.sh](../../scripts/bench-linux.sh), que soma o PSS da árvore via `/proc/<pid>/smaps_rollup`, está escrito mas **não foi executado**: não há distribuição Linux disponível no ambiente da Fase 0. Nenhum número de Linux é afirmado.

## Não medido ainda

- Início a frio.
- Execução de 24 h.
- I/O e disco durante a rolagem.
- Bandeja do sistema.
- Instalador.
- Renderização de HTML de e-mail.
- Sync com conta real grande (só GreenMail, 12 mensagens).
- Anexos.

Cada item entra na fase em que o recurso correspondente existir.

## Como reproduzir

```powershell
pnpm install
pnpm build
powershell -ExecutionPolicy Bypass -File scripts\bench-windows.ps1 -Runs 3
powershell -ExecutionPolicy Bypass -File scripts\bench-thunderbird-empty.ps1 -Runs 3
cargo run --release -p mailflow-storage --bin mailflow-sqlbench -- --messages 100000 --dir <pasta-temporária>
```
