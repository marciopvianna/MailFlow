<a href="SYNC_PROTOCOL.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/SYNC_PROTOCOL.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Synchronization protocol between devices

Status: implemented (format 1), decisions in [ADR 0026](adr/0026-device-sync.md). Normative rules: spec §11.

## Shared place
```text
MailFlow-sync/<sync-id>/
  sync.json                             marker in the clear: format, id, date
  key-check.age                         the id, encrypted: checks the key
  events/<device>_<from>_<to>.age       event batches
  packs/<sha256>.tar.zst.age            messages, in the backup's pack format
```
- Each device only writes and only removes its own files. SQLite never leaves the computer.
- `.age` = `age(zstd(content))`, with a post-quantum key of the synchronization's own. The public key appears nowhere: only someone who has the key can write something that opens.
- The batch repeats the id, the device and the range inside: a renamed file is refused.

## Event
`schema_version, event_id (UUIDv7), device_id, device_sequence, event_type, entity_id, logical_clock, occurred_at, payload`. `occurred_at` is informational.

| Type | Item | Value |
|---|---|---|
| `folder.changed` | folder id | `name`, `parent`; or `deleted`, `merged_into` |
| `conversation.pinned`, `.follow_up` | account and oldest Message-ID | `on` |
| `conversation.folder` / `.archived` | same | `folder` / `through` |
| `message.read` (POP3 only) | account and SHA-256 | `on` |
| `draft.changed` | draft id | fields, `vv`; or `deleted` |
| `image_sender.changed` | address | `on` |
| `pop3.receiver` | account | `device` |
| `device.changed` | device | `name`, `platform`, `revoked` |
| `message.stored` | account and SHA-256 | `uidl`, `source`, `in_sent`, `size`, `pack`, `raw` |

The account is a hash of protocol, server and user, the same on every device without exposing the address.

## Conflicts
- The highest `(logical clock, device)` version wins, never the time of day.
- A deleted folder or draft doesn't come back. A deleted folder releases its conversations.
- Same folder created in two places: the one with the lowest id stays, with the contents of both.
- Draft with versions that didn't know each other (`vv`): both texts stay, with an id derived from the event, the same everywhere.
- A value that arrives before what it describes (conversation, folder) waits, and is never read as a local change.

## Round
1. Checks the marker. An empty place or one from another synchronization: stops.
2. Reads each device's batches from the cursor on. A gap in the numbering: waits. Values, cursor and the effect on screen go out in the same transaction.
3. If it was removed, stops without publishing.
4. Brings in the announced messages, checking the SHA-256.
5. Compares the screen with the current values and queues the differences, in the same transaction. A newcomer only publishes after the first full read.
6. Publishes the queue; then the message packs, announced only after being verified at the destination.
7. At 64 batches of its own, publishes one with what still holds and removes the old ones.

Each step can be interrupted and repeated.
