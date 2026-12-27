<a href="../../adr/0030-folders-on-android.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0030-folders-on-android.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0030: Pastas no Android

Status: aceito em 2026-12-27. O usuário pediu o item 6.6 do backlog.

## Contexto
Importar, exportar e fazer backup em pasta não existiam no celular (ADR 0024). O Android não dá ao app o caminho das pastas do usuário. Ele dá um endereço `content://`, e cada pasta pertence a um provedor: a memória do celular, um cartão ou outro app.

## Acesso às pastas
| Opção | Avaliação |
|---|---|
| Permissão para todos os arquivos (`MANAGE_EXTERNAL_STORAGE`) | dá caminhos de verdade, mas o app veria tudo no celular |
| Só a pasta do próprio app na memória compartilhada | sem permissão, mas o Android a apaga ao desinstalar o app: não serve como backup |
| **O usuário escolhe a pasta na tela do próprio Android** (`ACTION_OPEN_DOCUMENT_TREE`) | escolhida: o app só vê o que foi escolhido |

O diálogo do Tauri não tem escolha de pasta no Android. Um arquivo Kotlin pequeno (`Folders.kt`) abre a tela do sistema e faz as operações nos documentos. As regras ficam no Rust (`documents.rs`) e são testadas em qualquer sistema com um provedor que se comporta como o do Android.

## Decisão
- **Backup:** a pasta é mais um `Destination` (ADR 0017), com o mesmo formato do computador. Um backup feito num cartão abre no computador, e o contrário também. O acesso continua depois de fechar o app e é devolvido quando a pasta deixa de ser usada.
- **Publicar um arquivo:** o Android não troca um arquivo por outro ao renomear e pode mudar o nome pedido. Cada arquivo é gravado com nome temporário, renomeado e tem o nome final conferido. Arquivos do backup nunca repetem nome, então nada bom é apagado para abrir espaço.
- **Mesmo disco:** só um cartão de memória ou pendrive conta como outro disco. Na dúvida, o app trata a pasta como se fosse do celular, e a remoção automática do servidor (ADR 0022) continua bloqueada.
- **Chave de recuperação:** guardá-la junto do backup é recusado, como no computador.
- **Exportar:** uma pasta nova com os `.eml` originais e a lista, como no computador. Uma mensagem só vai para o lugar escolhido no diálogo do sistema.
- **Importar:** o que pode ser e-mail é copiado para a pasta privada do app antes da busca, porque a importação lê cada arquivo mais de uma vez. O app confere o espaço livre antes e apaga a cópia no fim, quando o usuário desiste e quando o app abre.

## Consequências
- Importar no celular precisa, por um tempo, de cerca do dobro do tamanho dos arquivos. Arquivos grandes são melhores de importar no computador.
- O Android não deixa escolher a raiz da memória nem a própria pasta Download; uma pasta dentro delas serve.
- Desinstalar o app ou tirar o acesso dele nas configurações do Android para os backups até o usuário escolher a pasta de novo. As cópias ficam onde estão.
- A sincronização entre dispositivos por pasta em comum (ADR 0026) continua só no computador. No celular, ela usa o Google Drive.
- Restaurar o perfil inteiro continua só no computador. No celular, volta uma conta ou uma conversa.

## Evidências e limites
Testado no emulador do Android 15, com dados fictícios e a versão de release:
- Importação de uma pasta com `.eml`, MBOX e Maildir (309 mensagens; uma foto no meio foi ignorada) e de um arquivo escolhido.
- Exportação das 309 mensagens em cerca de 12 segundos. O SHA-256 de cada arquivo confere com a lista.
- Backup num cartão de memória, conferência completa depois de fechar e abrir o app, aviso com o cartão retirado e retomada quando ele voltou.
- App zerado, e as 309 mensagens de volta com a chave de recuperação. O mesmo backup restaurado no Windows, sem faltar nenhuma.

A recusa da chave junto do backup só foi testada em testes automatizados: o diálogo de salvar do emulador não ofereceu o cartão.

**Não testado:** celular de verdade, cartão ou pendrive de verdade, arquivos grandes e pastas de outros apps, como o Nextcloud.
