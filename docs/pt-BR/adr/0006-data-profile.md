<a href="../../adr/0006-data-profile.md"><img src="../../images/flag-us.svg" width="24" height="16" alt=""> English</a> &nbsp;·&nbsp; <a href="0006-data-profile.md"><img src="../../images/flag-br.svg" width="24" height="16" alt=""> <b>Português</b></a>

# ADR 0006 — Perfil de dados: local, modo portátil e bloqueio de instância

- **Status:** aceita (Fase 1, 2026-12-18; decisão reversível tomada pelo agente, ver §Hipóteses)

## Contexto
A spec (§7.1) exige pasta de dados configurável, modo portátil, bloqueio de instância e recusa de SQLite ativo em pasta de rede, mídia removível ou pasta sincronizada. ADR 0003 já tirou o repositório do Google Drive; o mesmo risco vale para os dados do usuário.

## Alternativas
1. Caminho fixo por usuário: simples, não atende portátil nem escolha do usuário.
2. **Ordem de resolução com ponteiro** (escolhida): `MAILFLOW_DATA_DIR` → arquivo `portable` ao lado do executável (`<exe>/data`) → ponteiro `data-location.txt` na pasta padrão → pasta padrão.
3. Configuração no registro do Windows: não portátil e específica de SO.

Bloqueio de instância: `File::try_lock` da biblioteca padrão (Rust ≥ 1.89, `LockFileEx` no Windows e `flock` no Unix), sem dependência nova. Alternativa descartada: plugin single-instance do Tauri (não protege contra dois executáveis diferentes no mesmo perfil, e não serve ao core sem Tauri).

Detecção de local inseguro: tipo de unidade (`GetDriveTypeW`: rede, removível), caminho UNC, rótulo do volume (`GetVolumeInformationW`: o Google Drive para desktop aparece como disco **fixo** FAT32 com rótulo "Google Drive" nesta máquina), variáveis `OneDrive*` e nomes conhecidos de pasta (OneDrive, Google Drive, Meu Drive, Dropbox, iCloud Drive, Nextcloud, pCloud, MEGA).

## Decisão
- Pasta padrão `%LOCALAPPDATA%\MailFlow-dev` (Windows) ou `$XDG_DATA_HOME/mailflow-dev` / `~/.local/share/mailflow-dev` enquanto só há dados sintéticos. Na Fase 2, com contas reais, passa a `MailFlow`/`mailflow`.
- Estrutura criada ao abrir: `database/`, `accounts/`, `cache/{attachments,thumbnails,avatars}/`, `backups/`, `config/`, `logs/`.
- Local inseguro ou perfil já aberto: aviso nativo (`MessageBoxW`) e encerramento, antes de abrir o banco.
- Escolha de pasta pela interface: aceita só pasta **nova ou vazia**, absoluta, sem `..`, gravável e segura; vale no próximo início. **Não há migração de dados nesta fase**: os dados antigos ficam onde estão. Migração segura (pausar, copiar, verificar, trocar, manter origem) fica para quando houver dados reais (Fase 2/7).

## Hipóteses
- Lista de nomes sincronizados cobre os provedores comuns; outros (ex.: Box, Sync.com) não são detectados. Falso negativo possível; falso positivo raro (nome de pasta exato).
- Linux: tipo de volume e espaço livre **não** verificados nesta fase (só nomes de pasta). Sem teste em Linux nesta máquina.

## Consequências
- Os scripts de benchmark continuam usando `MAILFLOW_DATA_DIR` (modo "variável de ambiente"; a UI não permite trocar a pasta nesse modo).
- O banco sintético antigo `MailFlow-dev\mailflow-synthetic.sqlite3` da Fase 0 não é mais usado; pode ser apagado à mão.

## Evidência
`crates/mailflow-storage/src/profile.rs` (testes: resolução das 4 fontes, pasta escolhida vazia/absoluta/segura, detecção de sincronizada/rede/removível/UNC, segundo bloqueio recusado). Teste manual em release: segunda instância mostra "o perfil já está aberto em outra instância do MailFlow" e a primeira continua aberta.
