# ADR 0024 — Primeira distribuição: Windows, Linux e prévia para Android

- **Status:** aceita. A pedido do usuário, a distribuição veio antes das Fases 6 (Android) e 7 (empacotamento), que continuam abertas.

## Decisão
| Plataforma | Formato | Observação |
|---|---|---|
| Windows 10/11 x64 | Instalador NSIS por usuário, sem pedir administrador | Baixa o WebView2 se faltar. Sem assinatura digital: o SmartScreen avisa |
| Linux x64 | `.deb` e AppImage | Compilado no Ubuntu 22.04, por causa da glibc |
| Android 7+ (arm64) | APK, **prévia** | Assinado com chave de teste |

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
- **Fora da prévia:** backup, importação, exportação, sincronização com o app fechado e notificações. As três primeiras dependem de escolher pastas, o que o diálogo do Tauri não oferece no Android. Sem backup, a política de retenção não pode ser ligada, o que é o comportamento seguro.

## Consequências
- Trocar a chave de teste do APK por uma definitiva obriga a desinstalar o app, e com isso os dados locais somem. A chave definitiva precisa existir antes de recomendar o Android para uso diário.
- Não há atualização automática.
- No Android, a cópia de um arquivo anexado fica na pasta privada do app e ainda não é apagada depois do envio.
- **Memória acima da meta de 150 MB no Linux e no Android.** Fica para as fases 6 e 7.
- As releases são geradas e publicadas pelo GitHub Actions quando uma tag `v*` é enviada. A chave do APK é criada a cada vez.

## Evidência (2026-12-24, pacotes gerados nesta máquina)
| | Testado | Não testado |
|---|---|---|
| Windows 10 | Instalar, abrir com perfil vazio e desinstalar (os dados ficam); telas novas na janela; suíte Rust; isolamento do visualizador | Windows 11; máquina sem WebView2 |
| Linux | Em contêiner: `.deb` num Ubuntu 24.04 limpo e AppImage no 22.04, abertos em tela virtual; suíte Rust; GreenMail; cofre; isolamento (0 pedidos, controle com 17). PSS de 244 a 248 MB, com desenho por software | Computador real, Wayland, placa de vídeo, outras distribuições |
| Android | Emulador 15 (WebView 124): conta IMAP no GreenMail, certificado fixado e do sistema, sincronizar, ler, responder, anexar, salvar anexo, imagem externa, Voltar, reabrir. Num Galaxy A20s (Android 11), só instalar, abrir e navegar até Adicionar conta. PSS de 153 MB, sem o processo do WebView | Conta no aparelho real, Gmail, bateria, autoteste de isolamento |
