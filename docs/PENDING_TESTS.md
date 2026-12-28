<a href="PENDING_TESTS.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/PENDING_TESTS.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# Pending tests

What MailFlow 0.6.0 already does, but nobody has checked outside the test environment. On 2026-12-26 the user authorized finishing the roadmap and publishing with these tests open. **The gates of Phases 4, 5, 6 and 7 only close after them.**

Use a test account whenever the item changes something on the server. Before you start, have a copy of whatever is important.

## Start with these

They protect against losing messages.

| Done | Test | What should happen |
|---|---|---|
| [ ] | **Restore a backup of yours.** In Settings, Backup, make a copy in a folder, save the key and restore to a day from the list | The messages come back in a new folder, and the current ones stay where they are |
| [ ] | **Actions on Gmail.** In a test account, mark as read, star, archive, move to a label and delete | The same shows up on the Gmail website. The deleted one goes to the Trash there |
| [ ] | **POP3.** Connect a POP3 account | The messages appear in the conversations, including the ones already downloaded, and nothing leaves the server |
| [ ] | **Update from 0.1.2.** Install 0.6.0 over it on Windows | Accounts, conversations and folders are still there |

## Google Drive

You need a credential of your own, free of charge. The app shows the steps.

| Done | Test | What should happen |
|---|---|---|
| [ ] | Sign in and make the first backup to Drive | A MailFlow-backup folder appears in Drive, with files that do not open without the key |
| [ ] | Cut the internet in the middle of the upload and turn it back on | The backup continues from where it stopped |
| [ ] | Restore a conversation from Drive | The conversation comes back, without duplicating the existing ones |
| [ ] | Remove MailFlow's access in the Google account | The app asks you to sign in again and does not lose the backup |

## Two devices

In Settings, Devices.

| Done | Test | What should happen |
|---|---|---|
| [ ] | Link two computers through a shared folder (network, OneDrive or Syncthing) | Folders, pinned conversations and drafts become the same on both |
| [ ] | The same, through Google Drive | Same |
| [ ] | Edit the same draft on both, offline, and then connect | Both texts are kept |
| [ ] | Use a POP3 account on both | Only one receives from the server, and the other gets the messages through it |
| [ ] | Remove one of the devices | It stops syncing the next time it connects |

## Android phone

| Done | Test | What should happen |
|---|---|---|
| [ ] | Install 0.6.0 over 0.1.2 or newer | The data is still there. Coming from 0.1.0 or 0.1.1, you have to uninstall first |
| [ ] | Open each item in Settings and go back with the Android gesture or button | It returns to the grouped list, without closing the app |
| [ ] | Add a Google account using the buttons in the steps | The Google pages open in the browser. When you come back, what you typed is still there, and the app password connects |
| [ ] | Connect an account, read, reply with an attachment | Works as on the computer |
| [ ] | Turn on Notifications, close the app and wait for a message | The notification arrives. Android may take more than 15 minutes |
| [ ] | Leave Notifications on for a whole day | Battery use does not stand out |
| [ ] | Open the app right after a notification | Opens normally, with no error and no missing message |
| [ ] | Make a backup on a memory card or USB drive, then close and open the app | The copy continues in the same folder. Without the card, the app warns and loses nothing |
| [ ] | Open that backup on the computer, with the recovery key | The same messages come back |
| [ ] | Import an .mbox and export a conversation | The messages appear in the folder chosen, and the exported .eml opens in another program |
| [ ] | Backup and restore of a conversation through Google Drive | Same as on the computer |
| [ ] | Sync with the computer through Google Drive | Folders and flags become the same |

## Automatic removal from the server

It is off by default. Test only with an account that holds nothing important.

| Done | Test | What should happen |
|---|---|---|
| [ ] | Turn it on with a 30-day period, with a backup made and the key confirmed | Only after 24 hours do the old messages with a verified copy leave. Unread and starred ones stay |
| [ ] | Disconnect the backup location | Nothing leaves the server |

## Computers and long use

| Done | Test | What should happen |
|---|---|---|
| [ ] | Windows 11, and a Windows without WebView2 | The installer downloads what is missing, and the app opens |
| [ ] | Portable version on another computer | Opens with the messages and asks for the passwords again |
| [ ] | A real Linux computer, with the `.deb` and the AppImage | Opens, stores the password and syncs |
| [ ] | Leave it open for 24 hours | Keeps receiving, without memory growing endlessly |
| [ ] | Put the computer to sleep and wake it up | New messages appear within 15 minutes |
| [ ] | Import your Thunderbird profile | The number of messages matches, and Thunderbird does not change |
| [ ] | Open the details of your own conversations and click the people | The signature belongs to the right person. What the app does not recognize appears as text, and "View original" shows only the signature |
| [ ] | Open real newsletters and notices, on the computer and on the phone | They appear as the company designed them, fit the width, and a link asks before opening the browser. Messages from people stay as text |
| [ ] | In the list, drag a conversation left and right with the finger, on the phone; select several and delete them | Left deletes, with Undo; right marks as read; scrolling the list still works. The deleted ones are in the Trash of the server |
| [ ] | Reply to a real meeting invite | The person who invited you gets the response |
| [ ] | Use it with Narrator or NVDA, and with TalkBack on the phone | You can read and answer a conversation without seeing the screen |

## Languages

| Done | Test | What should happen |
|---|---|---|
| [ ] | **Use the app in English and in Spanish.** In Settings, Appearance, Language | The texts change at once and sound natural to someone who speaks the language. The translations were not reviewed by native speakers |
| [ ] | Install on Windows in English and in Spanish | The installer and the app open in the system's language |
| [ ] | Change the language on Linux and on an Android phone | Screens, notifications and file dialogs follow the choice |
| [ ] | Read and answer real emails in Spanish | Quotes disappear from the bubble, and the signature belongs to the right person |

## Blocked

- **Digital signature on Windows:** depends on buying a certificate. Until then, SmartScreen warns on install.

## When something fails

Write down what you did, what appeared and the version (Settings, About) and open an [issue](https://github.com/marciopvianna/MailFlow/issues). Do not include addresses, subjects or passwords.
