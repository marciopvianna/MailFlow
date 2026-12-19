<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import IsolatedView from './IsolatedView.svelte';
  import {
    MAIL_CHANGE_EVENTS,
    MAIL_EVENTS,
    errorMessage,
    mailAccountAdd,
    mailAccountCheck,
    mailAccountRemove,
    mailAccountUpdate,
    mailCertificateProbe,
    mailAccounts,
    mailErrorText,
    mailOutgoing,
    mailOutgoingDecide,
    mailSend,
    mailSync,
    signaturePreview,
    type AccountSettings,
    type ConnectionCheck,
    type MailAccountView,
    type OutgoingRow,
    type SyncProgress,
  } from '../lib/api';

  type Preset = 'gmail' | 'gmx' | 'manual';

  let accounts = $state<MailAccountView[]>([]);
  let loadError = $state<string | null>(null);
  let progress = $state<Record<string, SyncProgress>>({});
  let messages = $state<Record<string, { ok: boolean; text: string }>>({});
  let outgoing = $state<Record<string, OutgoingRow[]>>({});

  // Formulário (nova conta ou edição).
  let editing = $state<string | 'new' | null>(null);
  let form = $state<AccountSettings>(blank());
  let password = $state('');
  let formBusy = $state(false);
  let formMsg = $state<{ ok: boolean; text: string } | null>(null);
  // Assinatura: texto simples ou HTML (colado de um gerador de assinaturas).
  let sigMode = $state<'text' | 'html'>('text');
  let sigPreview = $state<{ src: string; remote_blocked: number } | null>(null);
  let sigError = $state<string | null>(null);
  let sigTimer: ReturnType<typeof setTimeout> | undefined;

  function resetSignature() {
    sigMode = form.signature_html.trim() ? 'html' : 'text';
    sigPreview = null;
    sigError = null;
    sigImages = false;
    if (sigMode === 'html') void previewSignature();
  }

  /** Carregar as imagens externas na pré-visualização (baixadas pelo backend). */
  let sigImages = $state(false);
  let sigLoading = $state(false);

  async function previewSignature() {
    clearTimeout(sigTimer);
    const html = form.signature_html.trim();
    if (!html) {
      sigPreview = null;
      return;
    }
    try {
      sigLoading = sigImages;
      sigPreview = await signaturePreview(html, sigImages);
      sigError = null;
    } catch (e) {
      sigError = errorMessage(e);
    } finally {
      sigLoading = false;
    }
  }

  /** Pré-visualização pouco depois de parar de digitar/colar. */
  function schedulePreview() {
    clearTimeout(sigTimer);
    sigTimer = setTimeout(() => void previewSignature(), 400);
  }

  // Envio de teste.
  let sendFor = $state<string | null>(null);
  let sendTo = $state('');
  let sendSubject = $state('Teste do MailFlow');
  let sendText = $state('Mensagem de teste enviada pelo MailFlow.');
  let sendBusy = $state(false);

  function server(host: string, port: number, security: 'tls' | 'start_tls', username = '') {
    return { host, port, security, username, trust: { kind: 'platform' as const } };
  }

  function blank(): AccountSettings {
    return {
      display_name: '',
      email: '',
      incoming_protocol: 'imap',
      incoming: server('', 993, 'tls'),
      smtp: server('', 465, 'tls'),
      sent_copy: 'append',
      signature: '',
      signature_html: '',
    };
  }

  function applyPreset(p: Preset) {
    const proto = form.incoming_protocol;
    if (p === 'gmail') {
      form.incoming = proto === 'imap' ? server('imap.gmail.com', 993, 'tls') : server('pop.gmail.com', 995, 'tls');
      form.smtp = server('smtp.gmail.com', 465, 'tls');
      form.sent_copy = 'server_saves';
    } else if (p === 'gmx') {
      form.incoming = proto === 'imap' ? server('imap.gmx.com', 993, 'tls') : server('pop.gmx.com', 995, 'tls');
      form.smtp = server('mail.gmx.com', 587, 'start_tls');
      form.sent_copy = 'append';
    }
    syncUsernames();
  }

  function syncUsernames() {
    if (!form.incoming.username) form.incoming.username = form.email.trim();
    if (!form.smtp.username) form.smtp.username = form.email.trim();
  }

  function defaultPort(kind: 'incoming' | 'smtp') {
    const s = kind === 'incoming' ? form.incoming : form.smtp;
    if (kind === 'smtp') s.port = s.security === 'tls' ? 465 : 587;
    else if (form.incoming_protocol === 'imap') s.port = s.security === 'tls' ? 993 : 143;
    else s.port = s.security === 'tls' ? 995 : 110;
  }

  /** Mostra o SHA-256 do certificado e só fixa com confirmação explícita. */
  async function pinCertificate(kind: 'incoming' | 'smtp') {
    const s = kind === 'incoming' ? form.incoming : form.smtp;
    formMsg = null;
    try {
      const sha = await mailCertificateProbe(s.host.trim(), s.port);
      const pretty = sha.match(/.{2}/g)?.join(':').toUpperCase() ?? sha;
      const ok = confirm(
        `Certificado apresentado por ${s.host}:${s.port}\n\nSHA-256:\n${pretty}\n\n` +
          'Confira esta impressão digital com o administrador do servidor. Se confiar, o MailFlow passa a aceitar ' +
          'somente este certificado exato para este servidor. Confiar?',
      );
      if (ok) s.trust = { kind: 'pinned', sha256: sha };
    } catch (e) {
      formMsg = { ok: false, text: errorMessage(e) };
    }
  }

  function openNew() {
    editing = 'new';
    form = blank();
    password = '';
    formMsg = null;
    resetSignature();
  }

  function openEdit(a: MailAccountView) {
    editing = a.id;
    form = structuredClone($state.snapshot(a.settings));
    password = '';
    formMsg = null;
    resetSignature();
  }

  function closeForm() {
    editing = null;
    password = '';
    formMsg = null;
  }

  function checkText(c: ConnectionCheck): { ok: boolean; text: string } {
    const inc = 'Err' in c.incoming ? mailErrorText(c.incoming.Err) : null;
    const out = 'Err' in c.smtp ? mailErrorText(c.smtp.Err) : null;
    if (!inc && !out) return { ok: true, text: 'Entrada e envio funcionando.' };
    const parts = [];
    parts.push(`Entrada: ${inc ?? 'ok'}`);
    parts.push(`Envio: ${out ?? 'ok'}`);
    return { ok: false, text: parts.join(' ') };
  }

  async function testForm() {
    syncUsernames();
    formBusy = true;
    formMsg = null;
    try {
      formMsg = checkText(await mailAccountCheck($state.snapshot(form), password));
    } catch (e) {
      formMsg = { ok: false, text: errorMessage(e) };
    } finally {
      formBusy = false;
    }
  }

  async function saveForm() {
    syncUsernames();
    formBusy = true;
    formMsg = null;
    try {
      const settings = $state.snapshot(form);
      // Só a forma escolhida vale: HTML gera a versão texto sozinho.
      if (sigMode === 'html') settings.signature = '';
      else settings.signature_html = '';
      if (editing === 'new') await mailAccountAdd(settings, password);
      else if (editing) await mailAccountUpdate(editing, settings, password || null);
      closeForm();
      await load();
    } catch (e) {
      formMsg = { ok: false, text: errorMessage(e) };
    } finally {
      formBusy = false;
      password = '';
    }
  }

  async function load() {
    try {
      accounts = await mailAccounts();
      loadError = null;
      for (const a of accounts) void loadOutgoing(a.id);
    } catch (e) {
      loadError = errorMessage(e);
    }
  }

  async function loadOutgoing(id: string) {
    try {
      outgoing[id] = (await mailOutgoing(id)).filter((o) => o.state !== 'accepted' && o.state !== 'cancelled');
    } catch {
      /* lista auxiliar: o erro aparece nas ações */
    }
  }

  async function syncNow(id: string) {
    messages[id] = { ok: true, text: 'Sincronizando…' };
    try {
      const r = await mailSync(id);
      const extra = [];
      if (r.deduplicated) extra.push(`${r.deduplicated} já guardada(s)`);
      if (r.linked) extra.push(`${r.linked} já guardada(s) em outra pasta, sem baixar de novo`);
      if (r.gone) extra.push(`${r.gone} não está(ão) mais no servidor (cópia local mantida)`);
      if (r.uidvalidity_resets) extra.push(`${r.uidvalidity_resets} pasta(s) renumerada(s) pelo servidor`);
      if (r.mailbox_errors.length) extra.push(`${r.mailbox_errors.length} pasta(s) com erro`);
      messages[id] = {
        ok: r.mailbox_errors.length === 0,
        text: `${r.downloaded} mensagem(ns) nova(s); ${r.mailboxes_synced + r.mailboxes_unchanged} pasta(s) verificada(s)${extra.length ? '; ' + extra.join('; ') : ''}.`,
      };
    } catch (e) {
      messages[id] = { ok: false, text: errorMessage(e) };
    } finally {
      delete progress[id];
      await load();
    }
  }

  async function remove(a: MailAccountView) {
    const ok = confirm(
      `Desconectar a conta ${a.settings.email}?\n\nA senha sai do cofre do sistema. As mensagens já baixadas continuam guardadas neste computador e nada é apagado no servidor.`,
    );
    if (!ok) return;
    try {
      await mailAccountRemove(a.id);
      await load();
    } catch (e) {
      messages[a.id] = { ok: false, text: errorMessage(e) };
    }
  }

  async function sendTest(id: string) {
    sendBusy = true;
    try {
      const to = sendTo
        .split(/[,;\s]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const { report } = await mailSend(id, { to, subject: sendSubject, text: sendText });
      if (report.accepted) {
        messages[id] = {
          ok: report.sent_copy_failed === 0,
          text:
            'Aceita pelo servidor de envio (isso não confirma a entrega ao destinatário).' +
            (report.sent_copy_failed ? ' A cópia em Enviados falhou; a cópia local está guardada.' : ''),
        };
        sendFor = null;
      } else if (report.uncertain) {
        messages[id] = {
          ok: false,
          text: 'Envio incerto: a conexão caiu depois que a mensagem foi transmitida. Ela pode ter sido entregue. Veja abaixo.',
        };
      } else if (report.retry_later) {
        messages[id] = { ok: false, text: 'Não enviada agora; o MailFlow tenta de novo sozinho em alguns minutos.' };
      } else {
        messages[id] = { ok: false, text: 'O servidor recusou a mensagem.' };
      }
    } catch (e) {
      messages[id] = { ok: false, text: errorMessage(e) };
    } finally {
      sendBusy = false;
      await load();
    }
  }

  async function decide(accountId: string, o: OutgoingRow, resend: boolean) {
    if (resend && o.state === 'uncertain') {
      const ok = confirm(
        'Esta mensagem pode já ter sido entregue. Reenviar pode fazer o destinatário recebê-la duas vezes. Reenviar mesmo assim?',
      );
      if (!ok) return;
    }
    try {
      await mailOutgoingDecide(accountId, o.id, resend);
    } catch (e) {
      messages[accountId] = { ok: false, text: errorMessage(e) };
    }
    await load();
  }

  function when(ts: number | null): string {
    if (!ts) return 'nunca';
    return new Date(ts * 1000).toLocaleString('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
  }

  const STATE_TEXT: Record<string, string> = {
    queued: 'na fila',
    sending: 'enviando',
    failed: 'falhou',
    uncertain: 'incerto',
  };

  let unlisten: UnlistenFn[] = [];
  onMount(() => {
    void load();
    void listen<SyncProgress>(MAIL_EVENTS.syncProgress, (e) => {
      progress[e.payload.account_id] = e.payload;
    }).then((u) => unlisten.push(u));
    // Vale também para a sincronização automática, que não passa por syncNow.
    void listen<{ account_id: string }>(MAIL_EVENTS.syncDone, (e) => {
      delete progress[e.payload.account_id];
    }).then((u) => unlisten.push(u));
    for (const ev of MAIL_CHANGE_EVENTS) {
      void listen(ev, () => void load()).then((u) => unlisten.push(u));
    }
  });
  onDestroy(() => {
    unlisten.forEach((u) => u());
    clearTimeout(sigTimer);
  });
</script>

{#if loadError}
  <p class="bad" role="alert">{loadError}</p>
{/if}

{#if accounts.length === 0 && editing === null}
  <p class="muted">Nenhuma conta conectada.</p>
{/if}

{#each accounts as a (a.id)}
  <div class="acc">
    <div class="acc-h">
      <strong>{a.settings.display_name || a.settings.email}</strong>
      <span class="muted">{a.settings.email} · {a.settings.incoming_protocol.toUpperCase()}</span>
    </div>
    <dl class="kv">
      <dt>Última sincronização</dt>
      <dd>
        {when(a.last_sync_at)}
        {#if a.last_error}<span class="bad"> — {mailErrorText(a.last_error)}</span>{/if}
      </dd>
      <dt>Mensagens guardadas</dt>
      <dd>{a.counts.messages}{a.settings.incoming_protocol === 'imap' ? ` em ${a.counts.mailboxes} pasta(s)` : ''}</dd>
      {#if !a.pop3_uidl_reliable}
        <dt>POP3</dt>
        <dd class="bad">O servidor entregou identificadores repetidos; remoção remota ficará desativada.</dd>
      {/if}
    </dl>
    {#if progress[a.id]}
      {@const p = progress[a.id]}
      <p class="muted" role="status">
        Pasta {p.mailbox_index + 1} de {p.mailbox_count}: {p.downloaded} baixada(s), {p.pending} restante(s)
      </p>
    {/if}
    {#if messages[a.id]}
      <p class={messages[a.id].ok ? 'ok' : 'bad'} role="status">{messages[a.id].text}</p>
    {/if}

    {#each outgoing[a.id] ?? [] as o (o.id)}
      <div class="out" class:attn={o.state === 'uncertain' || o.state === 'failed'}>
        <span>
          Envio para {o.recipients} destinatário(s) — <strong>{STATE_TEXT[o.state] ?? o.state}</strong>
          {#if o.last_error}<span class="muted"> ({mailErrorText(o.last_error)}{o.last_code ? `, código ${o.last_code}` : ''})</span>{/if}
          {#if o.state === 'queued' && o.next_attempt_at}<span class="muted"> · próxima tentativa {when(o.next_attempt_at)}</span>{/if}
        </span>
        {#if o.state === 'uncertain' || o.state === 'failed'}
          <span class="set-inline">
            <button class="rb" onclick={() => decide(a.id, o, true)}>Reenviar</button>
            <button class="rb" onclick={() => decide(a.id, o, false)}>Descartar</button>
          </span>
        {/if}
      </div>
    {/each}

    <div class="set-inline">
      <button class="rb" disabled={a.syncing || !!progress[a.id]} onclick={() => syncNow(a.id)}>
        {a.syncing || progress[a.id] ? 'Sincronizando…' : 'Sincronizar agora'}
      </button>
      <button class="rb" onclick={() => (sendFor = sendFor === a.id ? null : a.id)}>Enviar mensagem de teste</button>
      <button class="rb" onclick={() => openEdit(a)}>Editar</button>
      <button class="rb" onclick={() => remove(a)}>Desconectar</button>
    </div>

    {#if sendFor === a.id}
      <form class="acc-form" onsubmit={(e) => { e.preventDefault(); void sendTest(a.id); }}>
        <label for="st-to-{a.id}">Para</label>
        <input id="st-to-{a.id}" bind:value={sendTo} required autocomplete="off" spellcheck="false" placeholder="endereço@exemplo.com" />
        <label for="st-sub-{a.id}">Assunto</label>
        <input id="st-sub-{a.id}" bind:value={sendSubject} maxlength="200" />
        <label for="st-txt-{a.id}">Texto</label>
        <textarea id="st-txt-{a.id}" bind:value={sendText} rows="3" maxlength="5000"></textarea>
        <span></span>
        <span class="set-inline">
          <button class="rb pri" type="submit" disabled={sendBusy || !sendTo.trim()}>{sendBusy ? 'Enviando…' : 'Enviar'}</button>
        </span>
      </form>
    {/if}
  </div>
{/each}

{#if editing === null}
  <div class="set-inline"><button class="rb" onclick={openNew}>Adicionar conta</button></div>
{:else}
  <form class="acc-form" onsubmit={(e) => { e.preventDefault(); void saveForm(); }}>
    <span class="acc-form-h">{editing === 'new' ? 'Nova conta' : 'Editar conta'}</span>
    <span class="set-inline">
      <span class="muted small">Preencher para:</span>
      <button type="button" class="rb" onclick={() => applyPreset('gmail')}>Gmail</button>
      <button type="button" class="rb" onclick={() => applyPreset('gmx')}>GMX</button>
    </span>

    <label for="af-name">Nome</label>
    <input id="af-name" bind:value={form.display_name} maxlength="80" autocomplete="off" />
    <label for="af-email">Endereço</label>
    <input id="af-email" bind:value={form.email} required autocomplete="off" spellcheck="false" onblur={syncUsernames} />
    <span id="af-sig-mode">Assinatura</span>
    <span class="seg2" role="group" aria-labelledby="af-sig-mode">
      <button type="button" aria-pressed={sigMode === 'text'} onclick={() => (sigMode = 'text')}>Texto simples</button>
      <button type="button" aria-pressed={sigMode === 'html'} onclick={() => { sigMode = 'html'; void previewSignature(); }}>HTML</button>
    </span>
    {#if sigMode === 'text'}
      <span></span>
      <textarea
        id="af-sig"
        rows="4"
        maxlength="2000"
        bind:value={form.signature}
        placeholder={'Ex.:\nFulano de Tal\nCargo · Empresa\n(11) 0000-0000'}
        aria-label="Assinatura em texto simples"
        aria-describedby="af-sig-help"
      ></textarea>
    {:else}
      <span></span>
      <textarea
        id="af-sig"
        class="code"
        rows="6"
        bind:value={form.signature_html}
        oninput={schedulePreview}
        placeholder="Cole aqui o HTML da sua assinatura (por exemplo, gerado no HubSpot ou copiado do Outlook)."
        aria-label="Assinatura em HTML"
        aria-describedby="af-sig-help"
        spellcheck="false"
      ></textarea>
      {#if sigError}<span></span><p class="bad" role="alert">{sigError}</p>{/if}
      {#if sigPreview}
        <span class="muted small">Pré-visualização</span>
        <div class="sig-prev"><IsolatedView src={sigPreview.src} title="Pré-visualização da assinatura" /></div>
        {#if sigLoading}
          <span></span><span class="muted small">Carregando imagens…</span>
        {:else if sigPreview.remote_blocked > 0}
          <span></span>
          <span class="set-inline">
            <span class="muted small">
              {sigPreview.remote_blocked === 1 ? '1 imagem' : `${sigPreview.remote_blocked} imagens`} da assinatura
              {sigPreview.remote_blocked === 1 ? 'fica' : 'ficam'} na internet (o destinatário as vê normalmente).
              {sigImages ? 'Não foi possível carregar.' : ''}
            </span>
            {#if !sigImages}
              <button type="button" class="rb" onclick={() => { sigImages = true; void previewSignature(); }}>Carregar imagens</button>
            {/if}
          </span>
        {/if}
      {/if}
    {/if}
    <span></span>
    <span id="af-sig-help" class="muted small">
      Vai no fim de todo e-mail enviado por esta conta. {sigMode === 'html'
        ? 'O e-mail sai em HTML (com a assinatura formatada) e em texto simples, para quem não exibe HTML. Scripts e formulários são retirados.'
        : 'Ela vem depois da linha “-- ”, que os leitores de e-mail reconhecem.'} Nas conversas do MailFlow ela fica oculta.
    </span>

    <span id="af-proto">Recebimento</span>
    <span class="seg2" role="group" aria-labelledby="af-proto">
      <button type="button" aria-pressed={form.incoming_protocol === 'imap'} onclick={() => { form.incoming_protocol = 'imap'; defaultPort('incoming'); }}>IMAP</button>
      <button type="button" aria-pressed={form.incoming_protocol === 'pop3'} onclick={() => { form.incoming_protocol = 'pop3'; defaultPort('incoming'); }}>POP3</button>
    </span>

    {#each [['incoming', 'Servidor de entrada'], ['smtp', 'Servidor de envio (SMTP)']] as [kind, label] (kind)}
      {@const s = kind === 'incoming' ? form.incoming : form.smtp}
      <span class="acc-form-h">{label}</span><span></span>
      <label for="af-{kind}-host">Servidor</label>
      <input id="af-{kind}-host" bind:value={s.host} required autocomplete="off" spellcheck="false" />
      <label for="af-{kind}-sec">Segurança</label>
      <select id="af-{kind}-sec" bind:value={s.security} onchange={() => defaultPort(kind as 'incoming' | 'smtp')}>
        <option value="tls">TLS</option>
        <option value="start_tls">STARTTLS</option>
      </select>
      <label for="af-{kind}-port">Porta</label>
      <input id="af-{kind}-port" type="number" min="1" max="65535" bind:value={s.port} required />
      <label for="af-{kind}-user">Usuário</label>
      <input id="af-{kind}-user" bind:value={s.username} required autocomplete="off" spellcheck="false" />
      <span>Certificado</span>
      <span class="set-inline">
        {#if s.trust.kind === 'pinned'}
          <span class="small">Somente o certificado {s.trust.sha256.slice(0, 16)}…</span>
          <button type="button" class="rb" onclick={() => (s.trust = { kind: 'platform' })}>Usar os do sistema</button>
        {:else}
          <span class="small muted">Certificados confiáveis do sistema</span>
          {#if s.security === 'tls' && s.host.trim()}
            <button type="button" class="rb" onclick={() => pinCertificate(kind as 'incoming' | 'smtp')}>Confiar em um certificado específico…</button>
          {/if}
        {/if}
      </span>
    {/each}

    {#if form.incoming_protocol === 'imap'}
      <label for="af-copy">Cópia do enviado</label>
      <select id="af-copy" bind:value={form.sent_copy}>
        <option value="server_saves">O provedor guarda sozinho (Gmail)</option>
        <option value="append">Guardar na pasta Enviados do servidor</option>
        <option value="none">Só neste computador</option>
      </select>
    {/if}

    <label for="af-pass">Senha{editing !== 'new' ? ' (deixe em branco para manter)' : ''}</label>
    <input id="af-pass" type="password" bind:value={password} required={editing === 'new'} autocomplete="new-password" />
    <span></span>
    <span class="muted small">
      A senha vai direto para o cofre do sistema. No Gmail, ative a verificação em duas etapas e use uma senha de app.
    </span>

    <span></span>
    <span class="set-inline">
      <button type="button" class="rb" disabled={formBusy || !password} onclick={testForm}>Testar conexão</button>
      <button type="submit" class="rb pri" disabled={formBusy}>{formBusy ? 'Aguarde…' : 'Salvar'}</button>
      <button type="button" class="rb" onclick={closeForm}>Cancelar</button>
    </span>
    {#if formMsg}<span></span><p class={formMsg.ok ? 'ok' : 'bad'} role="status">{formMsg.text}</p>{/if}
  </form>
{/if}
