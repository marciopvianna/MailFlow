<script lang="ts">
  import { initials, tint } from '../lib/format';
  import { conversationFolders, type Account, type ConversationSummary, type Folder } from '../lib/api';

  let { conversation, account, folder }: { conversation: ConversationSummary; account?: Account; folder?: Folder } =
    $props();

  const people = $derived(conversation.participants.split(',').map((p) => p.trim()).filter(Boolean));

  // Pastas/marcadores do servidor onde a conversa está (null = carregando ou indisponível).
  let onServer = $state<string[] | null>(null);
  $effect(() => {
    const id = conversation.id;
    let live = true;
    onServer = null;
    conversationFolders(id)
      .then((v) => {
        if (live) onServer = v.map((f) => f.label);
      })
      .catch(() => {
        if (live) onServer = [];
      });
    return () => {
      live = false;
    };
  });
</script>

<aside class="ctx" aria-label="Detalhes da conversa">
  <div class="dragbar" data-drag></div>
  <h3>Participantes</h3>
  {#each people as p, i (p + i)}
    {@const [bg, fg] = tint(i + conversation.id)}
    <div class="pp"><span class="av" style:background={bg} style:color={fg}>{initials(p)}</span>{p}</div>
  {/each}
  <h3>Detalhes</h3>
  <dl class="kv">
    <dt>Conta</dt><dd>{account ? `${account.name} (${account.address})` : 'Desconhecida'}</dd>
    <dt>Pasta</dt><dd>{folder ? `${folder.name}${folder.kind === 'imap' ? ' (servidor)' : ' (local)'}` : 'Nenhuma'}</dd>
    {#if onServer && onServer.length > 0}
      <dt>No servidor</dt><dd>{onServer.join(', ')}</dd>
    {/if}
    <dt>Mensagens</dt><dd>{conversation.msg_count}</dd>
  </dl>
</aside>
