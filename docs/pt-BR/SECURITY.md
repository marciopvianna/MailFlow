<a href="../SECURITY.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="SECURITY.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# Segurança e privacidade

## Threat model inicial (STRIDE resumido)
| Fronteira | Ameaça | Controle |
|---|---|---|
| HTML de e-mail → UI | XSS, exfiltração por CSS, rastreamento, navegação | Sanitização (ammonia) + visualização isolada sem IPC, CSP sem scripts, bloqueio de recursos remotos por padrão |
| Anexos | Execução, path traversal, bombas de descompressão | Nomes sanitizados, staging, sem execução automática, limites de tamanho/expansão |
| Convites .ics | Texto malicioso, URLs, arquivos gigantes | Texto tratado como não confiável, limite de tamanho, URLs nunca abertas sem ação explícita |
| IPC | Comando privilegiado chamado por conteúdo | Capabilities mínimas; conteúdo isolado não tem acesso ao IPC; validação de DTO no backend |
| Banco/arquivos locais | Leitura por outro usuário | Diretório por usuário com permissões restritas; EML em claro documentado como trade-off |
| Credenciais | Vazamento em logs/backup/QR | Cofre do SO; redaction de logs; nunca em backup ou QR |
| OAuth/Drive | Escopo excessivo, token roubado, resposta forjada | Escopo único `drive.file`; navegador externo; PKCE S256 e `state`; escuta em 127.0.0.1 só durante o login (máx. 5 min); credencial e token só no cofre do SO; nada disso passa pelo IPC ([ADR 0021](adr/0021-google-drive-backup.md)) |
| Restauração | Backup adulterado | Manifesto com hashes e HMAC, cifra `age`, caminhos restritos, expansão limitada, perfil novo à parte (ADR 0017) |
| Pasta do backup | Leitura por terceiros | Cifra no cliente; chave só no cofre do SO e com o usuário; nada do conteúdo nem das contas em claro |
| Atualizações | Binário adulterado | Builds assinados, verificação de origem (Fase 7) |

## Fase 0 — controles aplicados
- CSP restritiva em `tauri.conf.json` (`default-src 'self'`; sem `unsafe-eval`; `img-src 'self' data:`; sem conexões externas).
- Capabilities: só `core:default` para a janela principal; nenhum plugin de shell/fs/http.
- Commands validam limites (`limit ≤ 100`, tamanho da busca ≤ 200 caracteres, nome de pasta ≤ 80).
- Devtools desligadas no build release (padrão do Tauri 2 sem feature `devtools`).
- Dados 100% sintéticos; nenhum segredo no repositório.

## Fase 1 — controles aplicados e testados
- **Visualizador isolado** (ADR 0009): conteúdo de e-mail fora do IPC, via protocolo `mfview`, em iframe `sandbox=""` com CSP de resposta `default-src 'none' … sandbox`. Testado no WebView2 real com fixture hostil: 0 requisições, 0 pré-conexões, 0 chamadas IPC. Controle positivo confirma que o detector funciona (sem sandbox, 17 vazamentos e o IPC do Tauri executa um command a partir do iframe).
- **WebView sem rede no release**: proxy inexistente sem exceção para loopback. Elimina a pré-conexão TCP que um `<iframe>` aninhado provoca mesmo com CSP.
- **Cofre do SO** (ADR 0008): testado no Gerenciador de Credenciais real; nenhuma credencial real existe ainda. Linux (Secret Service): ida e volta testada em contêiner. Android (Keystore): testado no emulador.
- **Perfil**: recusa pasta de rede, removível ou sincronizada; bloqueio de instância; permissões 0700 no Unix (Windows herda a ACL de `LOCALAPPDATA`).
- **Arquivos `.eml`**: nome sempre UUID; nunca sobrescritos; nada vindo do conteúdo entra em caminho.
- `cargo audit` (2026-12-27): nenhuma vulnerabilidade depois de atualizar o componente do cofre no Linux (RUSTSEC-2026-0724, ADR 0008); 3 avisos "sem manutenção" (`basic-toml`, `chrono`, `pin-utils`). O `pnpm audit` roda no CI a cada envio.

