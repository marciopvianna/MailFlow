<script lang="ts">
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

  const NEW_FOLDER = 'Importados';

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
  const n = (v: number) => v.toLocaleString('pt-BR');
  const messages = (v: number) => (v === 1 ? '1 mensagem' : `${n(v)} mensagens`);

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
      if (d.error) msg = { ok: true, text: 'Cancelado.' };
      else if (groups.length === 0) msg = { ok: false, text: 'Nenhum e-mail encontrado aí.' };
      return;
    }
    await load();
    msg = d.report ? importSummary(d.report) : { ok: false, text: d.message ?? 'A importação parou. O que já entrou foi guardado.' };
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

<header class="sh"><div><h2>Importar e exportar</h2><p>Traz e-mails de outros programas ou leva os daqui. A origem não é alterada.</p></div></header>

{#if !status}
  <p class="help">{msg?.text ?? 'Carregando…'}</p>
{:else}
  {#if running}
    <p class="big">{Math.floor(percent)}% <small>{running.stage === 'scan' ? 'Procurando e-mails' : 'Importando'}{running.total ? `, ${fileSize(running.done)} de ${fileSize(running.total)}` : '…'}</small></p>
    <div class="use" role="progressbar" aria-valuenow={Math.floor(percent)} aria-valuemin="0" aria-valuemax="100" aria-label={running.stage === 'scan' ? 'Procurando e-mails' : 'Importando'}><i style:width={`${percent}%`}></i></div>
    <div class="acts bk-a"><button class="rb" onclick={() => void importCancel()}>Cancelar</button><span class="help">Você pode continuar usando o MailFlow.</span></div>
  {/if}

  {#if msg}<p class="note" class:bad={!msg.ok} role="status">{msg.text}</p>{/if}

  {#if !running && groups.length === 0}
    {#if status.thunderbird}
      <div class="rw"><span class="rl">Thunderbird</span><span class="rv">Encontrado neste computador. Feche o Thunderbird antes de importar.</span>
        <button class="rb pri" disabled={busy} onclick={() => pick('thunderbird')}>Procurar e-mails</button></div>
    {/if}
    <div class="rw"><span class="rl">Arquivos</span><span class="rv">Um ou mais .eml ou .mbox, como os do Google Takeout.</span>
      <button class="rb" disabled={busy} onclick={() => pick('files')}>Escolher arquivos</button></div>
    <div class="rw"><span class="rl">Pasta</span><span class="rv">Tudo o que houver nela e nas de dentro: .eml, MBOX, Maildir ou um perfil do Thunderbird.</span>
      <button class="rb" disabled={busy} onclick={() => pick('folder')}>Escolher pasta</button></div>
    <div class="rw"><label class="rl" for="ex-w">Exportar</label>
      <span class="rv"><select id="ex-w" class="fi" bind:value={what} disabled={busy}>
          <option value="all">Todas as contas</option>
          {#each owners as a (a.id)}<option value={`account:${a.id}`}>{a.address || a.name}</option>{/each}
          {#each local as x (x.folder.id)}<option value={`folder:${x.folder.id}`}>Pasta {x.path}</option>{/each}
        </select><br />Um arquivo .eml por mensagem e uma lista. Sem senha: quem abrir a pasta lê tudo. Spam e Lixeira não vão.</span>
      {#if out}<button class="rb" onclick={() => void exportCancel()}>Cancelar{out[1] ? ` (${Math.floor((out[0] / out[1]) * 100)}%)` : ''}</button>
      {:else}<button class="rb" disabled={busy} onclick={exportNow}>Escolher pasta</button>{/if}</div>
  {:else if !running}
    <fieldset class="im-l">
      <legend class="fl">O que importar</legend>
      {#each groups as g, i (i)}
        <label><input type="checkbox" bind:checked={picked[i]} /><span title={g.name}>{g.name}</span><small>{n(g.messages)}</small></label>
      {/each}
    </fieldset>
    <div class="im-f">
      <div><label class="fl" for="im-a">Guardar em</label>
        <select id="im-a" class="fi" bind:value={account}>
          {#each accounts as a (a.id)}<option value={a.id}>{a.settings.email}</option>{/each}
          <option value="">Arquivo separado, sem conta</option>
        </select></div>
      <div><label class="fl" for="im-p">Pasta</label>
        <select id="im-p" class="fi" bind:value={folder}>
          {#if !local.some((x) => x.path === NEW_FOLDER)}<option value="new">{NEW_FOLDER} (nova)</option>{/if}
          {#each local as x (x.folder.id)}<option value={String(x.folder.id)}>{x.path}</option>{/each}
          <option value="">Nenhuma</option>
        </select></div>
    </div>
    {#if account}
      <p class="help">O que a conta já tem não entra de novo. Nada é enviado ao servidor.</p>
    {:else}
      <div><label class="fl" for="im-e">Seu endereço nesses e-mails (opcional)</label>
        <input id="im-e" class="fi" type="email" bind:value={email} maxlength="320" autocomplete="off" spellcheck="false" />
        <p class="help">Serve para mostrar como suas as mensagens que você escreveu.</p></div>
    {/if}
    <div class="acts bk-a">
      <button class="rb pri" disabled={busy || total === 0} onclick={run}>Importar {messages(total)}</button>
      <button class="rb" disabled={busy} onclick={() => act(importClear)}>Cancelar</button>
      <span class="help">{fileSize(bytes)}</span>
    </div>
  {/if}
{/if}
