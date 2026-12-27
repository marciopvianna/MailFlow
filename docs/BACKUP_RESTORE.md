<a href="BACKUP_RESTORE.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/BACKUP_RESTORE.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Backup and restore

Status: **local destination implemented** (Phase 4, ADR 0017). **Google Drive implemented and tested only against a simulated server** ([ADR 0021](adr/0021-google-drive-backup.md)); a real account is still missing. Normative rules: spec §10. Backup ≠ sync (see SYNC_PROTOCOL.md): deleting a message in the app or on the server does not touch the copies.

## Format 1
```text
<chosen folder>/MailFlow-backup/<backup-id>/
  LEIA-ME.txt                       how to restore, with and without MailFlow
  backup.json                       plaintext marker: format, id, date
  packs/<sha256>.tar.zst.age        messages; immutable; name = SHA-256 of the file
  snapshots/<date>-<id>.sqlite3.zst.age   database, without the search index
  snapshots/<date>-<id>.mac               HMAC-SHA256 of the manifest
  snapshots/<date>-<id>.json.zst.age      manifest, published last
```
- Encryption: [age v1](https://age-encryption.org/v1), post-quantum recipient (ML-KEM-768 + X25519). Compression: zstd level 3.
- Pack: `age(zstd(tar))`, up to 32 MiB of messages (a larger one goes alone). Entries `<sha256 of the .eml>.eml`, one per content.
- Manifest (JSON): format, id, date, app and schema version, database (name, size, SHA-256), packs (name, size, tar size), messages (path, SHA-256, size, pack) and how many were left without a copy.
- HMAC: key = HKDF-SHA256 of the recovery key, info `mailflow-backup/v1 manifest`; input = name length (u64 LE) + restore point name + encrypted bytes.

## Recovery key
It is the `age` identity (`AGE-SECRET-KEY-PQ-1…`). It lives in the OS vault and with the user; never in the backup folder. The app asks for it to be saved to a file and confirmed: confirmation opens the latest restore point with the given key. **Without the key, the copy does not open.** The key of an existing backup cannot be changed: to change it, start a new one.

## Run
1. Checks the marker: without it (disk unplugged, folder moved), stops with an error and does not start over somewhere else.
2. Compares the packs at the destination with the known ones; missing ones are rebuilt.
3. Copies the database (SQLite Backup API, own connection) and takes the message list from it.
4. Sends only the missing content. Each `.eml` is checked against the hash from when it arrived; a missing or changed file is counted, never copied.
5. Each pack is read back from the destination, opened with the key and checked message by message. Only then does it count. On Google Drive, the SHA-256 computed by Google replaces the read-back; the content is opened and checked in the local copy that was sent.
6. Publishes database, HMAC and manifest, in that order, and reads them back.
7. Keeps the 10 newest points and one per month (12 months). Message packs are never deleted.

Automatic: every day (default), every week or manual only, while the app is open. A failure waits one hour before retrying.

## Google Drive
Same format as local, in the folder `MailFlow-backup-<start of the id>` of the user's Drive.

To get started:
1. At <https://console.cloud.google.com/auth/overview/personal>, with the account that will hold the backup, choose "Desktop app" and download the JSON. Personal mode needs no verification and does not expire in 7 days.
2. In the same project, enable the [Google Drive API](https://console.cloud.google.com/apis/library/drive.googleapis.com).
3. In MailFlow: Settings > Backup > Use Google Drive, choose the JSON and finish signing in in the browser.

- **Keep the JSON together with the recovery key.** Google does not let you download it again, and another computer needs it to find the backup. Without it: download the folder from the Drive website and use "Restore from a folder".
- In an External project in testing, access expires every 7 days; the app has to be published.
- "Check everything" downloads the whole copy.
- Default API tier: no charge, according to the Google documentation consulted on 2026-12-24.

## Restore
Builds a new profile in `MailFlow-restaurado-<date>`, next to the current one, from a temporary folder; only a complete profile gets the final name. The app starts using it the next time it opens, if the user confirms; the previous one stays intact and can be brought back.
- Accepted paths: only `accounts/<uuid>/messages/YYYY/MM/<uuid>.eml`. Names inside the tar never become a path. Expansion limited by the sizes in the authenticated manifest.
- Damaged pack: the other messages come back and the lost ones are counted. Damaged database or manifest: nothing is delivered.
- Messages that were in the send queue come back as "uncertain", so they are not sent twice.
- The search index is rebuilt the first time it opens. On another computer, account passwords are asked for again.

## Without MailFlow
With `age` 1.3 or newer and `zstd`: `age -d -i chave.txt packs/X.tar.zst.age | zstd -d | tar -x`. The format is the same, but this command has not been tested with the external tool yet.

## Limits
- On Android the folder is picked in the system screen, and only a memory card or USB drive counts as another disk ([ADR 0030](adr/0030-folders-on-android.md)). Restoring the whole profile is only on the computer.
- Whoever can write to the folder can delete the copies or the newest points; the app shows the dates but does not prevent it.
- Server removal requires each message to be read back from the backup in the same round, with the key confirmed ([ADR 0022](adr/0022-retention-policy.md)). A restored profile comes back with it turned off.
- You can bring back just one account or conversation, without switching profiles ([ADR 0023](adr/0023-export-and-partial-restore.md)).
