<script lang="ts">
  import { count, type Key, known, lang, marker, setLanguage, t } from './lib/i18n.svelte';
  import { folderTree, isInside } from './lib/folders';
  import { isPending } from './lib/calendar';
  import { onMount, tick, untrack } from 'svelte';
  import Icon from './lib/Icon.svelte';
  import Slab from './components/Slab.svelte';
  import ConversationList from './components/ConversationList.svelte';
  import ListResizer, { LIST_COMPACT } from './components/ListResizer.svelte';
  import Timeline from './components/Timeline.svelte';
  import Contacts from './components/Contacts.svelte';
  import NewMessage from './components/NewMessage.svelte';
  import MessageMenu, { type MenuItem } from './components/MessageMenu.svelte';
  import { drag } from './lib/drag.svelte';
  import { formatAddress } from './lib/compose';
  import Agenda from './components/Agenda.svelte';
  import ContextPanel from './components/ContextPanel.svelte';
  import Settings from './components/Settings.svelte';
  import WindowControls from './components/WindowControls.svelte';
  import IsolatedView from './components/IsolatedView.svelte';
  import { listen } from '@tauri-apps/api/event';
  import { ask } from './lib/ask';
  import { mark, runBench, runEndurance, type BenchHooks } from './lib/bench';
  import {
    ALL_CONVERSATIONS,
    accountsList,
    benchMode,
    conversationGet,
    conversationUpdate,
    conversationsAction,
    conversationsActionUndo,
    conversationsUpdate,
    draftGet,
    datasetEnsure,
    errorMessage,
    folderCreate,
    folderRename,
    folderDelete,
    moveTargets,
    type FolderChoice,
    foldersList,
    invitesRange,
    unreadConversations,
    conversationAction,
    conversationActionUndo,
    messageTrash,
    mailErrorText,
    type ActionsDone,
    type ConversationAction,
    settingsGet,
    settingsUpdate,
    selftestFinish,
    selftestInfo,
    EVENTS,
    MAIL_EVENTS,
    MAIL_CHANGE_EVENTS,
    mailAccounts,
    mailSync,
    exportRun,
    type SelfTestInfo,
    type Account,
    type ConversationPatch,
    type Draft,
    type DraftSummary,
    type RecoveryReport,
    type ConversationSummary,
    type DatasetInfo,
    type Folder,
    type ListView,
    type Settings as AppSettings,
    type SyncProgress,
    type IndexProgress,
    type ConversationsChanged,
  } from './lib/api';
  import { exportSummary } from './lib/retention';
  import { ANDROID } from './lib/platform';
  import { flushDrafts } from './lib/drafts.svelte';

  type View = 'conv' | 'contacts' | 'agenda' | 'settings';

  let ready = $state(false);
  let fatal = $state<string | null>(null);
  let dataset = $state<DatasetInfo | null>(null);
  let settings = $state<AppSettings>({ theme: 'system', palette: 'cobalt', language: 'system', lang: lang(), density: 'normal', rail_collapsed: false, context_open: false, list_width: 0, list: ALL_CONVERSATIONS, check_updates: false });
  let resizing = $state(false);
  let folders = $state<Folder[]>([]);
  let accounts = $state<Account[]>([]);
  let view = $state<View>('conv');
  /** Lista encolhida: só na tela de conversas; a agenda usa a largura padrão. */
  const listCompact = $derived(!ANDROID && view === 'conv' && settings.list_width === LIST_COMPACT);
  /** Última largura antes de encolher (0 = padrão), para o botão de expandir. */
  let fullWidth = 0;
  $effect(() => {
    if (!resizing && settings.list_width !== LIST_COMPACT) fullWidth = settings.list_width;
  });
  const folderId = $derived(settings.list.folder_id);
  let wide = $state(false);
  let agendaMode = $state<'list' | 'month'>('list');
  let conversation = $state<ConversationSummary | null>(null);
  let focusMessageId = $state<number | null>(null);
  let pendingInvites = $state(0);
  let unread = $state(0);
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
  /** Mensagem nova aberta no lugar da conversa. */
  let writing = $state.raw<{ draft: Draft | null; to: string } | null>(null);

  function write(to = '', draft: Draft | null = null) {
    writing = { to, draft };
    if (view !== 'conv' && view !== 'contacts') nav('conv', null);
    else if (view === 'contacts') view = 'conv';
  }

  async function openDraft(d: DraftSummary) {
    if (d.conversation_id !== null) return openConversation(d.conversation_id);
    try {
      const full = await draftGet(d.id);
      if (full) write('', full);
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  let toast = $state.raw<{ text: string; undo?: () => void } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function notify(text: string, undo?: () => void) {
    clearTimeout(toastTimer);
    toast = { text, undo };
    toastTimer = setTimeout(() => (toast = null), 7000);
  }

  /** Muda a conversa só neste computador; `what` vira o aviso com Desfazer. */
  async function updateConversation(c: ConversationSummary, patch: ConversationPatch, what?: string) {
    const before: ConversationPatch = { pinned: c.pinned, follow_up: c.follow_up, folder_id: c.folder_id };
    try {
      const r = await conversationUpdate(c.id, patch);
      listRef?.patch(r);
      // Atualiza os campos no lugar: trocar o objeto recarregaria a conversa.
      if (conversation?.id === r.id) Object.assign(conversation, r);
      if (patch.folder_id !== undefined) void refreshFolders();
      if (what) notify(what, () => void updateConversation(r, before));
      else toast = null;
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  const ACTION_NOTICE: Record<ConversationAction, Key> = {
    read: 'Marcada como lida.',
    unread: 'Marcada como não lida.',
    archive: 'Conversa arquivada. Ela volta quando chegar mensagem nova.',
    trash: 'Conversa excluída: vai para a Lixeira do servidor.',
    restore: 'A conversa vai voltar para a lista.',
    star: 'Marcada com estrela.',
    unstar: 'Estrela retirada.',
    move: 'Conversa movida no servidor.',
  };

  /** Muda a conversa também no servidor. Mover pode ser desfeito enquanto espera. */
  async function serverAction(c: ConversationSummary, action: ConversationAction, mailboxId: number | null = null) {
    try {
      const q = await conversationAction(c.id, action, mailboxId);
      if ((action === 'trash' || action === 'archive') && conversation?.id === c.id) conversation = null;
      else if (conversation?.id === c.id) Object.assign(conversation, await conversationGet(c.id));
      const undo = action === 'archive' || action === 'trash' || action === 'move';
      notify(t(ACTION_NOTICE[action]), undo ? () => void undoServerAction(q.batch, action === 'archive' ? c.id : null) : undefined);
      await Promise.all([refreshPending(), listRef?.refresh()]);
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  async function deleteMessage(id: number) {
    try {
      const q = await messageTrash(id);
      if (conversation?.msg_count === 1) {
        conversation = null;
        void listRef?.reload();
      }
      notify(t('Mensagem excluída: vai para a Lixeira do servidor.'), () => void undoServerAction(q.batch, null));
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  /** Abrir a conversa marca como lida, aqui e no servidor. Sem aviso: conta
   * POP3 ou mensagem importada não tem o que marcar lá. */
  async function markRead(c: ConversationSummary) {
    if (c.unread === 0 || dataset?.synthetic) return;
    try {
      await conversationAction(c.id, 'read');
      const r = await conversationGet(c.id);
      if (conversation?.id === r.id) Object.assign(conversation, r);
      listRef?.patch(r, false);
      unread = await unreadConversations();
    } catch (e) {
      console.warn(errorMessage(e));
    }
  }

  async function undoServerAction(batch: number | null, archived: number | null) {
    try {
      notify((await conversationActionUndo(batch, archived)) ? t('Desfeito.') : t('Já foi ao servidor. Para trazer de volta, abra a pasta em "Pastas do servidor".'));
    } catch (e) {
      notify(errorMessage(e));
      return;
    }
    if (batch === null) await Promise.all([refreshPending(), listRef?.refresh()]);
  }

  const BULK_NOTICE: Record<Exclude<ConversationAction, 'move'>, Key> = {
    read: '{n} conversas marcadas como lidas.',
    unread: '{n} conversas marcadas como não lidas.',
    archive: '{n} conversas arquivadas.',
    trash: '{n} conversas excluídas: vão para a Lixeira do servidor.',
    restore: '{n} conversas vão voltar para a lista.',
    star: '{n} conversas marcadas com estrela.',
    unstar: 'Estrela retirada de {n} conversas.',
  };

  /** A mesma ação nas conversas selecionadas. Falso: nada foi feito. */
  async function bulkAction(ids: number[], action: ConversationAction): Promise<boolean> {
    if (action === 'move') return false;
    if (action === 'trash' && ids.length > 1 && !(await ask(`${count(ids.length, 'Excluir {n} conversas?', 'Excluir {n} conversas?')}\n\n${t('Elas vão para a Lixeira do servidor.')}`, 'Excluir', true))) return false;
    try {
      const q = await conversationsAction(ids, action);
      const flag = action === 'read' || action === 'unread' || action === 'star' || action === 'unstar';
      if (q.done === 0) {
        notify(flag || !q.error ? t('Nada para mudar nas conversas selecionadas.') : known(q.error));
        return false;
      }
      if (conversation && ids.includes(conversation.id)) {
        if (action === 'trash' || action === 'archive') conversation = null;
        else Object.assign(conversation, await conversationGet(conversation.id));
      }
      const text = count(q.done, ACTION_NOTICE[action], BULK_NOTICE[action]);
      const left = !flag && q.skipped > 0 ? ` ${count(q.skipped, '1 não mudou: {why}', '{n} não mudaram: {why}', { why: known(q.error ?? '') })}` : '';
      notify(text + left, action === 'archive' || action === 'trash' ? () => void undoBulk(q.batches, q.archived) : undefined);
      await Promise.all([refreshPending(), listRef?.refresh()]);
      return true;
    } catch (e) {
      notify(errorMessage(e));
      return false;
    }
  }

  async function undoBulk(batches: number[], archived: number[]) {
    try {
      notify((await conversationsActionUndo(batches, archived)) === 0 ? t('Desfeito.') : t('Já foi ao servidor. Para trazer de volta, abra a pasta em "Pastas do servidor".'));
      await Promise.all([refreshPending(), listRef?.refresh()]);
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  async function bulkUpdate(ids: number[], patch: ConversationPatch, text: string, done: () => void) {
    try {
      await conversationsUpdate(ids, patch);
      done();
      if (conversation && ids.includes(conversation.id)) Object.assign(conversation, await conversationGet(conversation.id));
      notify(text);
      await Promise.all([refreshFolders(), listRef?.refresh()]);
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  function bulkMenu(ids: number[], done: () => void): MenuItem[] {
    const server = async (a: ConversationAction) => {
      if (await bulkAction(ids, a)) done();
    };
    const here = (patch: ConversationPatch, text: string) => void bulkUpdate(ids, patch, text, done);
    return [
      { label: t('Marcar com estrela'), title: t('A estrela aparece também nos outros programas'), run: () => void server('star') },
      { label: t('Tirar estrela'), run: () => void server('unstar') },
      { group: '', label: t('Fixar'), run: () => here({ pinned: true }, count(ids.length, 'Conversa fixada.', '{n} conversas fixadas.')) },
      { label: t('Desafixar'), run: () => here({ pinned: false }, count(ids.length, 'Conversa desafixada.', '{n} conversas desafixadas.')) },
      { label: t('Acompanhar'), run: () => here({ follow_up: true }, count(ids.length, 'Você está acompanhando esta conversa.', 'Você está acompanhando {n} conversas.')) },
      { label: t('Parar de acompanhar'), run: () => here({ follow_up: false }, t('Você parou de acompanhar.')) },
      ...folderTree(folders).filter((n) => n.folder.kind === 'local').map(({ folder: f, path }, i): MenuItem => ({
        group: i === 0 ? t('Mover para') : undefined,
        label: path,
        run: () => here({ folder_id: f.id }, count(ids.length, 'Movida para {name}.', '{n} conversas movidas para {name}.', { name: f.name })),
      })),
      { label: t('Tirar da pasta'), run: () => here({ folder_id: null }, count(ids.length, 'Tirada da pasta.', '{n} conversas tiradas da pasta.')) },
    ];
  }

  function moveConversation(c: ConversationSummary, id: number | null) {
    if (c.folder_id === id) return;
    const name = folders.find((f) => f.id === id)?.name;
    void updateConversation(c, { folder_id: id }, name ? t('Movida para {name}.', { name }) : t('Tirada da pasta.'));
  }

  /** Escolha da pasta do servidor para onde vai a conversa. */
  let serverMove = $state.raw<{ c: ConversationSummary; options: FolderChoice[] } | null>(null);

  async function pickServerFolder(c: ConversationSummary) {
    try {
      const options = await moveTargets(c.id);
      if (options.length === 0) notify(t('Esta conversa não tem outra pasta do servidor para onde ir.'));
      else serverMove = { c, options };
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  function serverItems(c: ConversationSummary): MenuItem[] {
    const role = view === 'conv' ? (listRef?.place() ?? null) : null;
    const out = role === 'trash' || role === 'junk' || role === 'archived';
    const items: MenuItem[] = [
      c.unread > 0
        ? { label: t('Marcar como lida'), run: () => void serverAction(c, 'read') }
        : { label: t('Marcar como não lida'), run: () => void serverAction(c, 'unread') },
      out
        ? { label: t('Voltar para a lista'), run: () => void serverAction(c, 'restore') }
        : { label: t('Arquivar'), title: t('Tira da lista e da Caixa de entrada do servidor'), run: () => void serverAction(c, 'archive') },
    ];
    items.push(c.starred
      ? { label: t('Tirar estrela'), run: () => void serverAction(c, 'unstar') }
      : { label: t('Marcar com estrela'), title: t('A estrela aparece também nos outros programas'), run: () => void serverAction(c, 'star') });
    if (!out) items.push({ label: t('Mover no servidor…'), title: t('Para uma pasta ou marcador da conta de e-mail'), run: () => void pickServerFolder(c) });
    if (role !== 'trash') items.push({ label: t('Excluir conversa'), title: t('Vai para a Lixeira do servidor'), run: () => void serverAction(c, 'trash') });
    items[0].group = '';
    return items;
  }

  async function exportConversation(id: number) {
    try {
      const r = await exportRun({ kind: 'conversation', id });
      if (r) notify(exportSummary(r).text);
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  function conversationMenu(c: ConversationSummary): MenuItem[] {
    const local = folderTree(folders).filter((n) => n.folder.kind === 'local');
    return [
      { label: c.pinned ? t('Desafixar') : t('Fixar'), run: () => void updateConversation(c, { pinned: !c.pinned }, c.pinned ? t('Conversa desafixada.') : t('Conversa fixada.')) },
      {
        label: c.follow_up ? t('Parar de acompanhar') : t('Acompanhar'),
        run: () => void updateConversation(c, { follow_up: !c.follow_up }, c.follow_up ? t('Você parou de acompanhar.') : t('Você está acompanhando esta conversa.')),
      },
      ...(dataset?.synthetic ? [] : [...serverItems(c), { label: t('Exportar conversa'), title: t('Copia os e-mails originais (.eml) para uma pasta'), run: () => void exportConversation(c.id) }]),
      ...local.map(({ folder: f, path }, i): MenuItem => ({
        group: i === 0 ? t('Mover para') : undefined,
        label: path,
        checked: c.folder_id === f.id,
        run: () => moveConversation(c, f.id),
      })),
      ...(c.folder_id === null ? [] : [{ label: t('Tirar da pasta'), run: () => moveConversation(c, null) }]),
    ];
  }

  let frameLoaded = false;

  async function runSelftest(info: SelfTestInfo) {
    selftest = info;
    // Tempo para a fixture tentar tudo (inclui ações com atraso de 0,3–1 s).
    await new Promise((r) => setTimeout(r, 4000));
    await selftestFinish(frameLoaded);
  }

  let listRef = $state<ConversationList>();
  let selecting = $state(false);
  let timelineRef = $state<Timeline>();

  const folder = $derived(folders.find((f) => f.id === conversation?.folder_id));
  const account = $derived(accounts.find((a) => a.id === conversation?.account_id));

  $effect(() => {
    const root = document.documentElement;
    if (settings.theme === 'system') delete root.dataset.theme;
    else root.dataset.theme = settings.theme;
    root.dataset.palette = settings.palette;
  });

  // Troca de idioma: a tela muda na hora; o backend guarda o idioma em uso.
  $effect(() => {
    const choice = settings.language;
    if (!ready) return;
    void setLanguage(choice).then((l) => {
      if (l !== settings.lang) void patchSettings({ lang: l });
    });
  });

  let settingsSeq = 0;
  const setList = (patch: Partial<ListView>) => patchSettings({ list: { ...settings.list, ...patch } });

  async function patchSettings(patch: Partial<AppSettings>) {
    const next = { ...settings, ...patch };
    const n = ++settingsSeq;
    settings = next;
    try {
      const saved = await settingsUpdate(next);
      // Uma escolha mais nova já está na tela: a resposta desta não a desfaz.
      if (n === settingsSeq) settings = saved;
    } catch (e) {
      console.error(errorMessage(e));
    }
  }

  async function refreshFolders() {
    folders = await foldersList();
  }

  async function refreshPending() {
    unread = await unreadConversations();
    const now = Math.floor(Date.now() / 1000);
    const list = await invitesRange(now, now + 60 * 86400);
    pendingInvites = list.filter((i) => isPending(i, now)).length;
  }

  async function openConversation(id: number, messageId?: number) {
    try {
      const c = await conversationGet(id);
      writing = null;
      conversation = c;
      focusMessageId = messageId ?? null;
      void markRead(c);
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

  async function deleteFolder(f: Folder) {
    const inside = folderTree(folders).filter((n) => n.folder.id !== f.id && isInside(folders, n.folder.id, f.id)).length;
    if (!(await ask(
      `${inside === 0 ? t('Excluir a pasta "{name}"?', { name: f.name }) : count(inside, 'Excluir a pasta "{name}" e a subpasta dela?', 'Excluir a pasta "{name}" e as {n} subpastas dela?', { name: f.name })} ${t('As conversas não são apagadas: continuam em Conversas, sem pasta.')}`,
      'Excluir',
      true,
    ))) return;
    try {
      if (isInside(folders, folderId, f.id)) await setList({ folder_id: null });
      await folderDelete(f.id);
      await refreshFolders();
      if (conversation) Object.assign(conversation, await conversationGet(conversation.id));
      await listRef?.reload();
      notify(t('Pasta excluída. As conversas continuam na lista.'));
    } catch (e) {
      notify(errorMessage(e));
    }
  }

  // Android: uma coluna só. A lista ocupa a tela; conversa, mensagem nova e
  // contato abrem por cima, e o botão Voltar do sistema fecha o que está aberto.
  let drawer = $state(false);
  let contactOpen = $state(false);
  let contactsRef = $state<{ close: () => void }>();
  let settingsOpen = $state(false);
  let settingsRef = $state<{ close: () => void }>();
  const detail = $derived(
    (view === 'conv' && (!!writing || !!conversation)) || (view === 'agenda' && !!conversation) || (view === 'contacts' && contactOpen) || (view === 'settings' && settingsOpen),
  );
  const layer = $derived(ANDROID && (drawer || detail || selecting));
  let pushed = false;
  function track() {
    if (layer === pushed) return;
    pushed = layer;
    if (layer) history.pushState(null, '');
    else history.back();
  }
  $effect(() => {
    void layer;
    untrack(track);
  });
  async function onpopstate() {
    if (!pushed) return;
    pushed = false;
    if (drawer) drawer = false;
    else if (selecting && !detail) selecting = false;
    else {
      await flushDrafts().catch(() => {});
      if (view === 'contacts') contactsRef?.close();
      else if (view === 'settings') settingsRef?.close();
      else if (writing) writing = null;
      else conversation = null;
    }
    await tick();
    track();
  }

  function nav(v: View, f: number | null) {
    drawer = false;
    settingsOpen = false;
    // Voltar de outra tela mantém o que a lista mostrava. Dentro de Conversas,
    // o botão volta a todas as pastas; o filtro continua.
    if (v === 'conv' && (f !== null || view === 'conv')) {
      listRef?.leaveDrafts();
      if (settings.list.folder_id !== f || settings.list.mailbox_id !== null) void setList({ folder_id: f, mailbox_id: null });
    }
    view = v;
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
      listen<string>('update_available', (e) => notify(t('O MailFlow {payload} está disponível. Veja em Configurações, Sobre.', { payload: e.payload }))),
      listen(MAIL_EVENTS.syncDone, () => (mail.progress = null)),
      listen<IndexProgress>(MAIL_EVENTS.indexProgress, (e) => (mail.index = e.payload)),
      listen<ConversationsChanged>(MAIL_EVENTS.conversationsChanged, () => {
        mail.index = null;
        void conversationsChanged();
      }),
      listen<ActionsDone>(MAIL_EVENTS.actionsDone, (e) => {
        const { error, report } = e.payload;
        if (report.failed > 0) notify(t('O servidor não fez a mudança. {mailErrorText}', { mailErrorText: mailErrorText(error) }));
        else if (error) notify(t('A mudança será tentada de novo. {mailErrorText}', { mailErrorText: mailErrorText(error) }));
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
          const c = await conversationGet(conversation.id);
          const grew = c.last_at > conversation.last_at;
          // Só marcas ou título: atualiza no lugar, sem recarregar a leitura.
          if (!grew && c.msg_count === conversation.msg_count) Object.assign(conversation, c);
          else conversation = c;
          // Chegou com a conversa aberta e a janela em uso: já foi vista.
          if (grew && document.hasFocus()) void markRead(c);
        } catch {
          conversation = null;
        }
      }
      inviteVersion++;
      await refreshPending();
      await listRef?.refresh();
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
      const benchRest = await benchMode();
      if (benchRest !== null) {
        await mark('ui_ready');
        const hooks: BenchHooks = {
          hasData: (dataset?.conversations ?? 0) > 0,
          scrollList: async (rows) => listRef?.scrollThrough(rows),
          scrollStep: (px) => listRef?.scrollStep(px),
          setAgendaWide: (w) => (wide = w),
          // Conversa 1 é sempre a "Projeto Aurora" do gerador (a maior, 500 mensagens).
          openConversation: async (id) => {
            conversation = null;
            await openConversation(id);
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
        };
        void (benchRest > 0 ? runEndurance(hooks, benchRest) : runBench(hooks));
      }
    } catch (e) {
      fatal = errorMessage(e);
    }
  }
</script>

<svelte:window onpopstate={ANDROID ? onpopstate : undefined} />

{#if selftest}
  <main class="selftest">
    <p>{t('Autoteste de isolamento ({mode}). A janela fecha sozinha.', { mode: selftest.mode })}</p>
    <IsolatedView
      src={selftest.src}
      title={t('Conteúdo de teste')}
      sandboxed={selftest.sandboxed}
      onload={() => (frameLoaded = true)}
    />
  </main>
{:else if fatal}
  {#if !ANDROID}<WindowControls />{/if}
  <main class="fatal">
    <h1>{t('O MailFlow não conseguiu abrir os dados locais')}</h1>
    <p>{fatal}</p>
    <p>{t('Nada foi apagado. Feche o app e abra de novo. Se o erro continuar, não apague a pasta de dados: suas mensagens estão nela.')}</p>
  </main>
{:else if ready}
  <div
    class="app"
    data-rail={settings.rail_collapsed && !ANDROID ? 'on' : 'off'}
    data-ctx={!ANDROID && settings.context_open && conversation && view === 'conv' && !writing ? 'on' : 'off'}
    data-view={view}
    data-density={settings.density}
    data-android={ANDROID ? '' : undefined}
    data-pane={detail ? 'detail' : 'list'}
    data-drawer={drawer ? 'on' : 'off'}
  >
    {#if storageWarning}
      <div class="synthetic" role="alert"> {t('A verificação de integridade dos arquivos falhou. Nada foi apagado; feche e abra o MailFlow de novo.')} </div>
    {:else if dataset?.synthetic && mail.count > 0}
      <div class="synthetic" role="status"> {t('Organizando as conversas das contas reais. Até terminar, a lista mostra dados sintéticos.')} </div>
    {:else if dataset?.synthetic}
      <div class="synthetic" role="status"> {t('Dados sintéticos para avaliar desempenho. Nenhuma conta conectada; nada é enviado.')} </div>
    {:else}
      <div></div>
    {/if}
    <div
      class="cols"
      data-dragging={drag.active ? 'on' : 'off'}
      data-wide={wide && view === 'agenda' ? 'on' : 'off'}
      data-resizing={resizing ? 'on' : 'off'}
      data-list={listCompact ? 'compact' : 'full'}
      style:--lwu={settings.list_width > LIST_COMPACT ? `${settings.list_width}px` : null}
    >
      <Slab
        {folders}
        {view}
        {folderId}
        collapsed={settings.rail_collapsed && !ANDROID}
        {pendingInvites}
        {unread}
        {mail}
        onnav={nav}
        onnew={() => { drawer = false; if (!writing) write(); else view = 'conv'; }}
        ontoggle={() => (ANDROID ? (drawer = false) : void patchSettings({ rail_collapsed: !settings.rail_collapsed }))}
        oncreate={createFolder}
        onrename={renameFolder}
        ondelete={deleteFolder}
        onsync={syncNow}
      />

      <main class="mn">
      {#if view === 'conv'}
        <ConversationList
          bind:this={listRef}
          {accounts}
          {folders}
          view={settings.list}
          onview={setList}
          density={settings.density}
          compact={listCompact}
          onexpand={() => patchSettings({ list_width: fullWidth })}
          selectedId={conversation?.id ?? null}
          onopen={openConversation}
          ondraft={openDraft}
          menuFor={conversationMenu}
          onmove={moveConversation}
          onswipe={dataset?.synthetic ? undefined : serverAction}
          bind:selecting
          onbulk={dataset?.synthetic ? undefined : bulkAction}
          {bulkMenu}
        />
      {:else if view === 'contacts'}
        <Contacts
          bind:this={contactsRef}
          bind:open={contactOpen}
          refreshKey={inviteVersion}
          onopen={async (id) => { await openConversation(id); nav('conv', null); }}
          onwrite={(c) => write(`${formatAddress(c.name, c.address)}, `)}
        />
      {:else if view === 'settings'}
        <Settings bind:this={settingsRef} bind:open={settingsOpen} {settings} onsettings={patchSettings} {recovery} accounts={mail.count} attention={mail.error} />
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

      {#if !ANDROID && view !== 'settings' && !(wide && view === 'agenda')}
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

      {#if view === 'settings' || view === 'contacts'}
        <!-- Estas telas ocupam a área da lista e da conversa. -->
      {:else if writing && view === 'conv'}
        {#key writing}
          <NewMessage draft={writing.draft} to={writing.to} onclose={() => (writing = null)} onnotice={notify} />
        {/key}
      {:else if conversation}
        <Timeline
          bind:this={timelineRef}
          {conversation}
          {focusMessageId}
          contextOpen={settings.context_open}
          menuFor={conversationMenu}
          ondelete={dataset?.synthetic || listRef?.place() === 'trash' ? undefined : deleteMessage}
          onnotice={notify}
          ontogglectx={() => patchSettings({ context_open: !settings.context_open })}
          oninvite={() => {
            inviteVersion++;
            refreshPending();
          }}
        />
        {#if !ANDROID && settings.context_open && view === 'conv'}
          <ContextPanel {conversation} {account} {folder} onnotice={notify} />
        {/if}
      {:else}
        <section class="conv" aria-label={t('Conversa')}>
          <div class="dragbar" data-drag></div>
          <div class="tl-empty">
            {dataset && dataset.conversations > 0
              ? t('Escolha uma conversa na lista.')
              : t('Nenhuma conversa ainda. Conecte uma conta em Configurações → Contas.')}
          </div>
        </section>
      {/if}
      </main>
      {#if ANDROID}
        {#if drawer}<button class="scrim" aria-label={t('Fechar menu')} onclick={() => (drawer = false)}></button>{/if}
        <button class="ib mbk" aria-label={detail ? t('Voltar') : selecting ? t('Cancelar seleção') : t('Menu')} onclick={() => (detail || selecting ? history.back() : (drawer = true))}>
          <Icon name={detail ? 'back' : selecting ? 'x' : 'menu'} size={22} />
          {#if !detail && !selecting && (unread > 0 || pendingInvites > 0)}<i class="dot"></i>{/if}
        </button>
      {:else}
        <WindowControls />
      {/if}
      {#if serverMove}
      {@const m = serverMove}
      <MessageMenu
        anchor={document.body}
        at={{ x: Math.max(8, window.innerWidth / 2 - 150), y: 90 }}
        width={300}
        label={t('Mover para uma pasta do servidor')}
        items={m.options.map((o, i): MenuItem => ({
          group: i === 0 ? t('Mover no servidor para') : undefined,
          label: known(o.label),
          run: () => void serverAction(m.c, 'move', o.id),
        }))}
        onclose={() => (serverMove = null)}
      />
    {/if}
    {#if toast}
        <div class="toast" role="status">
          <span>{toast.text}</span>
          {#if toast.undo}<button onclick={() => toast?.undo?.()}>{t('Desfazer')}</button>{/if}
          <button class="ib" title={t('Fechar aviso')} aria-label={t('Fechar aviso')} onclick={() => (toast = null)}><Icon name="x" size={15} /></button>
        </div>
      {/if}
      {#if drag.active}
        <div class="ghost" style:transform="translate({drag.x + 12}px, {drag.y + 8}px)" aria-hidden="true">{marker(drag.title)}</div>
      {/if}
    </div>
  </div>
{/if}
