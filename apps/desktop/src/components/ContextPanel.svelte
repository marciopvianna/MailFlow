<script lang="ts">
  import { initials, tint } from '../lib/format';
  import type { Account, ConversationSummary, Folder } from '../lib/api';

  let { conversation, account, folder }: { conversation: ConversationSummary; account?: Account; folder?: Folder } =
    $props();

  const people = $derived(conversation.participants.split(',').map((p) => p.trim()).filter(Boolean));
</script>

<aside class="ctx" aria-label="Detalhes da conversa">
  <h4>Participantes</h4>
  {#each people as p, i (p + i)}
    {@const [bg, fg] = tint(i + conversation.id)}
    <div class="pp"><span class="av" style:background={bg} style:color={fg}>{initials(p)}</span>{p}</div>
  {/each}
  <h4>Detalhes</h4>
  <dl class="kv">
    <dt>Conta</dt><dd>{account ? `${account.name} (${account.address})` : 'Desconhecida'}</dd>
    <dt>Pasta</dt><dd>{folder ? `${folder.name}${folder.kind === 'imap' ? ' (servidor)' : ' (local)'}` : 'Nenhuma'}</dd>
    <dt>Mensagens</dt><dd>{conversation.msg_count}</dd>
    <dt>Origem</dt><dd>Dados sintéticos</dd>
  </dl>
</aside>
