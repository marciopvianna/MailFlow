<script lang="ts">
  import { count, lower, t } from '../lib/i18n.svelte';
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
  import { ANDROID, device } from '../lib/platform';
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
  const nameOf = (id: string | null) => status?.devices.find((d) => d.id === id)?.name ?? t('outro dispositivo');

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
      const parts = [d.messages_in && count(d.messages_in, '1 mensagem recebida', '{n} mensagens recebidas'), d.messages_out && count(d.messages_out, '1 mensagem enviada aos outros', '{n} mensagens enviadas aos outros')];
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
      msg = { ok: false, text: t('Não foi possível copiar. Selecione o texto e copie.') };
    }
  }
</script>

<header class="sh">
  <div><h2>{t('Dispositivos')}</h2><p>{t('As mesmas pastas, marcas e rascunhos em todos os seus aparelhos.')}</p></div>
  {#if s && !status?.running}<button class="rb" class:pri={!!s.last_error} disabled={busy || s.last_error === 'revoked'} onclick={() => act(syncRun)}>{t('Sincronizar agora')}</button>{/if}
  {#if status?.running}<button class="rb" onclick={() => void syncCancel()}>{t('Interromper')}</button>{/if}
</header>

{#if !status}
  <p class="help">{t('Carregando…')}</p>
{:else}
  {#if msg}<p class="note" class:bad={!msg.ok} role="status">{msg.text}</p>{/if}

  {#if !s}
    <p>{t('Pastas, conversas fixadas, em acompanhamento e arquivadas, e rascunhos passam a ser os mesmos em todo lugar. O que sai deste {device} vai criptografado.', { device: device() })}</p>
    <p class="help">{t('Isto não é backup: o que você muda ou apaga em um aparelho muda nos outros. As senhas das contas não são copiadas; conecte cada conta em cada aparelho.')}</p>
    <div class="acts bk-a">
      <button class="rb pri" disabled={busy} aria-expanded={mode === 'create'} onclick={() => (mode = 'create')}>{t('Começar aqui')}</button>
      <button class="rb" disabled={busy} aria-expanded={mode === 'join'} onclick={() => (mode = 'join')}>{t('Entrar com uma chave')}</button>
    </div>
    {#if mode}
      <form class="re" onsubmit={(e) => { e.preventDefault(); void enter(); }}>
        {#if !ANDROID}
          <span class="fl" id="dv-p">{mode === 'create' ? t('Por onde os aparelhos vão se falar') : t('Onde a sincronização está')}</span>
          <div class="seg2 bk-s" role="group" aria-labelledby="dv-p">
            <button type="button" aria-pressed={place === 'folder'} onclick={() => (place = 'folder')}>{t('Uma pasta em comum')}</button>
            <button type="button" aria-pressed={place === 'drive'} onclick={() => (place = 'drive')}>Google Drive</button>
          </div>
        {/if}
        {#if place === 'folder'}
          <p class="help">{t('Uma pasta de rede, ou uma que outro programa já mantém igual nos dois computadores (OneDrive, Syncthing). Os e-mails em si continuam fora dela.')}</p>
        {:else if status.drive_ready}
          <p class="help">{t('Usa o mesmo acesso ao Google Drive do seu backup, em outra pasta.')}</p>
        {:else}
          <p class="help">
            {mode === 'create' ? t('O MailFlow entra no Google com uma credencial sua, gratuita, do tipo App para computador.') : t('Use o mesmo JSON e a mesma conta do Google do outro aparelho: a credencial de outro projeto não enxerga os arquivos.')}
            {#if mode === 'create'}<button type="button" class="tb" onclick={() => act(() => backupDriveHelp('credential'))}>{t('Criar credencial')}</button><button type="button" class="tb" onclick={() => act(() => backupDriveHelp('api'))}>{t('Ativar API')}</button>{/if}
          </p>
        {/if}
        {#if mode === 'join'}
          <label class="fl" for="dv-k">{t('Chave da sincronização')}</label>
          <input id="dv-k" class="fi code" bind:value={typed} placeholder="AGE-SECRET-KEY-…" autocomplete="off" spellcheck="false" maxlength="4096" />
          <p class="help">{t('No outro aparelho: Configurações, Dispositivos, Chave.')}</p>
        {/if}
        <label class="ck"><input type="checkbox" bind:checked={content} /> {t('Levar também as mensagens de contas POP3 e importadas deste {device}', { device: device() })}</label>
        <div class="acts">
          <button type="submit" class="rb pri" disabled={busy || (mode === 'join' && !typed.trim())}>{place === 'folder' ? t('Escolher a pasta') : status.drive_ready ? t('Continuar') : t('Escolher o JSON e entrar')}</button>
          <button type="button" class="rb" onclick={() => { if (busy) void backupCancel(); else mode = null; }}>{t('Cancelar')}</button>
        </div>
      </form>
    {/if}
  {:else}
    <p class="big">{status.running ? t('Sincronizando…') : s.last_ok_at ? when(s.last_ok_at) : t('Ainda não terminou')} <small>{status.running ? '' : s.last_ok_at ? t('foi a última vez') : t('a primeira sincronização')}</small></p>

    {#if s.last_error === 'sign_in' && !status.running}
      <div class="attn"><p><b>{t('Entre no Google de novo.')}</b> {t('O acesso ao Drive expirou ou foi retirado.')}</p><button class="rb" disabled={busy} onclick={() => act(syncReconnect)}>{t('Entrar')}</button></div>
    {:else if s.last_error && !status.running}
      <div class="attn"><p><b>{t('A sincronização parou.')}</b> {syncErrorText(s.last_error)}</p></div>
    {/if}
    {#if s.conflicts}
      <div class="attn"><p><b>{count(s.conflicts, 'Um rascunho foi editado em dois aparelhos.', '{n} rascunhos foram editados em dois aparelhos.')}</b> {t('As duas versões estão nos rascunhos.')}</p><button class="rb" disabled={busy} onclick={() => act(syncClearConflicts)}>{t('Entendi')}</button></div>
    {/if}
    {#if status.waiting}<p class="help">{count(status.waiting, '1 mensagem espera por uma conta que ainda não foi conectada aqui. Conecte a mesma conta em Contas.', '{n} mensagens esperam por uma conta que ainda não foi conectada aqui. Conecte a mesma conta em Contas.')}</p>{/if}

    <h3>{t('Aparelhos')}</h3>
    {#each status.devices as d (d.id)}
      <div class="rw"><span class="rl">{d.name}</span>
        <span class="rv">
          {#if removing === d.id}{t('Retirar este aparelho? Ele para de sincronizar na próxima vez que se conectar. O que já está guardado nele continua lá.')} {:else}{platformName(d.platform)}{d.this ? `, ${t('este aparelho')}` : d.revoked ? `, ${t('retirado')}` : d.last_seen ? `, ${t('novidades: {when}', { when: lower(when(d.last_seen)) })}` : ''}{/if}
        </span>
        {#if removing === d.id}<span><button class="tb danger" disabled={busy} onclick={() => act(async () => { await syncRevoke(d.id); removing = null; })}>{t('Retirar')}</button><button class="tb" onclick={() => (removing = null)}>{t('Voltar')}</button></span>
        {:else if !d.this && !d.revoked}<button class="tb" disabled={busy} aria-label={t('Retirar {name}', { name: d.name })} onclick={() => (removing = d.id)}>{t('Retirar')}</button>{/if}
      </div>
    {/each}

    {#if status.receivers.length}
      <h3>{t('Quem recebe cada conta POP3')}</h3>
      <p class="help">{t('Só um aparelho busca no servidor; os outros recebem dele. Assim nada chega em dobro nem some.')}</p>
      {#each status.receivers as r (r.account_id)}
        <div class="rw"><span class="rl" title={r.email}>{r.email}</span><span class="rv">{r.device_id === s.device_id ? t('Este aparelho') : r.device_id ? nameOf(r.device_id) : t('A definir na primeira sincronização')}</span>
          {#if r.device_id !== s.device_id}<button class="tb" disabled={busy || !s.joined} aria-label={t('Receber {email} aqui', { email: r.email })} onclick={() => act(() => syncReceiveHere(r.account_id))}>{t('Receber aqui')}</button>{/if}</div>
      {/each}
    {/if}

    <h3>{t('Ajustes')}</h3>
    <div class="rw"><span class="rl">{s.kind === 'google_drive' ? 'Google Drive' : t('Pasta')}</span><span class="rv" title={s.path}>{s.kind === 'google_drive' ? s.path : s.path.replace(/[\\/][0-9a-f-]{36}$/, '')}{#if s.kind === 'google_drive'}<br />{t('Na pasta MailFlow-sync-{x}', { x: s.sync_id.slice(0, 8) })}{/if}</span></div>
    <div class="rw"><span class="rl">{t('Mensagens')}</span><span class="rv">{s.content ? t('As de contas POP3 e importadas vão para os outros aparelhos.') : t('As de contas POP3 e importadas ficam só aqui.')} {t('As de contas IMAP vêm do servidor.')}</span>
      <button class="tb" disabled={busy} onclick={() => act(() => syncSetContent(!s.content))}>{s.content ? t('Não enviar') : t('Enviar')}</button></div>
    <div class="rw"><span class="rl">{t('Chave')}</span><span class="rv">{status.has_key ? t('Digite-a no outro aparelho para ele entrar.') : t('Não está no cofre. Saia e entre de novo com a chave.')}</span>
      {#if status.has_key}<button class="tb" disabled={busy} aria-expanded={!!shownKey} onclick={showKey}>{shownKey ? t('Esconder') : t('Mostrar')}</button>{/if}</div>
    {#if shownKey}
      <div class="re"><textarea class="fi code" rows="3" readonly aria-label={t('Chave da sincronização')} onfocus={(e) => e.currentTarget.select()}>{shownKey}</textarea>
        <p class="help">{t('Quem tiver esta chave e acesso ao lugar dos arquivos lê o que é sincronizado.')}</p>
        <div class="acts"><button class="rb" onclick={copyKey}>{copied ? t('Copiada') : t('Copiar')}</button></div></div>
    {/if}
    <div class="rw"><span class="rl">{t('Sair')}</span><span class="rv">{leaving ? t('Parar de sincronizar aqui? Tudo o que está neste aparelho continua, e os outros seguem entre si.') : t('Este aparelho volta a ser independente.')}</span>
      {#if leaving}<span><button class="tb danger" disabled={busy || status.running} onclick={() => act(async () => { await syncForget(); leaving = false; shownKey = null; })}>{t('Sair')}</button><button class="tb" onclick={() => (leaving = false)}>{t('Voltar')}</button></span>
      {:else}<button class="tb" disabled={busy || status.running} onclick={() => (leaving = true)}>{t('Sair')}</button>{/if}</div>
  {/if}
{/if}
