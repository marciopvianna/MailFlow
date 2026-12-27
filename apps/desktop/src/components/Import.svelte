<script lang="ts">
  import { count, known, marker, number, t } from '../lib/i18n.svelte';
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import {
    accountsList,
    errorMessage,
    exportCancel,
    exportRun,
    folderCreate,
    foldersList,
    importCancel,
    importClear,
    importPick,
    importRun,
    importStatus,
    mailAccounts,
    type Account,
    type ExportScope,
    type Folder,
    type ImportDone,
    type ImportOrigin,
    type ImportRunning,
    type ImportStatus,
    type MailAccountView,
  } from '../lib/api';
  import { folderTree } from '../lib/folders';
  import { importSummary } from '../lib/import';
  import { exportSummary } from '../lib/retention';
  import { fileSize } from '../lib/format';
  import { ANDROID } from '../lib/platform';

  const NEW_FOLDER = t('Importados');

  let status = $state.raw<ImportStatus | null>(null);
  let live = $state.raw<ImportRunning | null>(null);
  let picked = $state<boolean[]>([]);
  let accounts = $state.raw<MailAccountView[]>([]);
  let folders = $state.raw<Folder[]>([]);
  /** '' = arquivo separado, sem conta. */
  let account = $state('');
  let email = $state('');
  /** '' = nenhuma; 'new' = criar "Importados". */
  let folder = $state('new');
  let msg = $state.raw<{ ok: boolean; text: string } | null>(null);
  let busy = $state(false);

  const running = $derived(status?.running ? (live ?? status.running) : null);
  const percent = $derived(running?.total ? Math.min(100, (running.done / running.total) * 100) : 0);
  const groups = $derived(status?.groups ?? []);
  const total = $derived(groups.reduce((n, g, i) => n + (picked[i] ? g.messages : 0), 0));
  const bytes = $derived(groups.reduce((n, g, i) => n + (picked[i] ? g.bytes : 0), 0));
  const local = $derived(folderTree(folders).filter((n) => n.folder.kind === 'local'));
  const messages = (v: number) => count(v, '1 mensagem', '{n} mensagens');

  async function load() {
    const s = await importStatus();
    // Escolha nova: tudo marcado, menos lixeira, spam e rascunhos.
    if (s.groups.length !== groups.length || picked.length !== s.groups.length) picked = s.groups.map((g) => !g.skip);
    status = s;
    live = null;
  }

  async function act(f: () => Promise<unknown>) {
    msg = null;
    busy = true;
    try {
      await f();
    } catch (e) {
      msg = { ok: false, text: errorMessage(e) };
    } finally {
      busy = false;
      await load().catch((e) => (msg = { ok: false, text: errorMessage(e) }));
    }
  }

  /** 'all', 'account:3' ou 'folder:7'. */
  let what = $state('all');
  let owners = $state.raw<Account[]>([]);
  /** [bytes copiados, total]; null = parado. */
  let out = $state.raw<[number, number] | null>(null);

  const exportNow = () =>
    act(async () => {
      const [kind, id] = what.split(':');
      const scope = (id ? { kind, id: Number(id) } : { kind: 'all' }) as ExportScope;
      out = [0, 0];
      try {
        const r = await exportRun(scope);
        if (r) msg = exportSummary(r);
      } finally {
        out = null;
      }
    });

  const pick = (o: ImportOrigin) => act(() => importPick(o));

  const run = () =>
    act(async () => {
      let id: number | null = folder === '' || folder === 'new' ? null : Number(folder);
      if (folder === 'new') {
        id = (await folderCreate(NEW_FOLDER, null)).id;
        folder = String(id);
        folders = await foldersList();
      }
      await importRun(picked.flatMap((p, i) => (p ? [i] : [])), account || null, account ? '' : email.trim(), id);
    });

  async function finished(d: ImportDone) {
    if (d.stage === 'scan') {
      picked = [];
      await load();
      if (d.error === 'cancelled') msg = { ok: true, text: t('Cancelado.') };
      else if (d.error) msg = { ok: false, text: known(d.message ?? '') };
      else if (groups.length === 0) msg = { ok: false, text: t('Nenhum e-mail encontrado aí.') };
      return;
    }
    await load();
    msg = d.report ? importSummary(d.report) : { ok: false, text: d.message ? known(d.message) : t('A importação parou. O que já entrou foi guardado.') };
  }

  onMount(() => {
    void (async () => {
      try {
        [accounts, folders, owners] = await Promise.all([mailAccounts(), foldersList(), accountsList()]);
        account = accounts[0]?.id ?? '';
        const same = folders.find((f) => f.name === NEW_FOLDER && f.parent_id === null && f.kind === 'local');
        if (same) folder = String(same.id);
        await load();
      } catch (e) {
        msg = { ok: false, text: errorMessage(e) };
      }
    })();
    const un = [
      listen<ImportRunning>('import_progress', (e) => (live = e.payload)),
      listen<ImportDone>('import_done', (e) => void finished(e.payload)),
      listen<[number, number]>('export_progress', (e) => { if (out) out = e.payload; }),
    ];
    return () => un.forEach((p) => p.then((f) => f()));
  });
</script>

<header class="sh"><div><h2>{t('Importar e exportar')}</h2><p>{t('Traz e-mails de outros programas ou leva os daqui. A origem não é alterada.')}</p></div></header>

