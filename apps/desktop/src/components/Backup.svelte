<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import {
    backupCancel,
    backupDriveHelp,
    backupDriveReconnect,
    backupDriveSetup,
    backupForget,
    backupKeyConfirm,
    backupKeySave,
    backupKeyShow,
    backupPickClose,
    backupPickOpen,
    backupPickRun,
    backupPickSearch,
    backupRestoreAdopt,
    backupRestorePoints,
    backupRestorePreview,
    backupRestoreRun,
    backupRestoreUndo,
    backupRun,
    backupSetFrequency,
    backupSetup,
    backupVerify,
    errorMessage,
    type BackupDone,
    type BackupFrequency,
    type BackupRunning,
    type BackupStatus,
    type RestoreFrom,
    type RestorePoint,
    type RestorePreview,
    type SavedAccount,
    type SavedConversation,
  } from '../lib/api';
  import { backupErrorText, pointDate, when } from '../lib/backup';
  import { fileSize } from '../lib/format';
  import { ANDROID, DEVICE } from '../lib/platform';

  let { status, onchange }: { status: BackupStatus | null; onchange: () => Promise<void> } = $props();

  const FREQ: [BackupFrequency, string][] = [
    ['daily', 'Todo dia'],
    ['weekly', 'Toda semana'],
    ['off', 'Só manual'],
  ];
  const DOING: Record<BackupRunning['kind'], string> = {
    backup: 'Copiando',
    verify: 'Conferindo',
    restore: 'Restaurando',
    login: 'Conclua o login no navegador',
    recover: 'Trazendo de volta',
    retention: 'Conferindo cópias',
  };

  let live = $state<BackupRunning | null>(null);
  let msg = $state<{ ok: boolean; text: string } | null>(null);
  let busy = $state(false);
  let shownKey = $state<string | null>(null);
  let typedKey = $state('');
  let confirming = $state(false);
  let leaving = $state(false);
  /** Passos para usar o Google Drive, abertos para começar ou para restaurar. */
  let driveSteps = $state<'setup' | 'restore' | null>(null);
  let moving = $state(false);

  let points = $state<RestorePoint[] | null>(null);
  let chosen = $state(0);
  let restoreKey = $state('');
  let preview = $state<RestorePreview | null>(null);
  /** Contas do ponto aberto, para trazer só uma parte. */
  let saved = $state<SavedAccount[] | null>(null);
  let savedAccount = $state(0);
  let find = $state('');
  let found = $state.raw<SavedConversation[] | null>(null);
  /** Trocar de perfil foi pedido e vale na próxima abertura. */
  let adopted = $state(false);

  const t = $derived(status?.target ?? null);
  const drive = $derived(t?.kind === 'google_drive');
  const running = $derived(status?.running ? (live ?? status.running) : null);
  const percent = $derived(running && running.total ? Math.min(100, (running.done / running.total) * 100) : 0);
  const n = (v: number) => v.toLocaleString('pt-BR');
  const messages = (v: number) => (v === 1 ? '1 mensagem' : `${n(v)} mensagens`);

  async function act(f: () => Promise<unknown>) {
    msg = null;
    busy = true;
    try {
      await f();
    } catch (e) {
      msg = { ok: false, text: errorMessage(e) };
    } finally {
      busy = false;
      await onchange();
    }
  }

  function finished(d: BackupDone) {
    live = null;
    if (d.kind === 'retention') return void onchange();
    if (d.error) {
      msg = d.error === 'cancelled' ? { ok: true, text: 'Cancelado. O que já foi copiado será aproveitado.' } : { ok: false, text: d.message ?? backupErrorText(d.error, drive) };
      if (d.error === 'cancelled' && d.kind !== 'backup') msg = { ok: true, text: 'Cancelado.' };
    } else if (d.kind === 'backup') {
      msg = { ok: true, text: d.added ? `Pronto: ${messages(d.added)} a mais na cópia, todas conferidas.` : 'Pronto: nada novo para copiar.' };
    } else if (d.kind === 'verify') {
      msg = d.problems
        ? { ok: false, text: `${messages(d.problems)} não abriram na cópia. Faça um backup agora para refazê-las.` }
        : { ok: true, text: `Tudo certo: ${messages(d.messages)} abertas e conferidas.` };
    } else if (d.kind === 'recover') {
      points = null;
      saved = null;
      const had = d.messages - d.added;
      const extra = `${had ? ` ${messages(had)} você já tinha.` : ''}${d.problems ? ` ${messages(d.problems)} não estavam legíveis na cópia.` : ''}`;
      msg = { ok: !d.problems, text: `${d.added ? `${messages(d.added)} de volta.` : 'Nada faltava aqui.'}${extra}` };
    } else {
      points = null;
      preview = null;
      msg = d.problems
        ? { ok: false, text: `${messages(d.messages)} voltaram, mas ${messages(d.problems)} não estavam legíveis na cópia.` }
        : { ok: true, text: `${messages(d.messages)} restauradas e conferidas.` };
    }
    void onchange();
  }

  onMount(() => {
    const un = [
      listen<BackupRunning>('backup_progress', (e) => {
        live = e.payload;
        if (!status?.running) void onchange();
      }),
      listen<BackupDone>('backup_done', (e) => finished(e.payload)),
    ];
    return () => un.forEach((p) => p.then((f) => f()));
  });

  const setup = () =>
    act(async () => {
      if (await backupSetup()) moving = false;
    });
  const enterDrive = () =>
    act(async () => {
      try {
        if (driveSteps === 'restore') {
          if (await loadPoints('drive')) driveSteps = null;
        } else if (await backupDriveSetup()) {
          driveSteps = null;
          moving = false;
        }
      } finally {
        live = null;
      }
    });
  const reconnect = () =>
    act(async () => {
      try {
        await backupDriveReconnect();
      } finally {
        if (live?.kind === 'login') live = null;
      }
    });
  const showKey = () =>
    act(async () => {
      shownKey = shownKey ? null : await backupKeyShow();
    });
  const saveKey = () =>
    act(async () => {
      if (await backupKeySave()) {
        confirming = true;
        msg = { ok: true, text: 'Chave salva. Agora confirme, colando a chave do arquivo.' };
      }
    });
  const confirmKey = () =>
    act(async () => {
      await backupKeyConfirm(typedKey);
      typedKey = '';
      confirming = false;
      shownKey = null;
      msg = { ok: true, text: 'Chave confirmada: ela abriu o seu backup.' };
    });

  async function loadPoints(from: RestoreFrom): Promise<boolean> {
    const p = await backupRestorePoints(from);
    if (!p) return false;
    points = p;
    chosen = 0;
    preview = null;
    restoreKey = '';
    return true;
  }
  const openPoints = (from: RestoreFrom) => act(() => loadPoints(from));
  const look = () =>
    act(async () => {
      const p = points![chosen]!;
      preview = await backupRestorePreview(p.backup, p.snapshot, restoreKey.trim() || null);
      restoreKey = '';
    });
  const openSaved = () =>
    act(async () => {
      const p = points![chosen]!;
      saved = await backupPickOpen(p.backup, p.snapshot, restoreKey.trim() || null);
      restoreKey = '';
      savedAccount = saved[0]?.id ?? 0;
      find = '';
      found = null;
    });
  const searchSaved = () =>
    act(async () => {
      found = await backupPickSearch(savedAccount, find);
    });
  const takeBack = (conversation: number | null) => act(() => backupPickRun(savedAccount, conversation));
  function closePoints() {
    points = null;
    preview = null;
    if (saved) void backupPickClose();
    saved = null;
  }
  const restore = () =>
    act(async () => {
      const p = points![chosen]!;
      await backupRestoreRun(p.backup, p.snapshot);
    });
