<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import {
    backupCancel,
    backupDriveHelp,
    errorMessage,
    syncCancel,
    syncClearConflicts,
    syncCreate,
    syncForget,
    syncJoin,
    syncKeyShow,
    syncReceiveHere,
    syncReconnect,
    syncRevoke,
    syncRun,
    syncSetContent,
    type SyncDone,
    type SyncPlace,
    type SyncStatus,
  } from '../lib/api';
  import { when } from '../lib/backup';
  import { ANDROID, DEVICE } from '../lib/platform';
  import { platformName, syncErrorText } from '../lib/sync';

  let { status, onchange }: { status: SyncStatus | null; onchange: () => Promise<void> } = $props();

  let msg = $state<{ ok: boolean; text: string } | null>(null);
  let busy = $state(false);
  let shownKey = $state<string | null>(null);
  let copied = $state(false);
  let leaving = $state(false);
  let removing = $state<string | null>(null);
  /** Começar uma nova ou entrar numa que já existe. */
  let mode = $state<'create' | 'join' | null>(null);
  let place = $state<SyncPlace>(ANDROID ? 'drive' : 'folder');
  let typed = $state('');
  let content = $state(true);

  const s = $derived(status?.state ?? null);
  const nameOf = (id: string | null) => status?.devices.find((d) => d.id === id)?.name ?? 'outro dispositivo';
  const mails = (v: number) => (v === 1 ? '1 mensagem' : `${v.toLocaleString('pt-BR')} mensagens`);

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

  onMount(() => {
    const un = listen<SyncDone>('sync_done', ({ payload: d }) => {
      if (d.error || !(d.messages_in || d.messages_out)) return;
      const parts = [d.messages_in && `${mails(d.messages_in)} recebidas`, d.messages_out && `${mails(d.messages_out)} enviadas aos outros`];
      msg = { ok: true, text: `${parts.filter(Boolean).join(', ')}.` };
    });
    return () => void un.then((f) => f());
  });

  const enter = () =>
    act(async () => {
      const done = mode === 'join' ? await syncJoin(place, typed, content) : await syncCreate(place, content);
      if (!done) return;
      const created = mode === 'create';
      typed = '';
      mode = null;
      if (created) shownKey = await syncKeyShow();
    });
  const showKey = () =>
    act(async () => {
      copied = false;
      shownKey = shownKey ? null : await syncKeyShow();
    });
  async function copyKey() {
    try {
      await navigator.clipboard.writeText(shownKey ?? '');
      copied = true;
    } catch {
      msg = { ok: false, text: 'Não foi possível copiar. Selecione o texto e copie.' };
    }
  }
</script>

