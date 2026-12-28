<p align="center"><img src="packages/design-system/brand/app-icon.svg" width="96" alt="MailFlow icon: a paper plane with a trail"></p>

<h1 align="center">MailFlow</h1>

<p align="center"><b>Your email, as conversations.</b><br>A lightweight, open source email app for your computer.</p>

<p align="center"><a href="README.md"><img src="docs/images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="README.pt-BR.md"><img src="docs/images/flag-br.svg" width="24" height="16" alt=""> Português</a></p>

![Conversations screen: the list on the left and an email exchange shown as bubbles on the right](docs/images/conversations.png)

Instead of scattering messages across Inbox, Sent and replies, MailFlow puts each email exchange on a single timeline, like a messaging app. You read and reply in the same place, using the email account you already have.

> **[Download MailFlow](https://github.com/marciopvianna/MailFlow/releases)** for Windows, Linux or Android (preview). This is a test version: read the release notes before installing, and don't make it your only way to reach your email.
>
> The app speaks **English, Portuguese and Spanish**.

## What it does

- **Conversations:** messages shown as bubbles, without repeated headers and quotes. Notices and newsletters appear as they were designed. The original email is one click away.
- **Who you're talking to:** job title, company, phone and website, taken from each person's signature and ready to copy.
- **Search and filters:** search every message, or see only what is unread, pinned, has attachments or needs a follow-up.
- **Folders your way:** create folders and subfolders, and drag conversations into them.
- **Calendar:** meeting invitations that arrive by email show up on a calendar, and you answer them right there.
- **Encrypted backup:** a copy of everything in a folder you choose, ready to restore.
- **Several devices:** the same folders, marks and drafts on all of them, through a shared folder or your own Google Drive, always encrypted.
- **Import and export:** bring old messages from EML and MBOX files or from Thunderbird, and take yours out as `.eml` whenever you like.

## Who you're talking to

Open the details of a conversation to see each person's job title, company, phone and website.

![Conversation with the details panel open, showing the job title, company, phone, email and website of one person](docs/images/people.png)

## Calendar

Accept, decline or answer "maybe" without leaving the conversation.

![Calendar screen: meetings listed by day and an invitation with Accept, Maybe and Decline buttons](docs/images/calendar.png)

Or see the whole month. Lime green marks what is still waiting for your answer.

![Monthly calendar with the meetings on each day and two of them highlighted in lime green](docs/images/calendar-month.png)

## Settings

Accounts, backup, privacy and appearance in one place. Choose the language, light or dark, and one of three color schemes.

![Settings screen: the Appearance section, with the language, theme and color options](docs/images/settings.png)

<sub>These screens show the real app with fictional people and messages.</sub>

## Privacy

- Your email stays **on your device**. MailFlow has no server of its own: it talks directly to your provider.
- Passwords are kept in the operating system's credential vault, never in the app's files.
- External images in emails load only if you allow it.
- Nothing is deleted from the server unless you say so. Automatic removal is off by default and only takes messages with a verified copy in the backup.

## Where it stands

| | |
|---|---|
| ✅ Ready | IMAP and POP3 accounts, conversations, sending, search, folders, calendar, local backup, import and export |
| 🔨 In testing | Signature details, Google Drive backup, server actions, automatic removal from the server, sync between devices, and Android |

MailFlow is developed and tested on Windows. Linux has only been tested in a virtual environment, and Android only on an emulator. Gmail accounts connect with an app password. See the [roadmap](docs/ROADMAP.md), the [changelog](CHANGELOG.md) and the [pending tests](docs/PENDING_TESTS.md).

## Take part

Ideas and bug reports are welcome in the [issues](https://github.com/marciopvianna/MailFlow/issues), in English or Portuguese. Never include real emails or passwords.

To build the app, understand its architecture or contribute code, see the [technical guide](docs/DEVELOPMENT.md).

## License

Free software under the [GPL-3.0](LICENSE) (`GPL-3.0-only`).
