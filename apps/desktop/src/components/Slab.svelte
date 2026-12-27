<script lang="ts">
  import { count, locale, number, t } from '../lib/i18n.svelte';
  import { MAX_DEPTH } from '../lib/folders';
  import Icon from '../lib/Icon.svelte';
  import Logo from '../lib/Logo.svelte';
  import type { Folder } from '../lib/api';
  import MessageMenu, { type MenuItem } from './MessageMenu.svelte';

  import { drag } from '../lib/drag.svelte';

  type View = 'conv' | 'contacts' | 'agenda' | 'settings';

  let {
    folders,
    view,
    folderId,
    collapsed,
    pendingInvites,
    unread,
    mail,
    onnav,
    onnew,
    ontoggle,
    oncreate,
    onrename,
    ondelete,
    onsync,
  }: {
    folders: Folder[];
    view: View;
    folderId: number | null;
    collapsed: boolean;
    pendingInvites: number;
    /** Conversas com mensagem não lida, em todas as contas. */
    unread: number;
    mail: {
      count: number;
      syncing: boolean;
      error: boolean;
      lastSync: number | null;
      progress: { mailbox_index: number; mailbox_count: number; downloaded: number; pending: number } | null;
      index: { stage: 'extract' | 'group' | 'search'; done: number; total: number } | null;
    };
    onnav: (view: View, folderId: number | null) => void;
    onnew: () => void;
    ontoggle: () => void;
    oncreate: (name: string, parentId: number | null) => Promise<string | null>;
    onrename: (id: number, name: string) => Promise<string | null>;
    ondelete: (f: Folder) => void;
    /** Verifica agora se chegaram e-mails novos em todas as contas. */
    onsync: () => void;
  } = $props();

  const syncText = $derived(
    mail.count === 0
      ? t('Sem contas conectadas')
      : mail.syncing
        ? t('Sincronizando…')
        : mail.index
          ? t('Organizando conversas…')
        : mail.error
          ? t('Conta precisa de atenção')
          : count(mail.count, '1 conta sincronizada', '{n} contas sincronizadas'),
  );
  /** Detalhe da sincronização em andamento: pasta atual e o que falta baixar. */
  const syncDetail = $derived(
    mail.syncing && mail.progress
      ? t('Pasta {x} de {total}: {done} baixadas, {left} restantes', { x: mail.progress.mailbox_index + 1, total: mail.progress.mailbox_count, done: number(mail.progress.downloaded), left: number(mail.progress.pending) })
      : mail.index
        ? mail.index.stage === 'extract'
          ? t('Lendo mensagens: {done} de {total}', { done: number(mail.index.done), total: number(mail.index.total) })
          : mail.index.stage === 'group'
            ? t('Agrupando conversas…')
            : t('Preparando a busca: {done} de {total}', { done: number(mail.index.done), total: number(mail.index.total) })
        : null,
  );
  const syncPct = $derived(
    !mail.syncing && mail.index
      ? mail.index.total > 0
        ? Math.min(100, Math.round((mail.index.done / mail.index.total) * 100))
        : 0
      : mail.progress && mail.progress.mailbox_count > 0
      ? Math.min(100, Math.round(((mail.progress.mailbox_index +
          (mail.progress.downloaded + mail.progress.pending > 0
            ? mail.progress.downloaded / (mail.progress.downloaded + mail.progress.pending)
            : 0)) / mail.progress.mailbox_count) * 100))
      : 0,
  );
  const syncTitle = $derived(
    mail.lastSync
      ? t('Última sincronização: {x}', { x: new Date(mail.lastSync * 1000).toLocaleString(locale(), { dateStyle: 'short', timeStyle: 'short' }) })
      : t('Nenhuma sincronização concluída'),
  );

  /** Onde a pasta nova nasce: `null` na raiz, `undefined` quando não está criando. */
  let creatingIn = $state<number | null | undefined>(undefined);
  let newName = $state('');
  let renamingId = $state<number | null>(null);
  let renameValue = $state('');
  let error = $state<string | null>(null);

  const roots = $derived(folders.filter((f) => f.parent_id === null));
  const childrenOf = (id: number) => folders.filter((f) => f.parent_id === id);

  /** A mensagem do núcleo sem o prefixo técnico. */
  const plain = (e: string) => e.replace(/^entrada inválida: /, '').replace(t('Entrada inválida: {x}', { x: '' }), '').replace(/^./, (c) => c.toUpperCase());

  let rowMenu = $state.raw<{ f: Folder; depth: number; anchor: HTMLElement; at: { x: number; y: number } | null } | null>(null);
  const rowItems = (f: Folder, depth: number): MenuItem[] => [
    { label: t('Renomear'), hint: 'F2', run: () => startRename(f) },
    ...(depth < MAX_DEPTH ? [{ label: t('Criar subpasta'), run: () => startCreate(f.id) }] : []),
    { group: '', label: t('Excluir pasta'), title: t('As conversas continuam na lista'), run: () => ondelete(f) },
  ];

  function focus(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  async function submitCreate() {
    if (creatingIn === undefined) return;
    const err = await oncreate(newName, creatingIn);
    if (err) {
      error = plain(err);
      return;
    }
    creatingIn = undefined;
    newName = '';
    error = null;
  }

  function startCreate(parent: number | null) {
    creatingIn = parent;
    renamingId = null;
    newName = '';
    error = null;
  }

  async function submitRename() {
    if (renamingId === null) return;
    const err = await onrename(renamingId, renameValue);
    if (err) {
      error = plain(err);
      return;
    }
    renamingId = null;
    error = null;
  }

  function cancel() {
    creatingIn = undefined;
    renamingId = null;
    error = null;
  }

  function startRename(f: Folder) {
    renamingId = f.id;
    renameValue = f.name;
    error = null;
  }
</script>

{#snippet createField()}
  <div class="field">
    <input
      aria-label={creatingIn === null ? t('Nome da nova pasta') : t('Nome da nova subpasta')}
      placeholder={creatingIn === null ? t('Nome da pasta') : t('Nome da subpasta')}
      bind:value={newName}
      maxlength="80"
      use:focus
      oninput={() => (error = null)}
      onkeydown={(e) => {
        if (e.key === 'Enter') submitCreate();
        if (e.key === 'Escape') cancel();
      }}
      onblur={() => !newName.trim() && cancel()}
    />
  </div>
  {#if error}<div class="err" role="alert">{error}</div>{/if}
{/snippet}

{#snippet folderRow(f: Folder, depth: number)}
  {#if renamingId === f.id}
    <div class="field">
      <input
        aria-label={t('Novo nome da pasta')}
        bind:value={renameValue}
        maxlength="80"
        use:focus
        oninput={() => (error = null)}
        onkeydown={(e) => {
          if (e.key === 'Enter') submitRename();
          if (e.key === 'Escape') cancel();
        }}
        onblur={cancel}
      />
    </div>
  {:else}
    <div class="frow">
    <button
      class="nav"
      class:on={view === 'conv' && folderId === f.id}
      class:drop={drag.active && drag.over === f.id}
      data-folder={f.kind === 'local' ? f.id : undefined}
      title={f.kind === 'imap' ? t('{name} (pasta do servidor)', { name: f.name }) : t('{name}. Botão direito: renomear, criar subpasta ou excluir', { name: f.name })}
      onclick={() => onnav('conv', f.id)}
      ondblclick={() => f.kind === 'local' && startRename(f)}
      onkeydown={(e) => {
        if (f.kind !== 'local') return;
        if (e.key === 'F2') startRename(f);
        if (e.key === 'Delete') ondelete(f);
      }}
      oncontextmenu={(e) => {
        if (f.kind !== 'local') return;
        e.preventDefault();
        rowMenu = { f, depth, anchor: e.currentTarget, at: e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : null };
      }}
    >
      <Icon name="fold" /><span class="lbl">{f.name}</span>
      {#if f.kind === 'imap'}<small class="tag" title={t('Pasta que existe no servidor IMAP')}>IMAP</small>{/if}
    </button>
    {#if f.kind === 'local'}
      <button class="ib" title={t('Opções da pasta {name}', { name: f.name })} aria-label={t('Opções da pasta {name}', { name: f.name })} aria-haspopup="menu" onclick={(e) => (rowMenu = { f, depth, anchor: e.currentTarget, at: null })}><Icon name="more" size={16} /></button>
    {/if}
    </div>
  {/if}
  {#each childrenOf(f.id) as child (child.id)}
    <div class="sub">{@render folderRow(child, depth + 1)}</div>
  {/each}
  {#if creatingIn === f.id}<div class="sub">{@render createField()}</div>{/if}
{/snippet}

<nav class="slab" aria-label={t('Navegação principal')}>
  <div class="brand">
    <Logo size={30} />
    <span class="lbl">MailFlow</span>
    <button class="ib" title={collapsed ? t('Expandir barra lateral') : t('Recolher barra lateral')} onclick={ontoggle}>
      <Icon name="side" />
    </button>
  </div>

  <button class="new" title={mail.count ? t('Escrever uma mensagem nova') : t('Conecte uma conta para escrever')} disabled={!mail.count} onclick={onnew}>
    <Icon name="plus" /><span class="lbl">{t('Nova conversa')}</span>
  </button>

  <button class="nav" class:on={view === 'conv' && folderId === null} title={t('Conversas')} onclick={() => onnav('conv', null)}>
    <Icon name="chat" /><span class="lbl">{t('Conversas')}</span>
    {#if unread > 0}
      {@const label = count(unread, '1 conversa não lida', '{n} conversas não lidas')}
      <small class="count" title={label} aria-label={label}>{unread > 999 ? '999+' : unread}</small>
    {/if}
  </button>
  <button class="nav" class:on={view === 'contacts'} title={t('Contatos')} onclick={() => onnav('contacts', null)}>
    <Icon name="user" /><span class="lbl">{t('Contatos')}</span>
  </button>
  <button class="nav" class:on={view === 'agenda'} title={t('Agenda')} onclick={() => onnav('agenda', null)}>
    <Icon name="cal" /><span class="lbl">{t('Agenda')}</span>
    {#if pendingInvites > 0}
      <small class="count" aria-label={t('{pendingInvites} convites sem resposta', { pendingInvites })}>{pendingInvites}</small>
    {/if}
  </button>
  {#if collapsed}
    <button class="nav" class:on={view === 'conv' && folderId !== null} title={t('Pastas')} onclick={ontoggle}><Icon name="fold" /></button>
  {/if}

  <div class="grp">
    <span>{t('Pastas')}</span>
    <button class="ib" title={t('Criar pasta')} onclick={() => startCreate(null)}><Icon name="plus" /></button>
  </div>
  <div class="folders">
    {#each roots as f (f.id)}{@render folderRow(f, 1)}{/each}
    {#if creatingIn === null}{@render createField()}{/if}
    {#if error && creatingIn === undefined}<div class="err" role="alert">{error}</div>{/if}
  </div>

  <div class="spacer"></div>
  <button class="nav" class:on={view === 'settings'} title={t('Configurações')} onclick={() => onnav('settings', null)}>
    <Icon name="gear" /><span class="lbl">{t('Configurações')}</span>
  </button>
  <div
    class="sync"
    role="status"
    class:idle={mail.count > 0 && !mail.syncing && !mail.index && !mail.error}
    title={syncDetail ? `${syncText} ${syncDetail}` : syncTitle}
  >
    <i></i><span>{syncText}</span>
    {#if mail.count > 0}
      <button
        class="ib refresh"
        title={mail.syncing ? t('Sincronizando…') : t('Verificar novos e-mails. {syncTitle}', { syncTitle })}
        aria-label={t('Verificar novos e-mails')}
        disabled={mail.syncing}
        onclick={onsync}
      ><Icon name="sync" size={16} /></button>
    {/if}
    {#if syncDetail}
      <small>{syncDetail}</small>
      <b class="bar" aria-hidden="true"><b style:width="{syncPct}%"></b></b>
    {/if}
  </div>
  {#if rowMenu}
    {#key rowMenu}
      <MessageMenu anchor={rowMenu.anchor} at={rowMenu.at} items={rowItems(rowMenu.f, rowMenu.depth)} label={t('Opções da pasta')} onclose={() => (rowMenu = null)} />
    {/key}
  {/if}
</nav>
