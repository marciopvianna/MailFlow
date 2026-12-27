MAILFLOW BACKUP

These files are the encrypted copy of your emails. Do not rename or delete
anything here: MailFlow takes care of the folder.

To restore: open MailFlow, go to Settings > Backup and choose "Restore from a
backup". You will need the recovery key, which is NOT in this folder. Without
it nobody can open the copy, not even MailFlow.

Without MailFlow: the files use the open formats age (age-encryption.org,
version 1.3 or newer) and zstd. With the key saved in key.txt:

  age -d -i key.txt packs/FILE.tar.zst.age | zstd -d | tar -x

Each extracted .eml opens in any email program.
