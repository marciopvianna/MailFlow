# Backup e restauração

Status: **destino local implementado** (Fase 4, ADR 0017). Google Drive: ainda não. Regras normativas: spec §10. Backup ≠ sincronização (ver SYNC_PROTOCOL.md): apagar uma mensagem no app ou no servidor não mexe nas cópias.

## Formato 1
```text
<pasta escolhida>/MailFlow-backup/<backup-id>/
  LEIA-ME.txt                       como restaurar, com e sem o MailFlow
  backup.json                       marcador em claro: formato, id, data
  packs/<sha256>.tar.zst.age        mensagens; imutáveis; nome = SHA-256 do arquivo
  snapshots/<data>-<id>.sqlite3.zst.age   banco, sem o índice de busca
  snapshots/<data>-<id>.mac               HMAC-SHA256 do manifesto
  snapshots/<data>-<id>.json.zst.age      manifesto, publicado por último
```
- Cifra: [age v1](https://age-encryption.org/v1), destinatário pós-quântico (ML-KEM-768 + X25519). Compactação: zstd nível 3.
- Pacote: `age(zstd(tar))`, até 32 MiB de mensagens (uma maior vai sozinha). Entradas `<sha256 do .eml>.eml`, uma por conteúdo.
- Manifesto (JSON): formato, id, data, versão do app e do esquema, banco (nome, tamanho, SHA-256), pacotes (nome, tamanho, tamanho do tar), mensagens (caminho, SHA-256, tamanho, pacote) e quantas ficaram sem cópia.
- HMAC: chave = HKDF-SHA256 da chave de recuperação, info `mailflow-backup/v1 manifest`; entrada = tamanho do nome (u64 LE) + nome do ponto + bytes cifrados.

## Chave de recuperação
É a identidade `age` (`AGE-SECRET-KEY-PQ-1…`). Fica no cofre do SO e com o usuário; nunca na pasta do backup. O app pede que ela seja salva em arquivo e confirmada: a confirmação abre o último ponto de restauração com a chave informada. **Sem a chave, a cópia não abre.** Não há troca de chave num backup existente: para trocar, começa-se um novo.

## Execução
1. Confere o marcador: sem ele (disco desligado, pasta movida), para com erro e não recomeça em outro lugar.
2. Compara os pacotes do destino com os conhecidos; os que sumiram são refeitos.
3. Copia o banco (SQLite Backup API, conexão própria) e tira dele a lista de mensagens.
4. Envia só o conteúdo que falta. Cada `.eml` é conferido com o hash de quando chegou; arquivo ausente ou alterado é contado, nunca copiado.
5. Cada pacote é lido de volta do destino, aberto com a chave e conferido mensagem a mensagem. Só então conta.
6. Publica banco, HMAC e manifesto, nesta ordem, e relê.
7. Mantém os 10 pontos mais novos e um por mês (12 meses). Pacotes de mensagens nunca são apagados.

Automático: todo dia (padrão), toda semana ou só manual, com o app aberto. Falha espera uma hora para repetir.

## Restauração
Monta um perfil novo em `MailFlow-restaurado-<data>`, ao lado do atual, a partir de uma pasta temporária; só um perfil completo recebe o nome final. O app passa a usá-lo na próxima abertura, se o usuário confirmar; o anterior fica intacto e dá para voltar.
- Caminhos aceitos: só `accounts/<uuid>/messages/AAAA/MM/<uuid>.eml`. Nomes dentro do tar nunca viram caminho. Expansão limitada pelos tamanhos do manifesto autenticado.
- Pacote danificado: as outras mensagens voltam e as perdidas são contadas. Banco ou manifesto danificado: nada é entregue.
- Envios que estavam na fila voltam como "incertos", para não sair duas vezes.
- O índice de busca é refeito na primeira abertura. Em outro computador, as senhas das contas são pedidas de novo.

## Sem o MailFlow
Com `age` 1.3 ou mais novo e `zstd`: `age -d -i chave.txt packs/X.tar.zst.age | zstd -d | tar -x`. O formato é o mesmo, mas este comando ainda não foi testado com a ferramenta externa.

## Limites
- Sem destino Google Drive, sem exportação em `.eml` aberto, sem restaurar só uma conta ou conversa.
- Quem pode gravar na pasta pode apagar as cópias ou os pontos mais novos; o app mostra as datas, mas não impede.
- Remoção no servidor continua inexistente. Quando vier, exigirá backup verificado e chave confirmada (spec §9).
