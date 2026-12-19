<script lang="ts">
  import { isPending } from './lib/calendar';
  import { onMount, tick } from 'svelte';
  import Slab from './components/Slab.svelte';
  import ConversationList from './components/ConversationList.svelte';
  import ListResizer, { LIST_COMPACT } from './components/ListResizer.svelte';
  import Timeline from './components/Timeline.svelte';
  import Agenda from './components/Agenda.svelte';
  import ContextPanel from './components/ContextPanel.svelte';
  import Settings from './components/Settings.svelte';
  import WindowControls from './components/WindowControls.svelte';
  import IsolatedView from './components/IsolatedView.svelte';
  import { listen } from '@tauri-apps/api/event';
  import { mark, runBench } from './lib/bench';
  import {
    accountsList,
    benchEnabled,
    conversationGet,
    datasetEnsure,
    errorMessage,
    folderCreate,
    folderRename,
    foldersList,
    invitesRange,
    settingsGet,
    settingsUpdate,
    selftestFinish,
    selftestInfo,
    EVENTS,
    MAIL_EVENTS,
    MAIL_CHANGE_EVENTS,
    mailAccounts,
    mailSync,
    type SelfTestInfo,
    type Account,
    type RecoveryReport,
    type ConversationSummary,
    type DatasetInfo,
    type Folder,
    type Settings as AppSettings,
    type SyncProgress,
    type IndexProgress,
    type ConversationsChanged,
  } from './lib/api';

  type View = 'conv' | 'agenda' | 'settings';

  let ready = $state(false);
  let fatal = $state<string | null>(null);
  let dataset = $state<DatasetInfo | null>(null);
  let settings = $state<AppSettings>({ theme: 'system', density: 'normal', rail_collapsed: false, context_open: false, list_width: 0 });
  let resizing = $state(false);
  let folders = $state<Folder[]>([]);
  let accounts = $state<Account[]>([]);
  let view = $state<View>('conv');
  /** Lista encolhida: só na tela de conversas; a agenda usa a largura padrão. */
  const listCompact = $derived(view === 'conv' && settings.list_width === LIST_COMPACT);
  /** Última largura antes de encolher (0 = padrão), para o botão de expandir. */
  let fullWidth = 0;
  $effect(() => {
    if (!resizing && settings.list_width !== LIST_COMPACT) fullWidth = settings.list_width;
  });
  let folderId = $state<number | null>(null);
  let wide = $state(false);
  let agendaMode = $state<'list' | 'month'>('list');
  let conversation = $state<ConversationSummary | null>(null);
  let focusMessageId = $state<number | null>(null);
  let pendingInvites = $state(0);
  let inviteVersion = $state(0);
  let recovery = $state<RecoveryReport | null>(null);
  let storageWarning = $state(false);
  let selftest = $state<SelfTestInfo | null>(null);
  /** Resumo das contas reais para a faixa e o indicador da barra lateral. */
  let mail = $state<{
    count: number;
    syncing: boolean;
    error: boolean;
    lastSync: number | null;
    progress: SyncProgress | null;
    index: IndexProgress | null;
  }>({
    count: 0,
    syncing: false,
    error: false,
    lastSync: null,
    progress: null,
    index: null,
  });

  async function loadMail() {
    try {
      const list = await mailAccounts();
      const syncing = list.some((a) => a.syncing);
      mail = {
        index: mail.index,
        progress: syncing ? mail.progress : null,
        count: list.length,
        syncing,
        error: list.some((a) => !!a.last_error || a.counts.uncertain > 0 || a.counts.failed > 0),
        lastSync: list.reduce<number | null>((m, a) => (a.last_sync_at && (!m || a.last_sync_at > m) ? a.last_sync_at : m), null),
      };
    } catch {
      /* indicador auxiliar */
    }
  }
  /** Botão do indicador: sincroniza todas as contas ativas agora. Erros de
   * cada conta ficam registrados nela e aparecem no indicador. */
  async function syncNow() {
    if (mail.syncing) return;
    mail.syncing = true;
    try {
      const list = (await mailAccounts()).filter((a) => a.enabled && !a.syncing);
      await Promise.allSettled(list.map((a) => mailSync(a.id)));
    } catch {
      /* lista indisponível: o indicador volta ao estado real abaixo */
    }
    await loadMail();
  }
  let frameLoaded = false;

  async function runSelftest(info: SelfTestInfo) {
    selftest = info;
    // Tempo para a fixture tentar tudo (inclui ações com atraso de 0,3–1 s).
    await new Promise((r) => setTimeout(r, 4000));
    await selftestFinish(frameLoaded);
  }

  let listRef = $state<ConversationList>();
  let timelineRef = $state<Timeline>();

  const folder = $derived(folders.find((f) => f.id === conversation?.folder_id));
  const account = $derived(accounts.find((a) => a.id === conversation?.account_id));

  $effect(() => {
    const root = document.documentElement;
    if (settings.theme === 'system') delete root.dataset.theme;
    else root.dataset.theme = settings.theme;
  });

  async function patchSettings(patch: Partial<AppSettings>) {
    const next = { ...settings, ...patch };
    settings = next;
    try {
      settings = await settingsUpdate(next);
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function refreshFolders() {
    folders = await foldersList();
  }

  async function refreshPending() {
    const now = Math.floor(Date.now() / 1000);
    const list = await invitesRange(now, now + 60 * 86400);
    pendingInvites = list.filter((i) => isPending(i, now)).length;
  }

  async function openConversation(id: number, messageId?: number) {
    try {
      const c = await conversationGet(id);
      conversation = c;
      focusMessageId = messageId ?? null;
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function createFolder(name: string, parentId: number | null): Promise<string | null> {
    try {
      await folderCreate(name, parentId);
      await refreshFolders();
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  async function renameFolder(id: number, name: string): Promise<string | null> {
    try {
      await folderRename(id, name);
      await refreshFolders();
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  }

  function nav(v: View, f: number | null) {
    view = v;
    folderId = f;
    if (v === 'conv') wide = false;
  }

  onMount(() => {
    const unlisten = [
      listen<RecoveryReport>(EVENTS.storageRecovered, (e) => (recovery = e.payload)),
      listen<string>(EVENTS.storageWarning, () => (storageWarning = true)),
      listen<SyncProgress>(MAIL_EVENTS.syncProgress, (e) => {
        mail.syncing = true;
        mail.progress = e.payload;
      }),
      listen(MAIL_EVENTS.syncDone, () => (mail.progress = null)),
      listen<IndexProgress>(MAIL_EVENTS.indexProgress, (e) => (mail.index = e.payload)),
      listen<ConversationsChanged>(MAIL_EVENTS.conversationsChanged, () => {
        mail.index = null;
        void conversationsChanged();
      }),
      ...MAIL_CHANGE_EVENTS.map((ev) => listen(ev, () => void loadMail())),
    ];
    void loadMail();
    void start();
    return () => unlisten.forEach((p) => p.then((f) => f()));
  });

  /** As conversas reais foram (re)montadas: recarrega o que a tela mostra. */
  async function conversationsChanged() {
    try {
      dataset = await datasetEnsure(-new Date().getTimezoneOffset());
      const [f, a] = await Promise.all([foldersList(), accountsList()]);
      folders = f;
      accounts = a;
      if (conversation) {
        try {
          conversation = await conversationGet(conversation.id);
        } catch {
          conversation = null;
        }
      }
      inviteVersion++;
      await refreshPending();
      await listRef?.reload();
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function start() {
    try {
      const st = await selftestInfo();
      if (st) return runSelftest(st);
      dataset = await datasetEnsure(-new Date().getTimezoneOffset());
      const [s, f, a] = await Promise.all([settingsGet(), foldersList(), accountsList()]);
      settings = s;
      folders = f;
      accounts = a;
      ready = true;
      await refreshPending();
      await tick();
      // Dois quadros: a primeira página da lista já foi pintada.
      await new Promise(requestAnimationFrame);
      await new Promise(requestAnimationFrame);
      if (await benchEnabled()) {
        await mark('ui_ready');
        void runBench({
          hasData: (dataset?.conversations ?? 0) > 0,
          scrollList: async (rows) => listRef?.scrollThrough(rows),
          // Conversa 1 é sempre a "Projeto Aurora" do gerador (a maior, 500 mensagens).
          openBigConversation: async () => {
            await openConversation(1);
            if (!conversation) return false;
            await tick();
            return true;
          },
          loadWholeConversation: async () => (timelineRef ? timelineRef.loadAll() : 0),
          search: async (text) => (listRef ? listRef.searchNow(text) : 0),
          agendaWide: async () => {
            view = 'agenda';
            agendaMode = 'month';
            await tick();
            wide = true;
          },
          backToConversations: async () => {
            wide = false;
            nav('conv', null);
            await tick();
          },
        });
      }
    } catch (e) {
      fatal = errorMessage(e);
    }
  }
</script>

{#if selftest}
  <main class="selftest">
    <p>Autoteste de isolamento ({selftest.mode}). A janela fecha sozinha.</p>
    <IsolatedView
      src={selftest.src}
      title="Conteúdo de teste"
      sandboxed={selftest.sandboxed}
      onload={() => (frameLoaded = true)}
    />
  </main>
{:else if fatal}
  <WindowControls />
  <main class="fatal">
    <h1>O MailFlow não conseguiu abrir os dados locais</h1>
    <p>{fatal}</p>
    <p>Feche o app e abra de novo. Se o erro continuar, apague a pasta de dados de desenvolvimento e o app recria os dados sintéticos.</p>
  </main>
{:else if ready}
  <div
    class="app"
    data-rail={settings.rail_collapsed ? 'on' : 'off'}
    data-ctx={settings.context_open && conversation && view === 'conv' ? 'on' : 'off'}
    data-view={view}
    data-density={settings.density}
  >
    {#if storageWarning}
      <div class="synthetic" role="alert">
        A verificação de integridade dos arquivos falhou. Nada foi apagado; feche e abra o MailFlow de novo.
      </div>
    {:else if dataset?.synthetic && mail.count > 0}
      <div class="synthetic" role="note">
        Organizando as conversas das contas reais. Até terminar, a lista mostra dados sintéticos.
      </div>
    {:else if dataset?.synthetic}
      <div class="synthetic" role="note">
        Dados sintéticos para avaliar desempenho. Nenhuma conta conectada; nada é enviado.
      </div>
    {:else}
      <div></div>
    {/if}
    <div
      class="cols"
      data-wide={wide && view === 'agenda' ? 'on' : 'off'}
      data-resizing={resizing ? 'on' : 'off'}
      data-list={listCompact ? 'compact' : 'full'}
      style:--lwu={settings.list_width > LIST_COMPACT ? `${settings.list_width}px` : null}
    >
      <Slab
        {folders}
        {view}
        {folderId}
        collapsed={settings.rail_collapsed}
        {pendingInvites}
        {mail}
        onnav={nav}
        ontoggle={() => patchSettings({ rail_collapsed: !settings.rail_collapsed })}
        oncreate={createFolder}
        onrename={renameFolder}
        onsync={syncNow}
      />

      {#if view === 'conv'}
        <ConversationList
          bind:this={listRef}
          {accounts}
          {folders}
          {folderId}
          density={settings.density}
          compact={listCompact}
          onexpand={() => patchSettings({ list_width: fullWidth })}
          selectedId={conversation?.id ?? null}
          onopen={openConversation}
          onfolder={(id) => nav('conv', id)}
        />
      {:else if view === 'settings'}
        <Settings {settings} onsettings={patchSettings} {recovery} accounts={mail.count} attention={mail.error} />
      {:else}
        <Agenda
          bind:mode={agendaMode}
          {wide}
          selectedConversation={conversation?.id ?? null}
          refreshKey={inviteVersion}
          onopen={(cid, mid) => openConversation(cid, mid)}
          onwide={(on) => (wide = on)}
        />
      {/if}

      {#if view !== 'settings' && !(wide && view === 'agenda')}
        <ListResizer
          width={settings.list_width}
          shrinkable={view === 'conv'}
          onresize={(w, dragging) => {
            resizing = dragging;
            settings.list_width = w;
          }}
          oncommit={(w) => {
            resizing = false;
            void patchSettings({ list_width: w });
          }}
        />
      {/if}

      {#if view === 'settings'}
        <!-- Configurações ocupam a área da lista e da conversa. -->
      {:else if conversation}
        <Timeline
          bind:this={timelineRef}
          {conversation}
          {focusMessageId}
          contextOpen={settings.context_open}
          ontogglectx={() => patchSettings({ context_open: !settings.context_open })}
          oninvite={() => {
            inviteVersion++;
            refreshPending();
          }}
        />
        {#if settings.context_open && view === 'conv'}
          <ContextPanel {conversation} {account} {folder} />
        {/if}
      {:else}
        <section class="conv" aria-label="Conversa">
          <div class="dragbar" data-drag></div>
          <div class="tl-empty">
            {dataset && dataset.conversations > 0
              ? 'Escolha uma conversa na lista.'
              : 'Nenhuma conversa ainda. Conecte uma conta em Configurações → Contas.'}
          </div>
        </section>
      {/if}
      <WindowControls />
    </div>
  </div>
{/if}
