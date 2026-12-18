<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import {
    MAIL_CHANGE_EVENTS,
    appInfo,
    errorMessage,
    storageResetLocation,
    storageSetLocation,
    storageStatus,
    vaultStatus,
    type AppInfo,
    type Density,
    type LocationIssue,
    type RecoveryReport,
    type Settings,
    type StorageStatus,
    type Theme,
    type VaultStatus,
  } from '../lib/api';
  import { fileSize } from '../lib/format';
  import Accounts from './Accounts.svelte';

  let {
    settings,
    onsettings,
    recovery,
  }: {
    settings: Settings;
    onsettings: (patch: Partial<Settings>) => void;
    /** Último relatório recebido pelo evento `storage_recovered`. */
    recovery: RecoveryReport | null;
  } = $props();

  const THEMES: [Theme, string][] = [
    ['system', 'Sistema'],
    ['light', 'Claro'],
    ['dark', 'Escuro'],
  ];
  const DENSITIES: [Density, string][] = [
    ['compact', 'Compacta'],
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
    loadInfo();
    // Sincronizar, enviar ou mudar contas altera contagens de .eml e o resumo.
    const un = MAIL_CHANGE_EVENTS.map((ev) =>
      listen(ev, () => {
        void loadStorage();
        loadInfo();
      }),
    );
    return () => un.forEach((p) => p.then((f) => f()));
  });
</script>

<section class="settings" aria-label="Configurações">
  <header class="set-h"><h1>Configurações</h1></header>
  <div class="set-body">
    <section class="set-sec" aria-labelledby="s-aparencia">
      <h2 id="s-aparencia">Aparência</h2>
      <div class="set-row">
        <span id="l-tema">Tema</span>
        <div class="seg2" role="group" aria-labelledby="l-tema">
          {#each THEMES as [v, label] (v)}
            <button aria-pressed={settings.theme === v} onclick={() => onsettings({ theme: v })}>{label}</button>
          {/each}
        </div>
      </div>
      <div class="set-row">
        <span id="l-dens">Densidade</span>
        <div class="seg2" role="group" aria-labelledby="l-dens">
          {#each DENSITIES as [v, label] (v)}
            <button aria-pressed={settings.density === v} onclick={() => onsettings({ density: v })}>{label}</button>
          {/each}
        </div>
      </div>
    </section>

    <section class="set-sec" aria-labelledby="s-contas">
      <h2 id="s-contas">Contas</h2>
      <p class="muted small">
        IMAP, POP3 e SMTP com senha (ou senha de app). Nada é apagado no servidor. As conversas destas contas aparecem
        na Fase 3; por enquanto a lista de conversas continua com dados sintéticos.
      </p>
      <Accounts />
    </section>

    <section class="set-sec" aria-labelledby="s-arm">
      <h2 id="s-arm">Armazenamento</h2>
      {#if storageError}
        <p class="bad" role="alert">{storageError}</p>
      {:else if storage}
        <dl class="kv">
          <dt>Pasta de dados</dt>
          <dd><code class="path">{storage.root}</code></dd>
          <dt>Modo</dt>
          <dd>{MODES[storage.mode]}</dd>
          {#if storage.next_root}
            <dt>Próximo início</dt>
            <dd><code class="path">{storage.next_root}</code></dd>
          {/if}
          <dt>Espaço livre</dt>
          <dd>{storage.free_bytes === null ? 'não informado pelo sistema' : fileSize(storage.free_bytes)}</dd>
          <dt>Banco de dados</dt>
          <dd>{fileSize(storage.database_bytes)}</dd>
          <dt>Mensagens .eml</dt>
          <dd>
            {storage.eml.complete} ({fileSize(storage.eml.bytes)})
            {#if storage.eml.missing}<span class="bad">, {storage.eml.missing} ausente(s)</span>{/if}
            {#if storage.eml.pending_writes}, {storage.eml.pending_writes} gravação(ões) pendente(s){/if}
          </dd>
        </dl>
        {#if storage.issues.length}
          <p class="bad" role="alert">Local inadequado: {storage.issues.map(issueText).join(', ')}.</p>
        {/if}
        <p class="muted">{report ? recoveryText(report) : 'Verificação de integridade em andamento…'}</p>

        {#if canChangePath}
          <div class="set-path">
            <label for="newpath">Usar outra pasta (nova ou vazia, em disco local)</label>
            <div class="set-inline">
              <input id="newpath" bind:value={newPath} maxlength="1024" placeholder="Ex.: D:\MailFlow" spellcheck="false" autocomplete="off" />
              <button class="rb" disabled={!newPath.trim()} onclick={setPath}>Usar esta pasta</button>
              {#if storage.mode === 'custom' || storage.next_root}
                <button class="rb" onclick={resetPath}>Voltar à padrão</button>
              {/if}
            </div>
            <p class="muted small">
              Os dados atuais não são movidos nem apagados. Pastas de rede, mídia removível, OneDrive, Google Drive e
              Dropbox são recusadas porque podem corromper o banco.
            </p>
            {#if pathMsg}<p class={pathMsg.ok ? 'ok' : 'bad'} role="status">{pathMsg.text}</p>{/if}
          </div>
        {/if}
      {:else}
        <p class="muted">Carregando…</p>
      {/if}
    </section>

    <section class="set-sec" aria-labelledby="s-seg">
      <h2 id="s-seg">Segurança e privacidade</h2>
      <p>
        Senhas e tokens ficam só no cofre do sistema operacional, nunca em arquivos, no banco, em logs ou em backups.
        O teste abaixo grava, lê e apaga um valor descartável, sem tocar nas senhas das contas.
      </p>
      <div class="set-inline">
        <button class="rb" disabled={vaultBusy} onclick={testVault}>{vaultBusy ? 'Testando…' : 'Testar cofre do sistema'}</button>
        {#if vault}
          {#if vault.available}
            <span class="ok" role="status">Funcionando: {BACKENDS[vault.backend ?? ''] ?? 'cofre do sistema'}.</span>
          {:else}
            <span class="bad" role="status">{VAULT_ERRORS[vault.error ?? 'platform']}</span>
          {/if}
        {/if}
      </div>
      <p class="muted small">Sem telemetria. Conteúdo de e-mail nunca vai para logs nem para eventos internos.</p>
    </section>

    <section class="set-sec" aria-labelledby="s-sobre">
      <h2 id="s-sobre">Sobre</h2>
      <dl class="kv">
        <dt>Versão</dt>
        <dd>{info?.version ?? '…'}</dd>
        <dt>Esquema do banco</dt>
        <dd>{info?.schema_version ?? '…'}</dd>
        <dt>Dados</dt>
        <dd>{info?.synthetic_data ? 'Sintéticos (nenhuma conta real)' : 'Contas reais conectadas; conversas ainda sintéticas até a Fase 3'}</dd>
        <dt>Licença</dt>
        <dd>GNU GPL v3.0 (software livre, sem garantia)</dd>
      </dl>
    </section>
  </div>
</section>
