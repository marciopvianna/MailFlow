<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import {
    MAIL_CHANGE_EVENTS,
    appInfo,
    backgroundGet,
    backgroundSet,
    backupStatus,
    syncStatus,
    errorMessage,
    storageResetLocation,
    storageSetLocation,
    storageStatus,
    updateCheck,
    updatePage,
    vaultStatus,
    type AppInfo,
    type BackgroundState,
    type BackupStatus,
    type SyncStatus,
    type Density,
    type LocationIssue,
    type Palette,
    type RecoveryReport,
    type Settings,
    type StorageStatus,
    type Theme,
    type VaultStatus,
  } from '../lib/api';
  import { fileSize, initials, tint } from '../lib/format';
  import { when } from '../lib/backup';
  import Accounts from './Accounts.svelte';
  import { ANDROID, DEVICE } from '../lib/platform';
  import Backup from './Backup.svelte';
  import Devices from './Devices.svelte';
  import Import from './Import.svelte';
  import Icon, { type IconName } from '../lib/Icon.svelte';

  let {
    settings,
    onsettings,
    recovery,
    accounts,
    attention,
    open = $bindable(false),
  }: {
    settings: Settings;
    onsettings: (patch: Partial<Settings>) => void;
    /** Último relatório recebido pelo evento `storage_recovered`. */
    recovery: RecoveryReport | null;
    /** Contas conectadas e se alguma precisa do usuário. */
    accounts: number;
    attention: boolean;
    /** Só no Android: uma seção está aberta por cima da lista. */
    open?: boolean;
  } = $props();

  const THEMES: [Theme, string][] = [
    ['system', 'Igual ao sistema'],
    ['light', 'Claro'],
    ['dark', 'Escuro'],
  ];
  const PALETTES: [Palette, string][] = [
    ['cobalt', 'Cobalto e limão'],
    ['graphite', 'Grafite e gelo'],
    ['pine', 'Pinho e latão'],
  ];
  const DENSITIES: [Density, string][] = [
    ['compact', 'Compacto'],
    ['normal', 'Normal'],
    ['comfortable', 'Confortável'],
  ];
  const MODES: Record<StorageStatus['mode'], string> = {
    standard: 'Pasta padrão do usuário',
    portable: 'Modo portátil (ao lado do executável)',
    custom: 'Pasta escolhida',
    environment: 'Definida por variável de ambiente (testes)',
  };
  const BACKENDS: Record<string, string> = {
    windows_credential_manager: 'Gerenciador de Credenciais do Windows',
    secret_service: 'Secret Service (Linux)',
    android_keystore: 'Keystore (Android)',
    memory: 'Memória (teste)',
  };
  const VAULT_ERRORS: Record<string, string> = {
    unavailable: 'O cofre do sistema não está disponível.',
    locked: 'O cofre do sistema está bloqueado. Desbloqueie a sessão e tente de novo.',
    platform: 'O cofre do sistema recusou a operação.',
    invalid: 'Operação inválida no cofre.',
  };

  let info = $state<AppInfo | null>(null);
  let storage = $state<StorageStatus | null>(null);
  let storageError = $state<string | null>(null);
  let vault = $state<VaultStatus | null>(null);
  let vaultBusy = $state(false);
  let newPath = $state('');
  let pathMsg = $state<{ ok: boolean; text: string } | null>(null);

  const report = $derived(recovery ?? storage?.last_recovery ?? null);
  const canChangePath = $derived(storage?.mode === 'standard' || storage?.mode === 'custom');

  let backup = $state<BackupStatus | null>(null);
  const backupAttention = $derived(!!backup?.target && (!!backup.target.last_error || !backup.target.key_confirmed_at || !backup.has_key));
  const backupState = $derived(
    !backup ? 'Cópia criptografada' : backup.running ? 'Em andamento' : !backup.target ? 'Ainda não configurado' : backupAttention ? 'Precisa de você' : backup.target.last_ok_at ? `Último: ${when(backup.target.last_ok_at).toLowerCase()}` : 'Ainda sem cópia',
  );

  let sync = $state<SyncStatus | null>(null);
  const syncState = $derived(
    !sync?.state ? 'Só este dispositivo' : sync.state.last_error ? 'Precisa de você' : sync.running ? 'Em andamento' : `${sync.devices.filter((d) => !d.revoked).length} na sincronização`,
  );

  let update = $state<{ busy: boolean; version: string | null; text: string; bad?: boolean }>({ busy: false, version: null, text: '' });
  async function lookForUpdate() {
    update = { ...update, busy: true };
    try {
      const v = await updateCheck();
      update = { busy: false, version: v, text: v ? '' : 'Você já tem a versão mais nova.' };
    } catch (e) {
      update = { busy: false, version: null, text: errorMessage(e), bad: true };
    }
  }

  let background = $state<BackgroundState | null>(null);
  let backgroundError = $state('');
  async function loadBackground() {
    if (!ANDROID) return;
    try {
      background = await backgroundGet();
    } catch (e) {
      backgroundError = errorMessage(e);
    }
  }
  async function setBackground(on: boolean) {
    backgroundError = '';
    try {
      await backgroundSet(on);
    } catch (e) {
      backgroundError = errorMessage(e);
    }
    await loadBackground();
  }

  type Section = 'accounts' | 'notices' | 'look' | 'storage' | 'backup' | 'devices' | 'import' | 'privacy' | 'about';
  let section = $state<Section>('accounts');
  let body = $state<HTMLDivElement>();
  let changing = $state(false);

  const used = $derived(storage ? storage.eml.bytes + storage.database_bytes : 0);
  type MenuEntry = [Section, IconName, string, string];
  const menu = $derived((<MenuEntry[]>[
    ['accounts', 'mail', 'Contas', accounts === 0 ? 'Nenhuma conta conectada' : attention ? 'Uma conta precisa de você' : accounts === 1 ? '1 conta, tudo em dia' : `${accounts} contas, tudo em dia`],
    ['notices', 'bell', 'Avisos', background?.enabled ? 'A cada 15 minutos, mais ou menos' : 'Desligados'],
    ['look', 'theme', 'Aparência', `${PALETTES.find(([v]) => v === settings.palette)![1]}, ${THEMES.find(([v]) => v === settings.theme)![1].toLowerCase()}`],
    ['storage', 'disk', 'Armazenamento', storage ? `${fileSize(used)} neste ${DEVICE}` : 'Pasta de dados'],
    ['backup', 'shield', 'Backup', backupState],
    ['devices', 'sync', 'Dispositivos', syncState],
    ['import', 'save', 'Importar e exportar', 'EML, MBOX e Thunderbird'],
    ['privacy', 'lock', 'Privacidade', 'Senhas no cofre do sistema'],
    ['about', 'info', 'Sobre', info ? `Versão ${info.version}` : 'MailFlow'],
    // Importar e exportar dependem de escolher pastas do sistema, o que no Android ainda não existe aqui.
  ]).filter(([s]) => s !== (ANDROID ? 'import' : 'notices')));

  function go(s: Section) {
    section = s;
    adding = false;
    if (body) body.scrollTop = 0;
    if (ANDROID) {
      open = true;
      void tick().then(() => title?.focus());
    }
  }

  // No Android, a lista e a seção são duas telas: o foco segue a que aparece.
  let title = $state<HTMLHeadingElement>();
  let list = $state<HTMLElement>();
  let adding = $state(false);
  export function close() {
    if (section === 'accounts' && adding) {
      adding = false;
      return;
    }
    open = false;
    void tick().then(() => list?.querySelector<HTMLElement>(`[data-section="${section}"]`)?.focus());
  }
  const GROUPS: [string, Section[]][] = [
    ['E-mail', ['accounts', 'notices']],
    ['Suas mensagens', ['backup', 'devices', 'storage']],
    ['Aplicativo', ['look', 'privacy', 'about']],
  ];
  const needsYou = (s: Section) =>
    (s === 'accounts' && (attention || (ANDROID && accounts === 0))) || (s === 'backup' && backupAttention) || (s === 'devices' && !!sync?.state?.last_error);

  /** Partes da barra, em % do que está em uso mais o livre. */
  const share = (n: number) => `${storage ? (n / Math.max(1, used + (storage.free_bytes ?? 0))) * 100 : 0}%`;
  const SAMPLE = [
    ['Bianca Lopes', 'Te mando as fotos até sexta', '14:20'],
    ['Projeto Norte', 'Aprovado, pode seguir', '11:05'],
    ['Rui Campos', 'Obrigado pela visita!', 'Ontem'],
  ];

  function issueText(i: LocationIssue): string {
    if (i.kind === 'network') return 'unidade de rede';
    if (i.kind === 'removable') return 'mídia removível';
    return `pasta sincronizada (${i.provider})`;
  }

  function recoveryText(r: RecoveryReport): string {
    const parts: string[] = [];
    if (r.completed) parts.push(`${r.completed} gravação(ões) concluída(s)`);
    if (r.discarded) parts.push(`${r.discarded} gravação(ões) incompleta(s) descartada(s)`);
    if (r.stray_temps) parts.push(`${r.stray_temps} temporário(s) removido(s)`);
    if (r.adopted) parts.push(`${r.adopted} arquivo(s) reindexado(s)`);
    if (r.duplicates_removed) parts.push(`${r.duplicates_removed} cópia(s) idêntica(s) removida(s)`);
    if (r.missing) parts.push(`${r.missing} arquivo(s) ausente(s)`);
    if (r.restored) parts.push(`${r.restored} arquivo(s) de volta`);
    if (r.hash_mismatch) parts.push(`${r.hash_mismatch} arquivo(s) alterado(s) fora do app (mantidos)`);
    const scope = r.full_scan ? 'Verificação completa (o último encerramento não foi limpo)' : 'Verificação rápida';
    return parts.length ? `${scope}: ${parts.join('; ')}.` : `${scope}: nada a corrigir.`;
  }

  async function loadStorage() {
    try {
      storage = await storageStatus();
      storageError = null;
    } catch (e) {
      storageError = errorMessage(e);
    }
  }

  async function loadBackup() {
    try {
      backup = await backupStatus();
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function loadSync() {
    try {
      sync = await syncStatus();
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function testVault() {
    vaultBusy = true;
    try {
      vault = await vaultStatus();
    } catch (e) {
      vault = { backend: null, available: false, error: 'platform' };
      console.error(errorMessage(e));
    } finally {
      vaultBusy = false;
    }
  }

  async function setPath() {
    pathMsg = null;
    try {
      storage = await storageSetLocation(newPath);
      pathMsg = { ok: true, text: 'Pasta salva. Ela passa a valer na próxima vez que o MailFlow abrir.' };
      newPath = '';
      changing = false;
    } catch (e) {
      pathMsg = { ok: false, text: errorMessage(e) };
    }
  }

  async function resetPath() {
    pathMsg = null;
    try {
      storage = await storageResetLocation();
      pathMsg = { ok: true, text: 'No próximo início o MailFlow volta à pasta padrão.' };
    } catch (e) {
      pathMsg = { ok: false, text: errorMessage(e) };
    }
  }

  // Atualiza os números quando chega um novo relatório de recuperação.
  $effect(() => {
    if (recovery) void loadStorage();
  });

  function loadInfo() {
    void appInfo().then((i) => (info = i)).catch(() => {});
  }

  onMount(() => {
    void loadStorage();
    void loadBackup();
    void loadSync();
    void loadBackground();
    loadInfo();
    // Sincronizar, enviar ou mudar contas altera contagens de .eml e o resumo.
    const un = MAIL_CHANGE_EVENTS.map((ev) =>
      listen(ev, () => {
        void loadStorage();
        loadInfo();
      }),
    );
    un.push(listen('backup_done', () => void loadBackup()));
    for (const ev of ['sync_started', 'sync_done', 'mail_accounts_changed']) un.push(listen(ev, () => void loadSync()));
    return () => un.forEach((p) => p.then((f) => f()));
  });
</script>

<!-- A permissão de avisos é respondida numa janela do Android, fora daqui. -->
<svelte:window onfocus={() => void loadBackground()} />

{#snippet thumb(v: Theme, palette: Palette)}
  <!-- Miniatura com os tokens reais do tema e das cores indicados. -->
  <svg viewBox="0 0 200 96" aria-hidden="true">
    {#each v === 'system' ? ['light', 'dark'] : [v] as t (t)}
      <g data-t={t} data-palette={palette} class:half={v === 'system' && t === 'dark'}>
        <rect class="p" width="200" height="96" /><rect class="s" width="38" height="96" /><rect class="l" x="8" y="12" width="22" height="7" rx="3" />
        <rect class="p" x="8" y="28" width="30" height="10" />
        <rect class="i" x="48" y="14" width="42" height="5" rx="2" /><rect class="q" x="48" y="24" width="30" height="4" rx="2" />
        <rect class="i" x="48" y="42" width="42" height="5" rx="2" /><rect class="q" x="48" y="52" width="34" height="4" rx="2" />
        <rect class="q" x="108" y="16" width="52" height="18" rx="6" /><rect class="m" x="136" y="46" width="54" height="18" rx="6" />
      </g>
    {/each}
  </svg>
{/snippet}

{#snippet entry([v, icon, name, state]: MenuEntry)}
  <button data-section={v} aria-current={!ANDROID && section === v ? 'true' : undefined} onclick={() => go(v)}>
    <Icon name={icon} size={ANDROID ? 24 : 20} /><span><b>{name}</b><small>{state}</small></span>
    {#if needsYou(v)}<i class="dot" role="img" aria-label="Precisa de atenção"></i>{/if}
    {#if ANDROID}<Icon name="right" size={20} />{/if}
  </button>
{/snippet}

<section class="settings" aria-label="Configurações">
  <nav class="sm" aria-label="Seções das configurações" bind:this={list}>
    <h1>Configurações</h1>
    {#if ANDROID}
      {#each GROUPS as [group, items] (group)}
        <h2>{group}</h2>
        <div class="smg">
          {#each items.map((s) => menu.find(([v]) => v === s)!) as item (item[0])}{@render entry(item)}{/each}
        </div>
      {/each}
    {:else}
      {#each menu as item (item[0])}{@render entry(item)}{/each}
    {/if}
  </nav>

  <div class="sr"><div class="dragbar" data-drag></div>
  {#if ANDROID}<header class="sbar"><h1 bind:this={title} tabindex="-1">{section === 'accounts' && adding ? 'Adicionar conta' : menu.find(([v]) => v === section)?.[2]}</h1></header>{/if}
  <div class="sb" bind:this={body}><div class="sc">
    {#if section === 'accounts'}
      <Accounts bind:adding />
    {:else if section === 'notices'}
      <header class="sh"><div><h2>Avisos</h2><p>Receba mensagens também com o MailFlow fechado.</p></div>
        {#if background}<button class="rb" class:pri={!background.enabled} onclick={() => void setBackground(!background?.enabled)}>{background.enabled ? 'Desligar' : 'Ligar avisos'}</button>{/if}</header>
      {#if backgroundError}<p class="bad" role="alert">{backgroundError}</p>{/if}
      {#if background?.enabled && !background.allowed}
        <div class="attn"><p><b>O Android está bloqueando os avisos.</b> As mensagens continuam chegando. Para ver os avisos, libere as notificações do MailFlow nas configurações do celular.</p></div>
      {/if}
      <div class="rw"><span class="rl">Quando</span><span class="rv">Mais ou menos a cada 15 minutos. O Android decide a hora e pode demorar mais para poupar bateria.</span></div>
      <div class="rw"><span class="rl">O que aparece</span><span class="rv">A quantidade e quem mandou, nunca o assunto. Com a tela bloqueada, só a quantidade.</span></div>
      <div class="rw"><span class="rl">Envio</span><span class="rv">O que você mandou sai com o MailFlow aberto.</span></div>
    {:else if section === 'look'}
      <header class="sh"><div><h2>Aparência</h2><p>As mudanças valem na hora.</p></div></header>
      <h3 id="l-tema">Tema</h3>
      <div class="tiles" role="group" aria-labelledby="l-tema">
        {#each THEMES as [v, label] (v)}
          <button class="tile" aria-pressed={settings.theme === v} onclick={() => onsettings({ theme: v })}>{@render thumb(v, settings.palette)}{label}</button>
        {/each}
      </div>
      <h3 id="l-cores">Cores</h3>
      <div class="tiles" role="group" aria-labelledby="l-cores">
        {#each PALETTES as [v, label] (v)}
          <button class="tile" aria-pressed={settings.palette === v} onclick={() => onsettings({ palette: v })}>{@render thumb(settings.theme, v)}{label}</button>
        {/each}
      </div>
      <div class="hr"><h3 id="l-dens">Espaço na lista</h3>
        <div class="seg2" role="group" aria-labelledby="l-dens">
          {#each DENSITIES as [v, label] (v)}
            <button aria-pressed={settings.density === v} onclick={() => onsettings({ density: v })}>{label}</button>
          {/each}
        </div></div>
      <div class="demo" data-d={settings.density} role="img" aria-label="Exemplo da lista de conversas">
        {#each SAMPLE as [who, text, at], i (who)}
          {@const [bg, fg] = tint(i + 1)}
          <div class="cv"><span class="av" style:background={bg} style:color={fg}>{initials(who)}</span><b>{who}</b><time>{at}</time><span class="pv">{text}</span></div>
        {/each}
      </div>
    {:else if section === 'storage'}
      <header class="sh"><div><h2>Armazenamento</h2><p>Suas mensagens ficam neste {DEVICE}.</p></div></header>
      {#if storageError}
        <p class="bad" role="alert">{storageError}</p>
      {:else if storage}
        <p class="big">{fileSize(used)} <small>em uso{storage.free_bytes === null ? '' : `, ${fileSize(storage.free_bytes)} livres no disco`}</small></p>
        {#if storage.free_bytes !== null}
          <div class="use" aria-hidden="true"><i style:width={share(storage.eml.bytes)}></i><i class="x" style:width={share(storage.database_bytes)}></i></div>
        {/if}
        <div class="leg">
          <div><span><i></i>{storage.eml.complete.toLocaleString('pt-BR')} mensagens</span><b>{fileSize(storage.eml.bytes)}</b></div>
          <div><span><i class="x"></i>Índice e busca</span><b>{fileSize(storage.database_bytes)}</b></div>
        </div>
        {#if storage.issues.length}<p class="bad" role="alert">Local inadequado: {storage.issues.map(issueText).join(', ')}.</p>{/if}
        {#if storage.eml.missing}<p class="bad" role="alert">{storage.eml.missing} arquivos de mensagem não foram encontrados na pasta.</p>{/if}
        <div class="rw"><span class="rl">Pasta</span><span class="rv">{storage.root}</span>
          {#if canChangePath && !ANDROID}<button class="tb" aria-expanded={changing} onclick={() => (changing = !changing)}>{changing ? 'Fechar' : 'Trocar'}</button>{/if}</div>
        {#if changing}
          <form class="re" onsubmit={(e) => { e.preventDefault(); void setPath(); }}>
            <label class="fl" for="newpath">Nova pasta</label>
            <input id="newpath" class="fi" bind:value={newPath} maxlength="1024" placeholder="Ex.: D:\MailFlow" spellcheck="false" autocomplete="off" />
            <p class="help">
              Escolha uma pasta vazia neste computador. Os dados atuais ficam onde estão, e a mudança vale ao reabrir o MailFlow.
              Pastas de rede, mídia removível, OneDrive, Google Drive e Dropbox não são aceitas.
            </p>
            <div class="acts"><button type="submit" class="rb pri" disabled={!newPath.trim()}>Usar esta pasta</button>
              {#if storage.mode === 'custom' || storage.next_root}<button type="button" class="rb" onclick={resetPath}>Voltar à padrão</button>{/if}</div>
          </form>
        {/if}
        {#if pathMsg}<p class="note" class:bad={!pathMsg.ok} role="status">{pathMsg.text}</p>{/if}
        {#if storage.next_root}<div class="rw"><span class="rl">Próximo início</span><span class="rv">{storage.next_root}</span></div>{/if}
        <div class="rw"><span class="rl">Tipo</span><span class="rv">{MODES[storage.mode]}</span></div>
        <div class="rw"><span class="rl">Integridade</span>
          <span class="rv">{report ? recoveryText(report) : 'Verificando…'}{storage.eml.pending_writes ? ` ${storage.eml.pending_writes} gravações em andamento.` : ''}</span></div>
      {:else}
        <p class="help">Carregando…</p>
      {/if}
    {:else if section === 'backup'}
      <Backup status={backup} onchange={loadBackup} />
    {:else if section === 'devices'}
      <Devices status={sync} onchange={loadSync} />
    {:else if section === 'import'}
      <Import />
    {:else if section === 'privacy'}
      <header class="sh"><div><h2>Privacidade</h2><p>O que o MailFlow guarda e o que ele nunca faz.</p></div></header>
      <div class="rw"><span class="rl">Senhas</span>
        <span class="rv" class:bad={vault && !vault.available} role="status">
          {#if !vault}Só no cofre do sistema, nunca em arquivos, logs ou backups.
          {:else if vault.available}Funcionando: {BACKENDS[vault.backend ?? ''] ?? 'cofre do sistema'}.
          {:else}{VAULT_ERRORS[vault.error ?? 'platform']}{/if}
        </span>
        <button class="tb" disabled={vaultBusy} title="Grava, lê e apaga um valor descartável, sem tocar nas senhas das contas" onclick={testVault}>{vaultBusy ? 'Testando…' : 'Testar cofre'}</button></div>
      <div class="rw"><span class="rl">Imagens externas</span><span class="rv">Bloqueadas até você permitir na mensagem ou para o remetente.</span></div>
      <div class="rw"><span class="rl">Convites</span><span class="rv">A resposta só é enviada quando você clica.</span></div>
      <div class="rw"><span class="rl">Uso do app</span><span class="rv">Nenhum dado é coletado. A busca por versão nova vem desligada. Conteúdo de e-mail nunca vai para logs.</span></div>
    {:else}
      <header class="sh"><div><h2>Sobre</h2><p>Cliente de e-mail livre, feito para conversas.</p></div></header>
      <div class="rw"><span class="rl">Versão</span><span class="rv">{info?.version ?? '…'}</span></div>
      <div class="rw"><span class="rl">Versão nova</span>
        <span class="rv" class:bad={update.bad} role="status">{update.busy ? 'Procurando…' : update.version ? `A versão ${update.version} está no GitHub.` : update.text || 'O MailFlow avisa, mas não baixa nem instala nada sozinho.'}</span>
        {#if update.version}<button class="tb" onclick={() => void updatePage().catch((e) => (update = { busy: false, version: null, text: errorMessage(e), bad: true }))}>Ver no GitHub</button>
        {:else}<button class="tb" disabled={update.busy} onclick={lookForUpdate}>Procurar agora</button>{/if}</div>
      <label class="ck" style:margin-bottom="16px"><input type="checkbox" checked={settings.check_updates} onchange={(e) => onsettings({ check_updates: e.currentTarget.checked })} /> <span>Procurar uma vez por dia. A consulta vai ao GitHub, sem dados seus além do endereço de internet.</span></label>
      <div class="rw"><span class="rl">Banco de dados</span><span class="rv">Esquema {info?.schema_version ?? '…'}{info?.synthetic_data ? ', dados sintéticos' : ''}</span></div>
      <div class="rw"><span class="rl">Licença</span><span class="rv">GNU GPL v3.0, software livre e sem garantia</span></div>
    {/if}
  </div></div></div>
</section>
