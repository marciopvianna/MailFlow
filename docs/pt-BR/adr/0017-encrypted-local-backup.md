<a href="../../adr/0017-encrypted-local-backup.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0017-encrypted-local-backup.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0017: Backup local criptografado e restauração

- **Status:** aceito
- **Data:** 2026-12-19
- **Fase:** 4

## Contexto
A spec §10 pede backup incremental, compactado, criptografado no cliente, com manifesto publicado por último, verificação, chave do próprio usuário e restauração em área separada. O projeto proíbe inventar criptografia e prioriza não perder e-mails.

## Alternativas
- **Formato próprio com XChaCha20-Poly1305 e Argon2:** menos dependências, mas seríamos nós a desenhar contêiner, nonces e derivação. Descartado.
- **ZIP com AES:** abre em qualquer lugar, porém expõe nomes e tamanhos e não autentica o conjunto. Descartado.
- **restic/rustic embutido:** maduro, mas é outro repositório com índice, travas e muito código para o que precisamos. Descartado.
- **`age` + zstd + tar:** formato aberto, com ferramentas independentes. Escolhido.
- **Senha escolhida pelo usuário:** mais fácil de lembrar, mas a cópia fica tão forte quanto a senha, e a pasta pode parar em lugar público. Escolhida uma chave aleatória, guardada em arquivo.
- **Banco inteiro por ponto ou exportar metadados:** o banco inteiro devolve tudo (pastas, fixadas, rascunhos, estado de sincronização) sem um segundo formato para manter. Escolhido, sem o índice de busca, que é refeito.

## Decisão
- Crate `mailflow-backup`, com o contrato `Destination` (gravar, abrir, listar, remover) e a pasta local como primeira implementação. Formato em docs/BACKUP_RESTORE.md.
- Chave `age` pós-quântica: a cópia pode ficar anos guardada, e o próprio `age` recomenda esse tipo para chaves novas.
- O formato `age` não diz quem escreveu o arquivo. O manifesto leva um HMAC com chave derivada da chave de recuperação e contém o hash de tudo que aponta.
- Cada pacote é lido de volta e aberto antes de contar.
- A restauração nunca toca no perfil em uso. A troca usa o ponteiro de pasta de dados que já existia (ADR 0006).

## Consequências
- Perder a chave é perder a cópia. O app insiste até a confirmação.
- Dependências novas: `age`, `zstd` (C, embutido), `tar`, `hkdf`, `hmac`. O `age` em Rust ainda é versão 0.x, e seus autores o chamam de beta; não encontramos auditoria publicada do crate inteiro. O risco é contido pela conferência de cada pacote e por ser um formato aberto, que a ferramenta de referência em Go deve abrir (não testado).
- Cada ponto guarda uma cópia do banco. A limpeza mantém 10 pontos e um por mês.
- Um espaço extra de até um pacote é usado em `<perfil>/backups/tmp` durante a execução, além da cópia do banco.

## Evidência
Medido em 2026-12-19, Windows 10, com uma cópia do banco e os `.eml` de um perfil real (14.602 mensagens, 3,9 GB), destino em outra unidade (NTFS, interna), pelo motor em release e sem a interface:

| Etapa | Tempo | Resultado |
|---|---:|---|
| Primeira cópia | 138,3 s | 2.016 MB gravados, 0 problemas |
| Segunda cópia, sem mensagem nova | 1,6 s | 11,8 MB gravados |
| Conferência completa | 7,4 s | 125 pacotes, 0 danificados |
| Restauração | 41,0 s | 14.602 de 14.602 iguais byte a byte ao original |

Pico de memória privada do processo: 31 MB (amostras a cada 3 s).

Testes automáticos em `crates/mailflow-backup/tests/backup.rs`: ida e volta, cópia incremental, nada legível na pasta, chave errada, arquivo alterado, pacote danificado, destino desconectado, interrupção em cada gravação, cancelar e continuar, fila de envio.

Não testado: abrir a cópia com a ferramenta `age` externa; unidade USB ou de rede; Linux.
