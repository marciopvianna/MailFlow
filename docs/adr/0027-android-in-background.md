<a href="0027-android-in-background.md"><img src="../images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="../pt-BR/adr/0027-android-in-background.md"><img src="../images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# ADR 0027: Android: sync with the app closed, notifications and backup to Drive

Status: accepted on 2026-12-26, with the user's authorization to advance from Phase 4 to 7 without waiting for the gates. **The Phase 6 gate was not approved**: use on a real phone is missing (docs/PENDING_TESTS.md).

## Context
The preview of ADR 0024 only received messages with the app on screen and had no backup. Android closes or freezes apps off screen, and the MailFlow profile can only be open in one place at a time (instance lock).

## Alternatives
| Point | Options | Choice |
|---|---|---|
| When to run | permanent service with IDLE; Google push; **periodic system task** | leaves no resident process, depends on no server or Google, and Android decides the time by the battery |
| Library | WorkManager; **JobScheduler** | already part of Android 7 onward; no new dependency |
| Where to run | in the app's process; **its own process (`:sync`)** | in the same process, opening the screen during the task would register the Android context twice and compete for the profile |
| App opened in the middle of the task | wait for it to finish; **the task leaves right away** | writing resists interruption (ADR 0007), so leaving does not lose a message and the screen opens soon |

## Decision
- Off by default. Turned on in Settings, Notifications. The notification permission is only requested at that moment.
- Task every 15 minutes or more, with network, kept when the device restarts.
- **App closed:** the separate process opens the profile, syncs the accounts that have already completed a sync and have no password or certificate error, organizes the conversations, does one round between devices and leaves. It does not send through SMTP and does not apply actions on the server.
- **App open off screen:** the profile is busy. The task binds to the app's process, which unfreezes it, and the app itself syncs.
- **Opening the app during the task:** the app leaves a request in the cache folder; the task sees it within 50 ms and ends. If there was work in progress, the app checks all the files on opening, as after a crash.
- **Notification:** the count and up to four senders. On the lock screen, only the count. Subject and text never appear. It counts what arrived since the last notification or use of the app, in an unread and visible conversation, dated within the last two days.
- **Backup:** the section appears on Android only with Google Drive. The credential is read from the chosen file and sign-in opens in the phone's browser. Restore by account or by conversation; switching the whole profile is only on the computer.
- Copies of attachments without a draft that cites them are deleted when the app opens (pending item of ADR 0024).

## Consequences and limits
- The timing is Android's: with little use or battery saving, it may take hours. Some manufacturers block tasks of rarely used apps.
- "Force stop" in Android settings cancels the task until notifications are turned off and on.
- A message in the send queue waits for the app to open.
- Import, export and folder backup remain only on the computer: they depend on choosing system folders.

## Evidence
Android 15 emulator (x86_64, Google image) with GreenMail, test build:
- app off screen, frozen by the system and closed: the message arrived and the notification appeared in all three cases;
- app opened during a sync with 250 new messages: the task left, one incomplete write was discarded and, in the end, 330 messages on the server and 330 on the device;
- the task remained scheduled after restarting the emulator.

The final build (optimized and shrunk) was installed over the test one in the emulator: it opened with the same data, turned on notifications and notified with the app closed. In it, the credential button opened the browser, and a wrong file chosen in Downloads was read and refused.

**Not tested:** real phone, battery saving, real interval over hours, Google Drive and browser sign-in on Android.