<header class="sh">
  <div><h2>Dispositivos</h2><p>As mesmas pastas, marcas e rascunhos em todos os seus aparelhos.</p></div>
  {#if s && !status?.running}<button class="rb" class:pri={!!s.last_error} disabled={busy || s.last_error === 'revoked'} onclick={() => act(syncRun)}>Sincronizar agora</button>{/if}
  {#if status?.running}<button class="rb" onclick={() => void syncCancel()}>Interromper</button>{/if}
</header>

{#if !status}
  <p class="help">Carregando…</p>
{:else}
  {#if msg}<p class="note" class:bad={!msg.ok} role="status">{msg.text}</p>{/if}

  {#if !s}
    <p>Pastas, conversas fixadas, em acompanhamento e arquivadas, e rascunhos passam a ser os mesmos em todo lugar. O que sai deste {DEVICE} vai criptografado.</p>
    <p class="help">Isto não é backup: o que você muda ou apaga em um aparelho muda nos outros. As senhas das contas não são copiadas; conecte cada conta em cada aparelho.</p>
    <div class="acts bk-a">
      <button class="rb pri" disabled={busy} aria-expanded={mode === 'create'} onclick={() => (mode = 'create')}>Começar aqui</button>
      <button class="rb" disabled={busy} aria-expanded={mode === 'join'} onclick={() => (mode = 'join')}>Entrar com uma chave</button>
    </div>
    {#if mode}
      <form class="re" onsubmit={(e) => { e.preventDefault(); void enter(); }}>
        {#if !ANDROID}
          <span class="fl" id="dv-p">{mode === 'create' ? 'Por onde os aparelhos vão se falar' : 'Onde a sincronização está'}</span>
          <div class="seg2 bk-s" role="group" aria-labelledby="dv-p">
            <button type="button" aria-pressed={place === 'folder'} onclick={() => (place = 'folder')}>Uma pasta em comum</button>
            <button type="button" aria-pressed={place === 'drive'} onclick={() => (place = 'drive')}>Google Drive</button>
          </div>
        {/if}
        {#if place === 'folder'}
          <p class="help">Uma pasta de rede, ou uma que outro programa já mantém igual nos dois computadores (OneDrive, Syncthing). Os e-mails em si continuam fora dela.</p>
        {:else if status.drive_ready}
          <p class="help">Usa o mesmo acesso ao Google Drive do seu backup, em outra pasta.</p>
        {:else}
          <p class="help">
            {mode === 'create' ? 'O MailFlow entra no Google com uma credencial sua, gratuita, do tipo App para computador.' : 'Use o mesmo JSON e a mesma conta do Google do outro aparelho: a credencial de outro projeto não enxerga os arquivos.'}
            {#if mode === 'create'}<button type="button" class="tb" onclick={() => act(() => backupDriveHelp('credential'))}>Criar credencial</button><button type="button" class="tb" onclick={() => act(() => backupDriveHelp('api'))}>Ativar API</button>{/if}
          </p>
        {/if}
        {#if mode === 'join'}
          <label class="fl" for="dv-k">Chave da sincronização</label>
          <input id="dv-k" class="fi code" bind:value={typed} placeholder="AGE-SECRET-KEY-…" autocomplete="off" spellcheck="false" maxlength="4096" />
          <p class="help">No outro aparelho: Configurações, Dispositivos, Chave.</p>
        {/if}
        <label class="ck"><input type="checkbox" bind:checked={content} /> Levar também as mensagens de contas POP3 e importadas deste {DEVICE}</label>
        <div class="acts">
          <button type="submit" class="rb pri" disabled={busy || (mode === 'join' && !typed.trim())}>{place === 'folder' ? 'Escolher a pasta' : status.drive_ready ? 'Continuar' : 'Escolher o JSON e entrar'}</button>
          <button type="button" class="rb" onclick={() => { if (busy) void backupCancel(); else mode = null; }}>Cancelar</button>
        </div>
      </form>
    {/if}
  {:else}
    <p class="big">{status.running ? 'Sincronizando…' : s.last_ok_at ? when(s.last_ok_at) : 'Ainda não terminou'} <small>{status.running ? '' : s.last_ok_at ? 'foi a última vez' : 'a primeira sincronização'}</small></p>

    {#if s.last_error === 'sign_in' && !status.running}
      <div class="attn"><p><b>Entre no Google de novo.</b> O acesso ao Drive expirou ou foi retirado.</p><button class="rb" disabled={busy} onclick={() => act(syncReconnect)}>Entrar</button></div>
    {:else if s.last_error && !status.running}
      <div class="attn"><p><b>A sincronização parou.</b> {syncErrorText(s.last_error)}</p></div>
    {/if}
    {#if s.conflicts}
      <div class="attn"><p><b>{s.conflicts === 1 ? 'Um rascunho foi editado' : `${s.conflicts} rascunhos foram editados`} em dois aparelhos.</b> As duas versões estão nos rascunhos.</p><button class="rb" disabled={busy} onclick={() => act(syncClearConflicts)}>Entendi</button></div>
    {/if}
    {#if status.waiting}<p class="help">{mails(status.waiting)} esperam por uma conta que ainda não foi conectada aqui. Conecte a mesma conta em Contas.</p>{/if}

    <h3>Aparelhos</h3>
    {#each status.devices as d (d.id)}
      <div class="rw"><span class="rl">{d.name}</span>
        <span class="rv">
          {#if removing === d.id}Retirar este aparelho? Ele para de sincronizar na próxima vez que se conectar. O que já está guardado nele continua lá.
          {:else}{platformName(d.platform)}{d.this ? ', este aparelho' : d.revoked ? ', retirado' : d.last_seen ? `, novidades em ${when(d.last_seen).toLowerCase()}` : ''}{/if}
        </span>
        {#if removing === d.id}<span><button class="tb danger" disabled={busy} onclick={() => act(async () => { await syncRevoke(d.id); removing = null; })}>Retirar</button><button class="tb" onclick={() => (removing = null)}>Voltar</button></span>
        {:else if !d.this && !d.revoked}<button class="tb" disabled={busy} aria-label="Retirar {d.name}" onclick={() => (removing = d.id)}>Retirar</button>{/if}
      </div>
    {/each}

    {#if status.receivers.length}
      <h3>Quem recebe cada conta POP3</h3>
      <p class="help">Só um aparelho busca no servidor; os outros recebem dele. Assim nada chega em dobro nem some.</p>
      {#each status.receivers as r (r.account_id)}
        <div class="rw"><span class="rl" title={r.email}>{r.email}</span><span class="rv">{r.device_id === s.device_id ? 'Este aparelho' : r.device_id ? nameOf(r.device_id) : 'A definir na primeira sincronização'}</span>
          {#if r.device_id !== s.device_id}<button class="tb" disabled={busy || !s.joined} aria-label="Receber {r.email} aqui" onclick={() => act(() => syncReceiveHere(r.account_id))}>Receber aqui</button>{/if}</div>
      {/each}
    {/if}

    <h3>Ajustes</h3>
    <div class="rw"><span class="rl">{s.kind === 'google_drive' ? 'Google Drive' : 'Pasta'}</span><span class="rv" title={s.path}>{s.kind === 'google_drive' ? s.path : s.path.replace(/[\\/][0-9a-f-]{36}$/, '')}{#if s.kind === 'google_drive'}<br />Na pasta MailFlow-sync-{s.sync_id.slice(0, 8)}{/if}</span></div>
    <div class="rw"><span class="rl">Mensagens</span><span class="rv">{s.content ? 'As de contas POP3 e importadas vão para os outros aparelhos.' : 'As de contas POP3 e importadas ficam só aqui.'} As de contas IMAP vêm do servidor.</span>
      <button class="tb" disabled={busy} onclick={() => act(() => syncSetContent(!s.content))}>{s.content ? 'Não enviar' : 'Enviar'}</button></div>
    <div class="rw"><span class="rl">Chave</span><span class="rv">{status.has_key ? 'Digite-a no outro aparelho para ele entrar.' : 'Não está no cofre. Saia e entre de novo com a chave.'}</span>
      {#if status.has_key}<button class="tb" disabled={busy} aria-expanded={!!shownKey} onclick={showKey}>{shownKey ? 'Esconder' : 'Mostrar'}</button>{/if}</div>
    {#if shownKey}
      <div class="re"><textarea class="fi code" rows="3" readonly aria-label="Chave da sincronização" onfocus={(e) => e.currentTarget.select()}>{shownKey}</textarea>
        <p class="help">Quem tiver esta chave e acesso ao lugar dos arquivos lê o que é sincronizado.</p>
        <div class="acts"><button class="rb" onclick={copyKey}>{copied ? 'Copiada' : 'Copiar'}</button></div></div>
    {/if}
    <div class="rw"><span class="rl">Sair</span><span class="rv">{leaving ? 'Parar de sincronizar aqui? Tudo o que está neste aparelho continua, e os outros seguem entre si.' : 'Este aparelho volta a ser independente.'}</span>
      {#if leaving}<span><button class="tb danger" disabled={busy || status.running} onclick={() => act(async () => { await syncForget(); leaving = false; shownKey = null; })}>Sair</button><button class="tb" onclick={() => (leaving = false)}>Voltar</button></span>
      {:else}<button class="tb" disabled={busy || status.running} onclick={() => (leaving = true)}>Sair</button>{/if}</div>
  {/if}
{/if}