</script>

{#snippet restoreBox()}
  {#if points && saved}
    <form class="re" onsubmit={(e) => { e.preventDefault(); void searchSaved(); }}>
      <p>De {pointDate(points[chosen]!.snapshot)}. Só volta o que falta aqui; nada é apagado nem enviado ao servidor.</p>
      {#if saved.length === 0}
        <p class="help">Este ponto não tem mensagens.</p>
      {:else}
        <label class="fl" for="sa">Conta</label>
        <select id="sa" class="fi" bind:value={savedAccount} onchange={() => (found = null)} disabled={busy}>
          {#each saved as a (a.id)}<option value={a.id}>{a.address || a.name} ({messages(a.messages)})</option>{/each}
        </select>
        <div class="acts"><button type="button" class="rb pri" disabled={busy} onclick={() => takeBack(null)}>Trazer a conta inteira</button></div>
        <label class="fl" for="sf">Ou uma conversa, por assunto ou pessoa</label>
        <input id="sf" class="fi" bind:value={find} maxlength="80" autocomplete="off" spellcheck="false" />
        {#if found}
          {#each found as c (c.id)}
            <div class="rw"><span class="rv" title={c.participants}><b>{c.title}</b><br />{c.participants}, {when(c.last_at)}, {messages(c.messages)}</span>
              <button type="button" class="tb" disabled={busy} aria-label="Trazer {c.title}" onclick={() => takeBack(c.id)}>Trazer</button></div>
          {:else}<p class="help">Nenhuma conversa encontrada.</p>{/each}
          {#if found.length === 50}<p class="help">Mostrando as 50 mais recentes. Escreva mais para achar as outras.</p>{/if}
        {/if}
      {/if}
      <div class="acts">
        {#if saved.length}<button type="submit" class="rb" disabled={busy}>Procurar</button>{/if}
        <button type="button" class="rb" onclick={closePoints}>Cancelar</button>
      </div>
    </form>
  {:else if points}
    <form class="re" onsubmit={(e) => { e.preventDefault(); void (!status?.can_restore ? openSaved() : preview ? restore() : look()); }}>
      <label class="fl" for="rp">Voltar para como estava em</label>
      <select id="rp" class="fi" bind:value={chosen} onchange={() => (preview = null)} disabled={busy}>
        {#each points as p, i (p.backup + p.snapshot)}<option value={i}>{pointDate(p.snapshot)}</option>{/each}
      </select>
      {#if !points[chosen]!.has_key && !preview}
        <label class="fl" for="rk">Chave de recuperação</label>
        <input id="rk" class="fi code" bind:value={restoreKey} placeholder="AGE-SECRET-KEY-…" autocomplete="off" spellcheck="false" maxlength="4096" />
      {/if}
      {#if preview}
        <p class="help">
          {messages(preview.messages)}, {fileSize(preview.bytes)}{preview.free_bytes === null ? '' : ` (livres: ${fileSize(preview.free_bytes)})`}. Vai para uma pasta nova,
          <b>{preview.target}</b>. Os e-mails de agora continuam onde estão.
        </p>
        {#if preview.problems}<p class="help">{messages(preview.problems)} já não tinham cópia nesse dia.</p>{/if}
      {/if}
      <div class="acts">
        {#if status?.can_restore}<button type="submit" class="rb pri" disabled={busy || (!preview && !points[chosen]!.has_key && !restoreKey.trim())}>{preview ? 'Restaurar' : 'Restaurar tudo'}</button>{/if}
        {#if !preview}<button type="button" class="rb" disabled={busy || (!points[chosen]!.has_key && !restoreKey.trim())} onclick={openSaved}>Só uma conta ou conversa</button>{/if}
        <button type="button" class="rb" onclick={closePoints}>Cancelar</button>
      </div>
    </form>
  {/if}
{/snippet}

{#snippet driveBox()}
  {#if driveSteps}
    <div class="re">
      <p>O MailFlow entra no Google com uma credencial sua, gratuita. Ele só enxerga os arquivos que ele mesmo cria no Drive, e tudo sobe criptografado.</p>
      {#if driveSteps === 'setup'}
        <ol class="help">
          <li>Entre com a conta que vai guardar o backup, escolha <b>App para computador</b> (Desktop app) e baixe o JSON. <button class="tb" onclick={() => act(() => backupDriveHelp('credential'))}>Criar credencial</button></li>
          <li>No mesmo projeto, ative a API do Google Drive. <button class="tb" onclick={() => act(() => backupDriveHelp('api'))}>Ativar API</button></li>
        </ol>
        <p class="help">Guarde o JSON junto com a chave de recuperação: o Google não deixa baixá-lo de novo, e você vai precisar dele em outro computador.</p>
      {:else}
        <p class="help">Use o mesmo JSON e a mesma conta do backup. {ANDROID ? '' : 'Sem o JSON, baixe a pasta do backup pelo site do Drive e restaure dessa pasta.'}</p>
      {/if}
      <div class="acts">
        <button class="rb pri" disabled={busy || !!running} onclick={enterDrive}>Escolher o JSON e entrar</button>
        <button class="rb" disabled={busy} onclick={() => (driveSteps = null)}>Cancelar</button>
      </div>
    </div>
  {/if}
{/snippet}

<header class="sh">
  <div><h2>Backup</h2><p>Uma cópia criptografada dos seus e-mails, guardada em outro lugar.</p></div>
  {#if t && !running}<button class="rb" class:pri={!!t.last_error || !t.last_ok_at} disabled={busy} onclick={() => act(backupRun)}>Fazer backup agora</button>{/if}
</header>

{#if !status}
  <p class="help">Carregando…</p>
{:else}
  {#if running}
    {#if running.kind === 'login'}
    <p class="big">Entrando no Google <small>{DOING.login}</small></p>
    <div class="acts bk-a"><button class="rb" onclick={() => void backupCancel()}>Cancelar</button><span class="help">Esta espera termina sozinha em cinco minutos.</span></div>
    {:else}
    <p class="big">{Math.floor(percent)}% <small>{DOING[running.kind]}{running.total ? `, ${fileSize(running.done)} de ${fileSize(running.total)}` : '…'}</small></p>
    <div class="use" role="progressbar" aria-valuenow={Math.floor(percent)} aria-valuemin="0" aria-valuemax="100" aria-label={DOING[running.kind]}><i style:width={`${percent}%`}></i></div>
    <div class="acts bk-a"><button class="rb" onclick={() => void backupCancel()}>Cancelar</button><span class="help">Você pode continuar usando o MailFlow.</span></div>
    {/if}
  {/if}

  {#if msg}<p class="note" class:bad={!msg.ok} role="status">{msg.text}</p>{/if}

  {#if status.restored && !running}
    <div class="attn"><p>
      {#if adopted}<b>Feche e abra o MailFlow</b> para usar os e-mails restaurados. Os de agora continuam guardados.
      {:else}<b>A restauração está pronta.</b> Quer usar os e-mails restaurados a partir da próxima abertura?{/if}</p>
      {#if !adopted}<button class="rb" disabled={busy} onclick={() => act(async () => { await backupRestoreAdopt(); adopted = true; })}>Usar os restaurados</button>{/if}
    </div>
  {/if}

  {#if !t}
    {#if !running}
      <p>Se este {DEVICE} quebrar ou for perdido, é da cópia que tudo volta: mensagens, pastas, rascunhos e contas.</p>
      {#if !ANDROID}<p class="help">Prefira um disco externo, uma pasta de rede ou o Google Drive. No mesmo disco, a cópia se perde junto com ele.</p>{/if}
      <div class="acts bk-a">
        {#if !ANDROID}<button class="rb pri" disabled={busy} onclick={setup}>Escolher pasta e começar</button>{/if}
        <button class="rb" class:pri={ANDROID} disabled={busy} aria-expanded={driveSteps === 'setup'} onclick={() => (driveSteps = 'setup')}>Usar o Google Drive</button>
      </div>
      <div class="rw"><span class="rl">Restaurar</span><span class="rv">Já tem um backup? Traga os e-mails de volta.</span>
        <span>{#if !ANDROID}<button class="tb" disabled={busy} onclick={() => openPoints('folder')}>De uma pasta</button>{/if}<button class="tb" disabled={busy} onclick={() => (driveSteps = 'restore')}>Do Google Drive</button></span></div>
      {@render driveBox()}
      {@render restoreBox()}
    {/if}
  {:else}
    {#if !running}
      <p class="big">{t.last_ok_at ? when(t.last_ok_at) : 'Ainda sem cópia'} <small>{t.last_ok_at ? 'foi o último backup' : 'o primeiro backup não terminou'}</small></p>
    {/if}

    {#if drive && !status.reachable && !running}
      <div class="attn"><p><b>Entre no Google de novo.</b> O acesso ao Drive expirou ou foi retirado, e os backups estão parados.</p><button class="rb" disabled={busy} onclick={reconnect}>Entrar</button></div>
    {:else if t.last_error && !running}
      <div class="attn"><p><b>O último backup não foi feito.</b> {backupErrorText(t.last_error, drive)}</p></div>
    {/if}
    {#if t.last_problems}<p class="bad">{messages(t.last_problems)} não entraram na cópia: o arquivo sumiu ou foi alterado fora do MailFlow.</p>{/if}

    {#if !t.key_confirmed_at && status.has_key}
      <div class="attn"><p><b>Guarde a chave de recuperação.</b> Em outro computador, só ela abre a cópia. Nem o MailFlow consegue sem ela.</p>
        <button class="rb" disabled={busy} onclick={saveKey}>Salvar em arquivo</button>
        <button class="tb" disabled={busy} aria-expanded={confirming} onclick={() => (confirming = !confirming)}>Já guardei</button></div>
    {/if}
    {#if !status.has_key && status.reachable}
      <div class="attn"><p><b>Falta a chave neste {DEVICE}.</b> Cole a chave de recuperação para continuar os backups.</p></div>
    {/if}
    {#if confirming || (!status.has_key && status.reachable)}
      <form class="bk-k" onsubmit={(e) => { e.preventDefault(); void confirmKey(); }}>
        <label class="fl" for="ck">Cole aqui a chave que você guardou</label>
        <input id="ck" class="fi code" bind:value={typedKey} placeholder="AGE-SECRET-KEY-…" autocomplete="off" spellcheck="false" maxlength="4096" />
        <div class="acts"><button type="submit" class="rb pri" disabled={busy || !!running || !typedKey.trim()}>Confirmar chave</button></div>
      </form>
    {/if}

    {#if drive}
    <div class="rw"><span class="rl">Google Drive</span><span class="rv" title={t.path}>{t.path || 'Conta conectada'}<br />Na pasta MailFlow-backup-{t.id.slice(0, 8)}</span>
      <button class="tb" disabled={busy || !!running} aria-expanded={moving} onclick={() => { moving = !moving; driveSteps = null; }}>Trocar</button></div>
    {:else}
    <div class="rw"><span class="rl">Pasta</span><span class="rv" title={t.path}>{t.path.replace(/[\\/][0-9a-f-]{36}$/, '')}{#if !status.reachable}<br /><b class="bad">Não está acessível agora.</b>{:else if status.same_disk}<br />Fica no mesmo disco dos e-mails: não protege se ele quebrar.{/if}</span>
      <button class="tb" disabled={busy || !!running} aria-expanded={moving} onclick={() => { moving = !moving; driveSteps = null; }}>Trocar</button></div>
    {/if}
    {#if moving && !running}
      <div class="re"><p class="help">Começa um backup novo, com outra chave. As cópias daqui continuam onde estão.</p>
        <div class="acts">{#if !ANDROID}<button class="rb" disabled={busy} onclick={setup}>Outra pasta</button>{/if}<button class="rb" disabled={busy} onclick={() => (driveSteps = 'setup')}>{drive ? 'Outra conta do Google Drive' : 'Google Drive'}</button></div></div>
    {/if}
    {#if !running}{@render driveBox()}{/if}
    <div class="rw"><span class="rl" id="bk-f">Frequência</span>
      <div class="seg2 bk-s" role="group" aria-labelledby="bk-f">
        {#each FREQ as [v, label] (v)}<button aria-pressed={t.frequency === v} disabled={busy} onclick={() => act(() => backupSetFrequency(v))}>{label}</button>{/each}
      </div></div>
    <div class="rw"><span class="rl">Conferência</span><span class="rv">{t.last_verified_at ? `${when(t.last_verified_at)}, cópia inteira aberta e conferida` : 'Cada lote é conferido ao copiar. A cópia inteira ainda não foi.'}</span>
      <button class="tb" disabled={busy || !!running || !t.last_ok_at} onclick={() => act(backupVerify)}>Conferir tudo</button></div>
    {#if status.has_key}
      <div class="rw"><span class="rl">Chave</span><span class="rv">{t.key_confirmed_at ? 'Você confirmou que a tem guardada.' : `Só neste ${DEVICE}, por enquanto.`}</span>
        <button class="tb" disabled={busy} aria-expanded={!!shownKey} onclick={showKey}>{shownKey ? 'Esconder' : 'Mostrar'}</button></div>
      {#if shownKey}
        <div class="re"><textarea class="fi code" rows="3" readonly aria-label="Chave de recuperação" onfocus={(e) => e.currentTarget.select()}>{shownKey}</textarea>
          <p class="help">Quem tiver esta chave e as cópias lê todos os seus e-mails.</p>
          <div class="acts"><button class="rb" disabled={busy} onclick={saveKey}>Salvar em arquivo</button></div></div>
      {/if}
    {/if}
    <div class="rw"><span class="rl">Restaurar</span><span class="rv">Volta os e-mails para um dia anterior, sem apagar os de agora.</span>
      <span><button class="tb" disabled={busy || !!running || !status.reachable} onclick={() => openPoints('current')}>Escolher dia</button>{#if !ANDROID}<button class="tb" disabled={busy || !!running} onclick={() => openPoints('folder')}>Outra pasta</button>{/if}<button class="tb" disabled={busy || !!running} onclick={() => (driveSteps = 'restore')}>Outro Drive</button></span></div>
    {#if !running}{@render restoreBox()}{/if}
    <div class="rw"><span class="rl">Parar</span><span class="rv">{leaving ? (drive ? 'Parar os backups nesta conta? As cópias ficam no Drive, e o acesso sai daqui.' : 'Parar os backups nesta pasta? As cópias ficam lá.') : 'Deixa de copiar. As cópias já feitas não são apagadas.'}</span>
      {#if leaving}<span><button class="tb danger" disabled={busy} onclick={() => act(async () => { await backupForget(); leaving = false; })}>Parar</button><button class="tb" onclick={() => (leaving = false)}>Voltar</button></span>
      {:else}<button class="tb" disabled={busy || !!running} onclick={() => (leaving = true)}>Parar de usar</button>{/if}</div>
  {/if}

  {#if status.previous}
    <div class="rw"><span class="rl">Perfil anterior</span><span class="rv">Estes e-mails vieram de uma restauração. Os de antes estão em {status.previous}</span>
      <button class="tb" disabled={busy || !!running} onclick={() => act(async () => { await backupRestoreUndo(); msg = { ok: true, text: 'Na próxima abertura o MailFlow volta aos e-mails de antes da restauração.' }; })}>Voltar a ele</button></div>
  {/if}
{/if}