## Fase 2 — controles aplicados e testados (ADR 0010)
- **Apagar no servidor** só acontece pela política de retenção, desligada por padrão, com o backup lido de volta na mesma rodada e o alvo exato conferido ([ADR 0022](adr/0022-retention-policy.md)). O código não tem `EXPUNGE` comum nem `DELETE` de pasta. Leitura com `EXAMINE` e `BODY.PEEK[]`. Só por ação do usuário há `UID STORE` de `\Seen`, `UID MOVE` e, no Gmail, `UID COPY`, em UIDs exatos ([ADR 0019](adr/0019-server-actions.md)). Atenção: o servidor pode esvaziar a Lixeira sozinho; por isso mover para lá exige a cópia local íntegra.
- **TLS obrigatório**: confiança do sistema ou certificado fixado por SHA-256 com confirmação do usuário; sem modo "aceitar inválido"; STARTTLS ausente é erro, nunca texto puro. Testado (pin errado e certificado autoassinado recusados).
- **Credenciais**: senha só no cofre, chave sem endereço de e-mail; removida ao desconectar (verificado no Gerenciador de Credenciais). Erros guardados e enviados à UI são códigos estáveis, nunca texto do servidor.
- **SMTP ambíguo nunca é reenviado sozinho** (testado com servidor que cai depois do DATA).
- **EHLO** sem o nome da máquina.
- Dados do WebView2 dentro do perfil (`cache/webview`); autoteste de isolamento repetido depois da mudança: 0 requisições, 0 pré-conexões, 0 IPC.

Riscos conhecidos da Fase 2: provedor `ring` do rustls obsoleto (sem pós-quântico); sem OAuth; senha em memória sem zeroização.

Fase 3 ("Ver original", ADR 0009 adendo):
- HTML sanitizado com ammonia antes do `mfview`: sem scripts, handlers, frames, objetos, formulários, SVG nem links navegáveis; imagens só `cid:` (convertidas em `data:`, PNG/JPEG/GIF/WebP/BMP, até 2 MiB cada e 12 MiB no total) ou `data:image/`; imagens e `url()` remotos retirados e contados.
- Janela própria (`original-<id>`) com as mesmas camadas da principal (mesma pasta e mesmos argumentos do WebView, portanto sem rede no release); só os cabeçalhos passam pelo IPC.
- Diagnóstico sobre 14.580 mensagens reais: 0 pânicos; 0 `<script`, handler `on*`, frame/objeto, formulário ou SVG no documento final.

Fase 3 (responder/encaminhar, ADR 0012): cabeçalhos, citação e anexos do original são derivados do `.eml` no backend. Anexos novos vêm de um diálogo aberto pelo backend (`tauri-plugin-dialog` em Rust): a UI recebe só identificador, nome e tamanho, e a capability não concede comandos do plugin. O HTML citado passa pela limpeza de envio.

Imagens externas (ADR 0009 adendo 2): só depois de confirmação ou para remetente marcado como confiável. O backend baixa as imagens (sem rede local, só bitmaps verificados pelos bytes, com limites de tamanho e tempo) e as embute como `data:`; o WebView continua sem rede.

Riscos conhecidos: WebKitGTK sem teste de isolamento; segredos sem zeroização em memória; links do tipo `mailto:` não abrem.

E-mails montados na conversa ([ADR 0031](adr/0031-designed-emails-in-the-conversation.md)): mesmo visualizador e mesmo `sandbox=""`. O documento só pede `/height/` e `/link/`, com números, e nada vai para a rede. Um link abre no navegador depois que o app mostra o site e o endereço completo; só `http` e `https`.

Confirmações: até a 0.5.0, perguntas como "Desconectar a conta?" e "Confiar neste certificado?" não apareciam e valiam como "sim". Corrigido na 0.6.0, com um teste contra o `confirm` do navegador.

## Checklist permanente
- [ ] Nenhum segredo/body/assunto/destinatário em logs ou eventos.
- [ ] Toda string de e-mail renderizada como texto, nunca `{@html}` sem sanitização.
- [ ] Consultas SQL parametrizadas.
- [ ] `cargo audit` / `pnpm audit` antes de cada release; SBOM e licenças antes de distribuir.
- [ ] Telemetria desligada (não existe).
