# Backup e restauração

Status: **proposta** — implementação na Fase 4. Regras normativas: spec §10. Backup ≠ sincronização (ver SYNC_PROTOCOL.md).

- Destinos: local e Google Drive (API direta, sem Drive Desktop). Adaptador genérico para OneDrive/S3/WebDAV no futuro.
- Formato padrão: objetos incrementais compactados e **criptografados no cliente** (AEAD de biblioteca auditada; algoritmo a definir em ADR na Fase 4). Opção explícita de `.eml` em claro.
- Manifesto versionado (hashes, tamanhos, IDs de objetos, conta, datas, versão do formato, identificação da chave sem segredo), publicado só após objetos validados.
- Verificação: SHA-256 local + checksum do provedor ou leitura de volta; teste periódico de restauração.
- Restauração em staging, com checagem de versão, hashes, chave e espaço; proteção contra path traversal; perfil anterior preservado até confirmação.
- Remoção do servidor (política de retenção) exige backup **verificado** por padrão.