{#if !status}
  <p class="help">{msg?.text ?? t('Carregando…')}</p>
{:else}
  {#if running}
    <p class="big">{Math.floor(percent)}% <small>{running.stage === 'scan' ? t('Procurando e-mails') : t('Importando')}{running.total ? `, ${t('{done} de {total}', { done: fileSize(running.done), total: fileSize(running.total) })}` : '…'}</small></p>
    <div class="use" role="progressbar" aria-valuenow={Math.floor(percent)} aria-valuemin="0" aria-valuemax="100" aria-label={running.stage === 'scan' ? t('Procurando e-mails') : t('Importando')}><i style:width={`${percent}%`}></i></div>
    <div class="acts bk-a"><button class="rb" onclick={() => void importCancel()}>{t('Cancelar')}</button><span class="help">{t('Você pode continuar usando o MailFlow.')}</span></div>
  {/if}

  {#if msg}<p class="note" class:bad={!msg.ok} role="status">{msg.text}</p>{/if}

  {#if !running && groups.length === 0}
    {#if status.thunderbird}
      <div class="rw"><span class="rl">Thunderbird</span><span class="rv">{t('Encontrado neste computador. Feche o Thunderbird antes de importar.')}</span>
        <button class="rb pri" disabled={busy} onclick={() => pick('thunderbird')}>{t('Procurar e-mails')}</button></div>
    {/if}
    <div class="rw"><span class="rl">{t('Arquivos')}</span><span class="rv">{t('Um ou mais .eml ou .mbox, como os do Google Takeout.')}</span>
      <button class="rb" disabled={busy} onclick={() => pick('files')}>{t('Escolher arquivos')}</button></div>
    <div class="rw"><span class="rl">{t('Pasta')}</span><span class="rv">{t('Tudo o que houver nela e nas de dentro: .eml, MBOX, Maildir ou um perfil do Thunderbird.')}{#if ANDROID}<br />{t('Arquivos grandes são mais rápidos no computador.')}{/if}</span>
      <button class="rb" disabled={busy} onclick={() => pick('folder')}>{t('Escolher pasta')}</button></div>
    <div class="rw"><label class="rl" for="ex-w">{t('Exportar')}</label>
      <span class="rv"><select id="ex-w" class="fi" bind:value={what} disabled={busy}>
          <option value="all">{t('Todas as contas')}</option>
          {#each owners as a (a.id)}<option value={`account:${a.id}`}>{a.address || a.name}</option>{/each}
          {#each local as x (x.folder.id)}<option value={`folder:${x.folder.id}`}>{t('Pasta {path}', { path: x.path })}</option>{/each}
        </select><br />{t('Um arquivo .eml por mensagem e uma lista. Sem senha: quem abrir a pasta lê tudo. Spam e Lixeira não vão.')}</span>
      {#if out}<button class="rb" onclick={() => void exportCancel()}>{t('Cancelar')}{out[1] ? ` (${Math.floor((out[0] / out[1]) * 100)}%)` : ''}</button>
      {:else}<button class="rb" disabled={busy} onclick={exportNow}>{t('Escolher pasta')}</button>{/if}</div>
  {:else if !running}
    <fieldset class="im-l">
      <legend class="fl">{t('O que importar')}</legend>
      {#each groups as g, i (i)}
        <label><input type="checkbox" bind:checked={picked[i]} /><span title={marker(g.name)}>{marker(g.name)}</span><small>{number(g.messages)}</small></label>
      {/each}
    </fieldset>
    <div class="im-f">
      <div><label class="fl" for="im-a">{t('Guardar em')}</label>
        <select id="im-a" class="fi" bind:value={account}>
          {#each accounts as a (a.id)}<option value={a.id}>{a.settings.email}</option>{/each}
          <option value="">{t('Arquivo separado, sem conta')}</option>
        </select></div>
      <div><label class="fl" for="im-p">{t('Pasta')}</label>
        <select id="im-p" class="fi" bind:value={folder}>
          {#if !local.some((x) => x.path === NEW_FOLDER)}<option value="new">{t('{NEW_FOLDER} (nova)', { NEW_FOLDER })}</option>{/if}
          {#each local as x (x.folder.id)}<option value={String(x.folder.id)}>{x.path}</option>{/each}
          <option value="">{t('Nenhuma')}</option>
        </select></div>
    </div>
    {#if account}
      <p class="help">{t('O que a conta já tem não entra de novo. Nada é enviado ao servidor.')}</p>
    {:else}
      <div><label class="fl" for="im-e">{t('Seu endereço nesses e-mails (opcional)')}</label>
        <input id="im-e" class="fi" type="email" bind:value={email} maxlength="320" autocomplete="off" spellcheck="false" />
        <p class="help">{t('Serve para mostrar como suas as mensagens que você escreveu.')}</p></div>
    {/if}
    <div class="acts bk-a">
      <button class="rb pri" disabled={busy || total === 0} onclick={run}>{t('Importar {messages}', { messages: messages(total) })}</button>
      <button class="rb" disabled={busy} onclick={() => act(importClear)}>{t('Cancelar')}</button>
      <span class="help">{fileSize(bytes)}</span>
    </div>
  {/if}
{/if}
