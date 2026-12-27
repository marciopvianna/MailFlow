<a href="../../adr/0024-first-distribution.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0024-first-distribution.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0024 — Primeira distribuição: Windows, Linux e prévia para Android

- **Status:** aceita. A pedido do usuário, a distribuição veio antes das Fases 6 (Android) e 7 (empacotamento), que continuam abertas.

## Decisão
| Plataforma | Formato | Observação |
|---|---|---|
| Windows 10/11 x64 | Instalador NSIS por usuário, sem pedir administrador | Baixa o WebView2 se faltar. Sem assinatura digital: o SmartScreen avisa |
| Linux x64 | `.deb` e AppImage | Compilado no Ubuntu 22.04, por causa da glibc |
| Android 7+ (arm64) | APK, **prévia** | Assinado com a chave definitiva a partir da 0.1.2; 0.1.0 e 0.1.1 usaram chaves de teste |

- O app distribuído guarda os dados em `%LOCALAPPDATA%\MailFlow-perfil` (Windows) e `~/.local/share/mailflow` (Linux). No Windows o nome não é `MailFlow` porque o instalador põe o programa ali, e desinstalar não pode encostar nos e-mails. O modo de desenvolvimento continua em `MailFlow-dev`. As duas pastas nunca se misturam.
- Um perfil novo começa vazio. Conversas fictícias só no desenvolvimento e no benchmark.
- Cada pacote sai com `SHA256SUMS.txt` e com a lista de componentes de terceiros.

## Android
- **Tela:** a mesma interface, em uma coluna. O menu vira gaveta, e o Voltar do sistema fecha a conversa.
- **Senhas:** Keystore do Android (`android-native-keyring-store`). **Certificados:** verificador do sistema.
- **Isolamento:** sem os argumentos do WebView2, a rede do WebView é cortada por `blockNetworkLoads` na `MainActivity`. O sandbox e a CSP do ADR 0009 continuam.
- **Preenchimento automático desligado** no app: sem isso, o Android oferece salvar a senha do e-mail na conta do Google.
- **Requisito:** Android System WebView 123 ou mais novo, que a Play Store atualiza sozinha.
- **Backup do Google desligado** (`allowBackup=false`): os e-mails não saem do aparelho por ele.
- **Fora da prévia:** backup, importação, exportação, sincronização com o app fechado e notificações. As três primeiras dependem de escolher pastas, o que o diálogo do Tauri não oferece no Android (resolvido no ADR 0030). Sem backup, a política de retenção não pode ser ligada, o que é o comportamento seguro.

## Consequências
- **Chave definitiva do APK criada em 2026-12-26** (RSA 4096, certificado SHA-256 `ffeb276f…c222ab`, conferido a cada release). Quem tem a 0.1.0 ou a 0.1.1 ainda precisa desinstalar uma vez, e com isso os dados locais somem; depois disso o app atualiza por cima. Perder a chave ou a senha obriga a desinstalar de novo.
- A chave fica fora do repositório, com a senha no Gerenciador de Credenciais, e nos segredos do GitHub. Quem controla a conta do GitHub consegue assinar um APK como MailFlow.
- Não há atualização automática; desde a 0.2.0 o app pode avisar de versão nova (ADR 0028).
- No Android, a cópia de um arquivo anexado fica na pasta privada do app até o app abrir de novo sem rascunho que a use (ADR 0027).
- **Memória acima da meta de 150 MB no Linux e no Android.** Fica para as fases 6 e 7.
- As releases são geradas e publicadas pelo GitHub Actions quando uma tag `v*` é enviada. O APK é assinado num job separado da compilação, para que nenhum código de dependência rode junto da chave.

## Evidência (2026-12-24, pacotes gerados nesta máquina)
| | Testado | Não testado |
|---|---|---|
| Windows 10 | Instalar, abrir com perfil vazio e desinstalar (os dados ficam); telas novas na janela; suíte Rust; isolamento do visualizador | Windows 11; máquina sem WebView2 |
| Linux | Em contêiner: `.deb` num Ubuntu 24.04 limpo e AppImage no 22.04, abertos em tela virtual; suíte Rust; GreenMail; cofre; isolamento (0 pedidos, controle com 17). PSS de 244 a 248 MB, com desenho por software | Computador real, Wayland, placa de vídeo, outras distribuições |
| Android | Emulador 15 (WebView 124): conta IMAP no GreenMail, certificado fixado e do sistema, sincronizar, ler, responder, anexar, salvar anexo, imagem externa, Voltar, reabrir. Num Galaxy A20s (Android 11), só instalar, abrir e navegar até Adicionar conta. PSS de 153 MB, sem o processo do WebView | Conta no aparelho real, Gmail, bateria, autoteste de isolamento |
