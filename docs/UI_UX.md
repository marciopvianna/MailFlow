<a href="UI_UX.md"><img src="images/flag-us.svg" width="24" height="16" alt=""> <b>English</b></a> &nbsp;·&nbsp; <a href="pt-BR/UI_UX.md"><img src="images/flag-br.svg" width="24" height="16" alt=""> Português</a>

# UI/UX

Tokens and components: [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md). Approved layout: ADR 0002.

The app is available in Portuguese, English and Spanish (ADR 0029).

## Navigation
- **Side strip:** brand, New conversation, Conversations, Contacts, Calendar (with a counter of unanswered invitations), Folders (hierarchy; "IMAP" badge for server folders), Settings, sync indicator.
- **Not allowed in the strip:** Inbox, Sent, Archived, Spam, Trash, Drafts, Outbox, Starred, Unread, Important.
- **Quick filters in the list:** All, Unread, Pinned, Follow up, With attachment; a **More** menu with Archived, Drafts, Send queue, Sent by me, Spam, Trash, Manage server folders.
- Account selector at the top of the list (All accounts / one account).

## Main flows
1. **Read a conversation:** select it in the list → the timeline loads the 20 newest messages; scrolling up pages by cursor while keeping the anchor.
2. **Reply:** inline composer; Enter breaks the line; Ctrl+Enter sends; states Sending → Handed to the sending server / Failed / Uncertain. Never "read" or "delivered to the recipient".
3. **Organize:** drag a conversation to a folder (with a menu/keyboard alternative and Undo); local and IMAP folders clearly distinct.
4. **Search:** Ctrl+K focuses the search; paginated results for people, conversations and messages.
5. **Calendar (ADR 0004):**
   - Calendar item → the list column shows **List** (upcoming meetings by day, from today on) or **Month** (a grid with a dot per meeting; lime dot = unanswered; clicking a day lists its meetings).
   - **Expand calendar** (Month only): the conversation leaves the scene and the grid fills the area, with the meetings written inside the days. Clicking a meeting opens the invitation's conversation and the grid returns to its normal size. "Show conversation" does the same without opening a meeting. Leaving the Calendar or going back to the List undoes the expansion.
   - Clicking a meeting (list or grid) opens the conversation where the invitation arrived.
6. **Answer an invitation:** a card in the timeline with Accept (primary, lime), Maybe, Decline → becomes "You accepted" + "Change answer"; a compact line records the answer in the conversation ("You accepted the invitation. The answer was sent to Carlos Mota."). REPLYs received from others appear as compact lines ("Ana Ribeiro accepted the invitation").

## States
Empty (an invitation to act, e.g. "No conversations with this filter. Choose All to see everything."), loading (without blocking the UI), connection error (what happened + how to fix it), offline, synthetic data (fixed notice strip in Phase 0).

## Accessibility
Visible focus (dark/light lime ring), keyboard navigation in lists (arrows, Enter, Home/End), targets ≥ 36 px (44 px on touch), calendar days activated by Enter/Space, ARIA labels on counters ("2 unread"), AA contrast, zoom/DPI, `prefers-reduced-motion`.

## Android (phase 6)
A single screen with back navigation; the strip becomes a retractable menu; Calendar as a list by default. It is not the three panels shrunk.
