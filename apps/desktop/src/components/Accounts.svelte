<script lang="ts">
  import { count, known, locale, number, t, type Key } from '../lib/i18n.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import AppPassword from './AppPassword.svelte';
  import { ask } from '../lib/ask';
  import Icon from '../lib/Icon.svelte';
  import AccountNew from './AccountNew.svelte';
  import ServerFields from './ServerFields.svelte';
  import SignatureEditor from './SignatureEditor.svelte';
  import { initials, tint } from '../lib/format';
  import { appPassword, signatureSummary, usesGoogle, withUsernames } from '../lib/providers';
  import { device } from '../lib/platform';
  import { TERMS, reachText, retentionReason, retentionText } from '../lib/retention';
  import {
    MAIL_CHANGE_EVENTS,
    MAIL_EVENTS,
    errorMessage,
    mailAccountCheck,
    mailAccountFolders,
    mailAccountRemove,
    mailAccountUpdate,
    mailAccounts,
    mailErrorText,
    mailFolderRoleSet,
    mailOutgoing,
    mailOutgoingDecide,
    mailSend,
    mailSync,
    retentionGet,
    retentionSet,
    storedAccountSet,
    storedAccounts,
    type AccountFolders,
    type AccountSettings,
    type MailAccountView,
    type OutgoingRow,
    type RetentionView,
    type SentCopy,
    type StoredAccount,
    type SyncProgress,
  } from '../lib/api';

  type Role = 'trash' | 'archive';
  type Field = 'name' | 'signature' | 'password' | 'copy' | Role | 'keep' | 'servers' | 'test';

  let accounts = $state<MailAccountView[]>([]);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let progress = $state<Record<string, SyncProgress>>({});
  let messages = $state<Record<string, { ok: boolean; text: string }>>({});
  let outgoing = $state<Record<string, OutgoingRow[]>>({});
  /** A tela de conta nova está aberta. Fica em Configurações para o Voltar do Android fechar só ela. */
  let { adding = $bindable(false) }: { adding?: boolean } = $props();
  let retention = $state<Record<string, RetentionView>>({});
  let folders = $state<Record<string, AccountFolders>>({});
  let folder = $state('');
  let stored = $state<StoredAccount[]>([]);
  let storedError = $state<string | null>(null);
  /** Prazo em edição; '' = manter no servidor. */
  let term = $state('');
  let accepted = $state(false);
  /** Contas abertas; enquanto o usuário não mexe, a única (ou a primeira) fica aberta. */
  let openIds = $state<string[] | null>(null);
  const isOpen = (id: string) => (openIds ? openIds.includes(id) : accounts[0]?.id === id);

  /** Uma linha em edição por vez, com uma cópia das configurações. */
  let edit = $state<{ id: string; field: Field } | null>(null);
  let form = $state<AccountSettings | null>(null);
  let password = $state('');
  let busy = $state(false);
  let editError = $state<string | null>(null);
  /** Senha que não é de app numa conta Google; o aviso some quando ela muda. */
  let rejected = $state<string | null>(null);
  let signature = $state<SignatureEditor>();

  const COPY: Record<SentCopy, Key> = {
    server_saves: 'O provedor guarda sozinho',
    append: 'Vai para a pasta Enviados do servidor',
    none: 'Fica só neste {device}',
  };

  // Envio de teste.
  let sendTo = $state('');
  const TEST = { subject: t('Teste do MailFlow'), text: t('Mensagem de teste enviada pelo MailFlow.') };

  function toggle(id: string) {
    const now = accounts.filter((a) => isOpen(a.id)).map((a) => a.id);
    openIds = now.includes(id) ? now.filter((x) => x !== id) : [...now, id];
    if (edit?.id === id) cancel();
  }

  function start(a: MailAccountView, field: Field) {
    if (edit?.id === a.id && edit.field === field) return cancel();
    form = structuredClone($state.snapshot(a.settings));
    password = '';
    editError = null;
    edit = { id: a.id, field };
    term = String(retention[a.id]?.days ?? '');
    accepted = false;
    if (field === 'trash' || field === 'archive') folder = String(folders[a.id]?.[field]?.id ?? '');
  }

  function cancel() {
    edit = null;
    form = null;
    password = '';
    editError = null;
  }

  const editing = (a: MailAccountView, f: Field) => edit?.id === a.id && edit.field === f && form !== null;

  async function save() {
    if (!edit || !form) return;
    const { id, field } = edit;
    const secret = field === 'password' && usesGoogle(form) ? appPassword(password) : password;
    rejected = secret === null ? password : null;
    if (secret === null) return;
    busy = true;
    editError = null;
    try {
      let settings = withUsernames($state.snapshot(form));
      if (field === 'signature' && signature) settings = { ...settings, ...signature.value() };
      if (field === 'password') {
        const c = await mailAccountCheck(settings, secret);
        const err = 'Err' in c.incoming ? c.incoming.Err : 'Err' in c.smtp ? c.smtp.Err : null;
        if (err) {
          const why = err === 'auth' && usesGoogle(form) ? t('O Google recusou a senha. Confira se o endereço é o mesmo da conta em que você criou a senha de app, ou crie outra.') : mailErrorText(err);
          editError = `${t('A senha não foi trocada.')} ${why}`;
          return;
        }
      }
      await mailAccountUpdate(id, settings, field === 'password' ? secret : null);
      cancel();
      messages[id] = { ok: true, text: t('Alteração salva.') };
      await load();
    } catch (e) {
      editError = errorMessage(e);
    } finally {
      busy = false;
      password = '';
    }
  }

  async function load() {
    try {
      accounts = await mailAccounts();
      loaded = true;
      loadError = null;
      stored = await storedAccounts();
      for (const a of accounts) {
        if (a.settings.incoming_protocol === 'imap') void loadFolders(a.id);
        void loadOutgoing(a.id);
        void loadRetention(a.id);
      }
    } catch (e) {
      loadError = errorMessage(e);
    }
  }

  async function loadRetention(id: string) {
    try {
      retention[id] = await retentionGet(id);
    } catch {
      /* a linha mostra o padrão; o erro aparece ao mudar */
    }
  }

  async function loadFolders(id: string) {
    try {
      folders[id] = await mailAccountFolders(id);
    } catch {
      /* sem a lista, as linhas de pasta não aparecem */
    }
  }

  const ROLES: [Role, Key][] = [
    ['trash', 'Lixeira'],
    ['archive', 'Arquivo'],
  ];

  async function saveFolder(role: Role) {
    if (!edit) return;
    const { id } = edit;
    busy = true;
    editError = null;
    try {
      await mailFolderRoleSet(id, role, folder === '' ? null : Number(folder));
      cancel();
      messages[id] = { ok: true, text: t('Alteração salva.') };
      await load();
    } catch (e) {
      editError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function setStored(s: StoredAccount) {
    storedError = null;
    try {
      await storedAccountSet(s.id, !s.on_list);
      stored = await storedAccounts();
    } catch (e) {
      storedError = errorMessage(e);
    }
  }

  async function saveKeep() {
    if (!edit) return;
    const { id } = edit;
    busy = true;
    editError = null;
    try {
      await retentionSet(id, term === '' ? null : Number(term), accepted);
      cancel();
      messages[id] = { ok: true, text: term === '' ? t('Nada mais sai do servidor.') : t('Remoção ligada. A primeira mensagem só sai daqui a um dia.') };
      await load();
    } catch (e) {
      editError = errorMessage(e);
    } finally {
      busy = false;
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
    delete messages[id];
    const a = accounts.find((x) => x.id === id);
    if (a) a.syncing = true;
    try {
      const r = await mailSync(id);
      const notes = [r.downloaded === 0 ? t('Nenhuma mensagem nova') : count(r.downloaded, '1 mensagem nova', '{n} mensagens novas')];
      if (r.gone) notes.push(count(r.gone, '1 saiu do servidor e continua guardada aqui', '{n} saíram do servidor e continuam guardadas aqui'));
      if (r.uidvalidity_resets) notes.push(count(r.uidvalidity_resets, '1 pasta renumerada pelo servidor', '{n} pastas renumeradas pelo servidor'));
      if (r.mailbox_errors.length) notes.push(count(r.mailbox_errors.length, '1 pasta com erro', '{n} pastas com erro'));
      messages[id] = { ok: r.mailbox_errors.length === 0, text: `${notes.join('; ')}.` };
    } catch (e) {
      messages[id] = { ok: false, text: errorMessage(e) };
    } finally {
      delete progress[id];
      await load();
    }
  }

  async function remove(a: MailAccountView) {
    const ok = await ask(
      t('Desconectar a conta {email}?\n\nA senha sai do cofre do sistema. As mensagens já baixadas continuam guardadas neste {device} e nada mais é apagado no servidor. Se conectar esta conta de novo, ela volta como estava.', { email: a.settings.email, device: device() }),
      'Desconectar',
      true,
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
    busy = true;
    editError = null;
    try {
      const to = sendTo.split(/[,;\s]+/).map((s) => s.trim()).filter(Boolean);
      const { report } = await mailSend(id, { to, ...TEST });
      messages[id] = report.accepted
        ? { ok: true, text: t('Teste aceito pelo servidor de envio. Isso não confirma a entrega.') }
        : report.uncertain
          ? { ok: false, text: t('Envio incerto: a conexão caiu depois do envio. O teste pode ter chegado.') }
          : report.retry_later
            ? { ok: false, text: t('Não enviado agora; o MailFlow tenta de novo em alguns minutos.') }
            : { ok: false, text: t('O servidor recusou a mensagem.') };
      cancel();
    } catch (e) {
      editError = errorMessage(e);
    } finally {
      busy = false;
      await load();
    }
  }

  async function decide(accountId: string, o: OutgoingRow, resend: boolean) {
    if (resend && o.state === 'uncertain') {
      const ok = await ask(
        t('Esta mensagem pode já ter sido entregue. Reenviar pode fazer o destinatário recebê-la duas vezes. Reenviar mesmo assim?'),
        'Reenviar',
        true,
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
    if (!ts) return t('nunca');
    return new Date(ts * 1000).toLocaleString(locale(), { dateStyle: 'short', timeStyle: 'short' });
  }

  function syncText(a: MailAccountView): string {
    const p = progress[a.id];
    if (p) return t('Pasta {x} de {total}: {done} baixadas, {left} restantes', { x: p.mailbox_index + 1, total: p.mailbox_count, done: number(p.downloaded), left: number(p.pending) });
    if (a.syncing) return t('Sincronizando…');
    return count(a.counts.messages, '1 mensagem guardada. Última vez: {when}', '{n} mensagens guardadas. Última vez: {when}', { when: when(a.last_sync_at) });
  }

  function outText(o: OutgoingRow): [string, string] {
    const who = count(o.recipients, '1 destinatário', '{n} destinatários');
    const why = o.last_error ? ` ${mailErrorText(o.last_error)}${o.last_code ? ` ${t('(código {code})', { code: o.last_code })}` : ''}` : '';
    if (o.state === 'uncertain') return [t('Um envio pode não ter chegado.'), t('A conexão caiu no fim, para {who}. Reenviar pode duplicar a mensagem.', { who })];
    if (o.last_error === 'disconnected') return [t('Um envio ficou parado.'), t('Era para {who}.', { who }) + why];
    if (o.state === 'failed') return [t('Um envio foi recusado.'), t('Era para {who}.', { who }) + why];
    return [t('Na fila de envio.'), t('Para {who}.', { who }) + why + (o.next_attempt_at ? ` ${t('Próxima tentativa: {when}.', { when: when(o.next_attempt_at) })}` : '')];
  }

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
  onDestroy(() => unlisten.forEach((u) => u()));
</script>

{#snippet row(a: MailAccountView, field: Field, label: string, text: string, action: string)}
  <div class="rw">
    <span class="rl">{label}</span><span class="rv">{text}</span>
    <button class="tb" aria-expanded={editing(a, field)} aria-label="{action}: {label}" onclick={() => start(a, field)}>{editing(a, field) ? t('Fechar') : action}</button>
  </div>
{/snippet}

{#snippet actions(label: string, disabled = false)}
  {#if editError}<p class="bad" role="alert">{editError}</p>{/if}
  <div class="acts">
    <button type="submit" class="rb pri" disabled={busy || disabled}>{busy ? t('Aguarde…') : label}</button>
    <button type="button" class="tb" onclick={cancel}>{t('Cancelar')}</button>
  </div>
{/snippet}

{#if adding}
  <AccountNew onclose={() => (adding = false)} onadded={() => { adding = false; void load(); }} />
{:else}
  <header class="sh">
    <div><h2>{t('Contas')}</h2><p>{accounts.some((a) => retention[a.id]?.days != null) ? t('Só sai do servidor o que tem cópia conferida no backup.') : t('Nada é apagado no servidor.')}</p></div>
    <button class="rb" class:pri={loaded && accounts.length === 0} onclick={() => (adding = true)}>{t('Adicionar conta')}</button>
  </header>
  {#if loadError}<p class="bad" role="alert">{loadError}</p>{/if}
  {#if loaded && accounts.length === 0}<p class="help">{t('Nenhuma conta conectada. As mensagens guardadas viram conversas na lista.')}</p>{/if}

  {#each accounts as a, i (a.id)}
    {@const [bg, fg] = tint(i)}
    {@const name = a.settings.display_name || a.settings.email}
    {@const id = `ac-${a.id}`}
    {@const keep = retention[a.id]}
    <section class="acc" aria-label={name}>
      <button class="ah" aria-expanded={isOpen(a.id)} onclick={() => toggle(a.id)}>
        <span class="av" style:background={bg} style:color={fg}>{initials(name)}</span>
        <span class="an"><b>{name}</b><small>{a.settings.email}</small></span>
        {#if !isOpen(a.id) && (a.last_error || a.counts.uncertain || a.counts.failed)}<i class="dot" role="img" aria-label={t('Precisa de atenção')}></i>{/if}
        <span class="chev"><Icon name="down" size={20} /></span>
      </button>
      {#if isOpen(a.id)}
        <div class="ab">
          {#if a.last_error}
            <div class="attn"><p><b>{t('A sincronização parou.')}</b> {mailErrorText(a.last_error)}</p>
              {#if a.last_error === 'auth' || a.last_error === 'missing_secret'}
                <span><button class="rb" onclick={() => { if (!editing(a, 'password')) start(a, 'password'); }}>{t('Trocar senha')}</button></span>
              {/if}
            </div>
          {/if}
          {#each outgoing[a.id] ?? [] as o (o.id)}
            {@const [head, text] = outText(o)}
            {@const decides = o.state === 'uncertain' || o.state === 'failed'}
            <div class="attn" class:quiet={!decides}>
              <p><b>{head}</b> {text}</p>
              {#if decides}
                <span><button class="rb" onclick={() => decide(a.id, o, true)}>{t('Reenviar')}</button>
                  <button class="tb" onclick={() => decide(a.id, o, false)}>{t('Descartar')}</button></span>
              {/if}
            </div>
          {/each}
          {#if messages[a.id]}<p class="note" class:bad={!messages[a.id].ok} role="status">{messages[a.id].text}</p>{/if}

          <div class="rw">
            <span class="rl">{t('Sincronização')}</span><span class="rv" role="status">{syncText(a)}</span>
            <button class="tb" disabled={a.syncing || !!progress[a.id]} onclick={() => syncNow(a.id)}>{t('Sincronizar')}</button>
          </div>
          {#if !a.pop3_uidl_reliable}<p class="note">{t('O servidor POP3 repete identificadores: nenhuma remoção remota será feita nesta conta.')}</p>{/if}

          {@render row(a, 'name', t('Seu nome'), a.settings.display_name || t('Só o endereço'), t('Editar'))}
          {#if editing(a, 'name') && form}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void save(); }}>
              <input class="fi" aria-label={t('Seu nome')} bind:value={form.display_name} maxlength="80" autocomplete="off" />
              {@render actions(t('Salvar'))}
            </form>
          {/if}

          {@render row(a, 'signature', t('Assinatura'), signatureSummary(a.settings), a.settings.signature || a.settings.signature_html ? t('Editar') : t('Criar'))}
          {#if editing(a, 'signature') && form}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void save(); }}>
              <SignatureEditor bind:this={signature} bind:form {id} />
              {@render actions(t('Salvar'))}
            </form>
          {/if}

          {@render row(a, 'password', t('Senha'), t('Guardada no cofre do sistema'), t('Trocar'))}
          {#if editing(a, 'password')}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void save(); }}>
              {#if usesGoogle(a.settings)}
                <AppPassword bind:password id="pw-{a.id}" label={t('Nova senha de app')} wrong={rejected !== null && rejected === password} />
              {:else}
                <input class="fi" type="password" aria-label={t('Nova senha')} placeholder={t('Nova senha')} bind:value={password} autocomplete="new-password" />
                <p class="help">{t('O MailFlow testa a senha antes de trocar.')}</p>
              {/if}
              {@render actions(t('Testar e trocar'), !password)}
            </form>
          {/if}

          {#if a.settings.incoming_protocol === 'imap'}
            {@render row(a, 'copy', t('Cópia do enviado'), t(COPY[a.settings.sent_copy], { device: device() }), t('Mudar'))}
            {#if editing(a, 'copy') && form}
              <form class="re" onsubmit={(e) => { e.preventDefault(); void save(); }}>
                <select class="fi" aria-label={t('Cópia do enviado')} bind:value={form.sent_copy}>
                  <option value="server_saves">{t('O provedor guarda sozinho (Gmail)')}</option>
                  <option value="append">{t('Guardar na pasta Enviados do servidor')}</option>
                  <option value="none">{t('Só neste {device}', { device: device() })}</option>
                </select>
                {@render actions(t('Salvar'))}
              </form>
            {/if}
          {/if}

          <!-- Só quando o servidor não diz qual é a pasta. -->
          {#each ROLES as [role, label] (role)}
            {@const at = folders[a.id]?.[role]}
            {#if folders[a.id] && (!at || at.chosen) && (at || folders[a.id].options.length)}
              {@render row(a, role, t(label), at ? known(at.label) : t('O servidor não informou a pasta'), at ? t('Mudar') : t('Indicar'))}
              {#if editing(a, role)}
                <form class="re" onsubmit={(e) => { e.preventDefault(); void saveFolder(role); }}>
                  <select class="fi" aria-label={t('Pasta de {label}', { label: t(label) })} bind:value={folder}>
                    <option value="">{t('Nenhuma')}</option>
                    {#if at}<option value={String(at.id)}>{known(at.label)}</option>{/if}
                    {#each folders[a.id].options as o (o.id)}<option value={String(o.id)}>{known(o.label)}</option>{/each}
                  </select>
                  <p class="help">{role === 'trash' ? t('As mensagens excluídas vão para esta pasta do servidor. Conversas que só estão nela saem da lista.') : t('As conversas arquivadas vão para esta pasta do servidor.')}</p>
                  {@render actions(t('Salvar'), folder === String(at?.id ?? ''))}
                </form>
              {/if}
            {/if}
          {/each}

          {@render row(a, 'keep', t('No servidor'), retentionText(keep), t('Mudar'))}
          {#if keep?.days != null && !editing(a, 'keep')}
            {@const why = keep.block ?? keep.error}
            {#if why}<div class="attn"><p><b>{t('Nada está saindo do servidor.')}</b> {retentionReason(why)}</p></div>{/if}
          {/if}
          {#if editing(a, 'keep') && keep}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void saveKeep(); }}>
              <select class="fi" aria-label={t('No servidor')} bind:value={term} onchange={() => (accepted = false)}>
                <option value="">{t('Guardar tudo no servidor (recomendado)')}</option>
                {#each TERMS as [d, label] (d)}<option value={String(d)} disabled={!!keep.block}>{t(label)}</option>{/each}
              </select>
              {#if keep.block}
                <p class="help">{t('Para poder remover: {reason}', { reason: retentionReason(keep.block) })}</p>
              {:else if term !== '' && Number(term) !== keep.days}
                <p class="help">{reachText(keep, Number(term))} {t('O prazo conta de quando a mensagem foi guardada aqui.')}</p>
                <p class="help">{t('Antes de cada remoção, o MailFlow abre a cópia no backup e confere. Não lidas, com estrela, rascunhos, Spam e Lixeira ficam no servidor.')}</p>
                <label class="ck"><input type="checkbox" bind:checked={accepted} /> <span>{t('Entendi: essas mensagens somem do celular e do site do provedor, e não há como desfazer.')} {Number(term) === 0 ? t('Elas ficam só aqui e no backup.') : t('Elas ficam aqui e no backup.')}</span></label>
              {/if}
              {@render actions(term === '' ? t('Salvar') : t('Ligar a remoção'), term === String(keep.days ?? '') || (term !== '' && (!accepted || !!keep.block)))}
            </form>
          {/if}

          {@render row(a, 'servers', t('Servidores'), t('{a} e {b}', { a: a.settings.incoming.host, b: a.settings.smtp.host }), t('Editar'))}
          {#if editing(a, 'servers') && form}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void save(); }}>
              <ServerFields bind:form {id} />
              {@render actions(t('Salvar'))}
            </form>
          {/if}

          <div class="af">
            <button class="tb" aria-expanded={editing(a, 'test')} onclick={() => start(a, 'test')}>{t('Enviar mensagem de teste')}</button>
            <button class="tb danger" onclick={() => remove(a)}>{t('Desconectar conta')}</button>
          </div>
          {#if editing(a, 'test')}
            <form class="re" onsubmit={(e) => { e.preventDefault(); void sendTest(a.id); }}>
              <input class="fi" aria-label={t('Para')} placeholder={t('Enviar o teste para')} bind:value={sendTo} autocomplete="off" spellcheck="false" />
              {@render actions(t('Enviar teste'), !sendTo.trim())}
            </form>
          {/if}
        </div>
      {/if}
    </section>
  {/each}

  {#if stored.length}
    <section class="kept" aria-label={t('Guardadas sem conta conectada')}>
      <h3>{t('Guardadas sem conta conectada')}</h3>
      <p class="help">{t('Tirar da lista esconde as conversas da lista e da busca. As mensagens continuam neste {device} e no backup.', { device: device() })}</p>
      {#if storedError}<p class="bad" role="alert">{storedError}</p>{/if}
      {#each stored as s (s.id)}
        {@const what = s.local ? t('Importadas') : s.email || s.name}
        <div class="rw">
          <span class="rl">{s.local ? t('Importadas') : t('Desconectada')}</span>
          <span class="rv">{s.local ? '' : `${what}, `}{count(s.messages, '1 mensagem', '{n} mensagens')}{s.on_list ? '' : `, ${t('fora da lista')}`}</span>
          <button class="tb" aria-label="{s.on_list ? t('Tirar da lista') : t('Mostrar na lista')}: {what}" onclick={() => setStored(s)}>{s.on_list ? t('Tirar da lista') : t('Mostrar na lista')}</button>
        </div>
      {/each}
    </section>
  {/if}
{/if}
