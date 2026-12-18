<script lang="ts">
  import Icon from '../lib/Icon.svelte';
  import Logo from '../lib/Logo.svelte';
  import type { Density, Folder, Settings, Theme } from '../lib/api';

  type View = 'conv' | 'agenda';

  const THEMES: [Theme, string][] = [
    ['system', 'Sistema'],
    ['light', 'Claro'],
    ['dark', 'Escuro'],
  ];
  const DENSITIES: [Density, string][] = [
    ['compact', 'Compacta'],
    ['normal', 'Normal'],
    ['comfortable', 'Confortável'],
  ];
  let showPrefs = $state(false);

  let {
    folders,
    view,
    folderId,
    collapsed,
    pendingInvites,
    onnav,
    ontoggle,
    oncreate,
    onrename,
    settings,
    onsettings,
  }: {
    settings: Settings;
    onsettings: (patch: Partial<Settings>) => void;
    folders: Folder[];
    view: View;
    folderId: number | null;
    collapsed: boolean;
    pendingInvites: number;
    onnav: (view: View, folderId: number | null) => void;
    ontoggle: () => void;
    oncreate: (name: string, parentId: number | null) => Promise<string | null>;
    onrename: (id: number, name: string) => Promise<string | null>;
  } = $props();

  let creating = $state(false);
  let newName = $state('');
  let renamingId = $state<number | null>(null);
  let renameValue = $state('');
  let error = $state<string | null>(null);

  const roots = $derived(folders.filter((f) => f.parent_id === null));
  const childrenOf = (id: number) => folders.filter((f) => f.parent_id === id);

  function focus(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  async function submitCreate() {
    const err = await oncreate(newName, null);
    if (err) {
      error = err;
      return;
    }
    creating = false;
    newName = '';
    error = null;
  }

  async function submitRename() {
    if (renamingId === null) return;
    const err = await onrename(renamingId, renameValue);
    if (err) {
      error = err;
      return;
    }
    renamingId = null;
    error = null;
  }

  function cancel() {
    creating = false;
    renamingId = null;
    error = null;
  }

  function startRename(f: Folder) {
    renamingId = f.id;
    renameValue = f.name;
    error = null;
  }
</script>

{#snippet folderRow(f: Folder)}
  {#if renamingId === f.id}
    <div class="field">
      <input
        aria-label="Novo nome da pasta"
        bind:value={renameValue}
        maxlength="80"
        use:focus
        onkeydown={(e) => {
          if (e.key === 'Enter') submitRename();
          if (e.key === 'Escape') cancel();
        }}
        onblur={cancel}
      />
    </div>
  {:else}
    <button
      class="nav"
      class:on={view === 'conv' && folderId === f.id}
      title={f.kind === 'imap' ? `${f.name} (pasta do servidor)` : `${f.name}. Duplo clique ou F2 para renomear`}
      onclick={() => onnav('conv', f.id)}
      ondblclick={() => f.kind === 'local' && startRename(f)}
      onkeydown={(e) => e.key === 'F2' && f.kind === 'local' && startRename(f)}
    >
      <Icon name="fold" /><span class="lbl">{f.name}</span>
      {#if f.kind === 'imap'}<small class="tag" title="Pasta que existe no servidor IMAP">IMAP</small>{/if}
    </button>
  {/if}
  {#each childrenOf(f.id) as child (child.id)}
    <div class="sub">{@render folderRow(child)}</div>
  {/each}
{/snippet}

<nav class="slab" aria-label="Navegação principal">
  <div class="brand">
    <Logo size={30} />
    <span class="lbl">MailFlow</span>
    <button class="ib" title={collapsed ? 'Expandir barra lateral' : 'Recolher barra lateral'} onclick={ontoggle}>
      <Icon name="side" />
    </button>
  </div>

  <button class="new" title="Nova conversa (disponível na Fase 3)" disabled>
    <Icon name="plus" /><span class="lbl">Nova conversa</span>
  </button>

  <button class="nav" class:on={view === 'conv' && folderId === null} title="Conversas" onclick={() => onnav('conv', null)}>
    <Icon name="chat" /><span class="lbl">Conversas</span>
  </button>
  <button class="nav" title="Contatos (disponível na Fase 3)" disabled>
    <Icon name="user" /><span class="lbl">Contatos</span>
  </button>
  <button class="nav" class:on={view === 'agenda'} title="Agenda" onclick={() => onnav('agenda', null)}>
    <Icon name="cal" /><span class="lbl">Agenda</span>
    {#if pendingInvites > 0}
      <small class="count" aria-label={`${pendingInvites} convites sem resposta`}>{pendingInvites}</small>
    {/if}
  </button>
  {#if collapsed}
    <button class="nav" class:on={folderId !== null} title="Pastas" onclick={ontoggle}><Icon name="fold" /></button>
  {/if}

  <div class="grp">
    <span>Pastas</span>
    <button class="ib" title="Criar pasta" onclick={() => { creating = true; error = null; }}><Icon name="plus" /></button>
  </div>
  <div class="folders">
    {#each roots as f (f.id)}{@render folderRow(f)}{/each}
    {#if creating}
      <div class="field">
        <input
          aria-label="Nome da nova pasta"
          placeholder="Nome da pasta"
          bind:value={newName}
          maxlength="80"
          use:focus
          onkeydown={(e) => {
            if (e.key === 'Enter') submitCreate();
            if (e.key === 'Escape') cancel();
          }}
          onblur={() => !newName.trim() && cancel()}
        />
      </div>
    {/if}
    {#if error}<div class="err" role="alert">{error}</div>{/if}
  </div>

  <div class="spacer"></div>
  <button
    class="nav"
    class:on={showPrefs}
    title="Configurações"
    aria-expanded={showPrefs}
    onclick={() => (showPrefs = !showPrefs)}
  >
    <Icon name="gear" /><span class="lbl">Configurações</span>
  </button>
  {#if showPrefs}
    <div class="prefs" role="dialog" aria-label="Aparência">
      <div class="prefs-h"><b>Aparência</b><button class="ib" title="Fechar" onclick={() => (showPrefs = false)}><Icon name="x" /></button></div>
      <p>Tema</p>
      <div class="seg2">
        {#each THEMES as [v, label] (v)}
          <button aria-pressed={settings.theme === v} onclick={() => onsettings({ theme: v })}>{label}</button>
        {/each}
      </div>
      <p>Densidade</p>
      <div class="seg2">
        {#each DENSITIES as [v, label] (v)}
          <button aria-pressed={settings.density === v} onclick={() => onsettings({ density: v })}>{label}</button>
        {/each}
      </div>
      <p class="note">Contas, armazenamento e backup chegam nas próximas fases.</p>
    </div>
  {/if}
  <div class="sync" title="Nenhuma conta conectada: dados sintéticos">
    <i></i><span>Sem contas conectadas</span>
  </div>
</nav>
