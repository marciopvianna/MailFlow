<a href="0030-folders-on-android.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0030-folders-on-android.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0030: Folders on Android

Status: accepted on 2026-12-27. The user asked for item 6.6 of the backlog.

## Context
Import, export and backup in a folder did not exist on the phone (ADR 0024). Android does not give the app a path to the folders of the user. It gives a `content://` address, and each folder belongs to a provider: the phone storage, a memory card or another app.

## Access to the folders
| Option | Assessment |
|---|---|
| Permission to all files (`MANAGE_EXTERNAL_STORAGE`) | gives real paths, but the app would see everything on the phone |
| Only the app's own folder in shared storage | no permission, but Android deletes it when the app is uninstalled: useless as a backup |
| **The user picks the folder in Android's own screen** (`ACTION_OPEN_DOCUMENT_TREE`) | chosen: the app only sees what was picked |

Tauri's dialog has no folder picker on Android. A small Kotlin file (`Folders.kt`) opens the system screen and does the operations on documents. The rules are in Rust (`documents.rs`) and are tested on any system with a provider that behaves like Android's.

## Decision
- **Backup:** the folder is one more `Destination` (ADR 0017), with the same format as on the computer. A backup made on a card opens on the computer, and the other way around. The access is kept after the app closes, and returned when the folder is no longer used.
- **Publishing a file:** Android does not replace a file when renaming, and may change the name asked for. Each file is written under a temporary name, renamed and has its final name checked. Backup files never repeat a name, so nothing good is deleted to make room.
- **Same disk:** only a memory card or a USB drive counts as another disk. In doubt, the app treats the folder as being on the phone, and automatic removal from the server (ADR 0022) stays blocked.
- **Recovery key:** saving it next to the backup is refused, as on the computer.
- **Export:** a new folder with the original `.eml` files and the list, as on the computer. A single message goes to the place chosen in the system dialog.
- **Import:** what may be mail is copied to the app's private folder before the search, because the import reads each file more than once. The app checks the free space first, and deletes the copy at the end, when the user gives up and when the app opens.

## Consequences
- Importing on the phone temporarily needs about twice the size of the files. Large files are better imported on the computer.
- Android does not allow picking the root of the storage or the Download folder itself; a folder inside them works.
- Uninstalling the app or removing its access in Android's settings stops the backups until the user picks the folder again. The copies stay where they are.
- Sync between devices through a shared folder (ADR 0026) is still only on the computer. On the phone it uses Google Drive.
- Restoring the whole profile is still only on the computer. On the phone, an account or a conversation comes back.

## Evidence and limits
Tested on the Android 15 emulator, with fictional data and the release build:
- Import of a folder with `.eml`, MBOX and Maildir (309 messages; a photo in the middle was ignored) and of a picked file.
- Export of the 309 messages in about 12 seconds. The SHA-256 of every file matches the list.
- Backup on a memory card, full verification after closing and opening the app, warning with the card removed and return when it came back.
- The app wiped, and the 309 messages brought back with the recovery key. The same backup restored on Windows, with none missing.

Refusing the key next to the backup was only tested in automated tests: the emulator's save dialog did not offer the card.

**Not tested:** a real phone, a real card or USB drive, large files, and folders from other apps, such as Nextcloud.
