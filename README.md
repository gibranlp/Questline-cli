# Questline

**A terminal RPG where defeating the Notification Swarm, surviving the Great Backlog, and leveling up your hero somehow results in getting things done.**

[![Latest Release](https://img.shields.io/github/v/release/gibranlp/Questline-cli?label=release&color=gold)](https://github.com/gibranlp/Questline-cli/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)](https://questlinecli.com)

[Download](https://questlinecli.com) &nbsp;|&nbsp; [Website](https://questlinecli.com) &nbsp;|&nbsp; [Releases](https://github.com/gibranlp/Questline-cli/releases)

Current release: **2.0.5**.

---

Questline is a terminal productivity app disguised as an RPG. Complete real tasks. Level up a real character. Explore a world that grows with your output.

It runs entirely in your terminal, works offline by default, and never gets in your way.

Complete quests. Earn XP. Unlock relics and lore. Tend your Zen Tree. Join Living Chapters — cooperative world events driven by the collective progress of every player in the realm.

Questline does not ask you to become productive. It makes productivity the natural side effect of playing.

---

## Download Questline

**[questlinecli.com](https://questlinecli.com)**

Available for Windows, Linux, and macOS.
All platforms are supported through native installers, AppImage, and Cargo.

---

## Screenshots

**Intro**
![Intro](screenshots/01-intro.png)
*The realm opens. A pixel art title and a quote to set the tone before anything begins.*

**The Story So Far**
![Story](screenshots/02-story.png)
*The prologue — world lore and the state of the realm before your hero enters it.*

**Chapter One: The Notification Swarm**
![Chapter One](screenshots/03-chapter_one.png)
*The active Living Chapter. A cooperative call to arms with objectives the entire realm must meet.*

**Dashboard**
![Dashboard](screenshots/04-dashboard.png)
*Your hero at a glance — active quests, Zen Tree stage, focus sessions, and today's chronicle.*

**Projects**
![Projects](screenshots/05-projects.png)
*All your active campaigns. Select one to see its chronicle history and milestones at a glance.*

**Tasks**
![Tasks](screenshots/06-tasks.png)
*The quest board for a project — tasks, steps, priorities, and a detail panel for each entry.*

**Scrolls**
![Scrolls](screenshots/07-notes.png)
*Notes rendered as scrolls. Write in Markdown, read as lore. Every word is part of the record.*

**Project Overview**
![Project Overview](screenshots/08-project-overview.png)
*Milestones, adventure log, and the full chronicle history of a project's arc.*

**Character**
![Character](screenshots/09-character.png)
*Your hero sheet — class, level, title, achievements, skill tree, and the adventure log.*

**Lore Library**
![Lore Library](screenshots/10-Lore.png)
*Memory fragments, class lore, and quest archives. Most entries start locked. Earn them.*

**Soundscapes**
![Soundscapes](screenshots/11-music.png)
*Ambient audio for focus — Lo-Fi, rain, forest, ocean, white noise, or your own local folder.*

For local music, click **Choose folder** or **Change folder** in Local Library, or press `f` on Soundscapes. The picker starts with the saved path; `Ctrl+U` clears it, Enter saves an existing folder, and Escape cancels. Changing folders resets the track selection and replaces the library, including when the new folder has no supported audio files.

**Sync**
![Sync](screenshots/12-sync.png)
*Identity, server connection, device mesh, and your full productivity progression at a glance.*

**The Great Chronicle**
![The Great Chronicle](screenshots/13-the-great-chronicle.png)
*Realm-wide activity feed, chapter objectives, and the collective progress of every hero in the realm.*

---

## Features

### Quest System
Tasks in Questline are quests. They carry priority, due dates, subtasks, and steps. Completing a quest earns XP, waters your Zen Tree, and pushes chapter objectives forward. Fail to complete daily quests and the realm takes notice.

Press `m` on a quest or step in a Campaign's War Room to move it — send it back to the top level, or file it as a step under any other top-level quest in that Campaign. A quest that still holds its own steps can't be moved into another quest until those steps are cleared or moved first, since a step cannot itself hold steps.

Press `t` from Campaigns to start from a Software Release, Content Sprint, or Event Launch template. Reusable Campaign structure can also be exchanged as an identity-free JSON blueprint:

```sh
questline campaign-export "Campaign Name" campaign.json
questline campaign-import campaign.json
questline campaign-import campaign.json --confirm
```

Import previews the Campaign before making changes. Blueprint files contain only the Campaign name and description plus Quest titles, descriptions, priorities, and steps; sharing state, identities, assignments, completion history, comments, notes, activity, dates, and encryption keys are excluded.

Local iCalendar files can be previewed and imported as due-dated Quests without connecting a calendar account:

```sh
questline calendar-import "Campaign Name" events.ics
questline calendar-import "Campaign Name" events.ics --confirm
questline calendar-import "Campaign Name" events.ics --reconcile
```

Repeated imports skip event UIDs already present in that Campaign. Use `--reconcile` explicitly to apply changed event titles, descriptions, and due times and to mark cancellations without deleting or completing Quests. Quest priority, completion, XP, and assignments remain untouched. IANA `TZID` values and daylight-saving transitions are resolved before the UTC due time is shown in preview. Importing into a shared Campaign displays a warning because the resulting Quests will use normal Fellowship sync.

Authenticated calendar subscriptions are not enabled yet. Questline will not
store calendar tokens or private feed URLs in its SQLite database or ordinary
configuration files. A native credential-vault boundary is in place, but
provider authorization and export-isolation checks must pass before login ships.

### The Main Quest

Every time the Dashboard opens, Questline convenes an emergency session of the Planning Council — a deterministic scoring engine that reviews every incomplete task in your backlog and selects the single most important thing to do right now.

The Council is not wise. It does not know you. It does not care that the overdue task from three weeks ago is actually fine and you have been meaning to close it. It simply assigns points — but it weighs time far more heavily than it used to, because a task due six weeks from now has no business winning the title of "most important thing to do today."

| Due date | Points |
|---|---|
| Overdue | +105 |
| Due today | +90 |
| Due tomorrow | +75 |
| Due within three days | +60 |
| Due within seven days | +45 |
| Due within two weeks | +30 |
| Due within thirty days | +15 |
| Due beyond thirty days, or no due date | +0 |

| Priority | Points |
|---|---|
| High priority | +14 |
| Medium priority | +5 |
| Low priority | +0 |

The due-date ladder climbs in steps of 15, and priority tops out at 14 — one point short of a full step. That gap is deliberate: no amount of priority can ever lift a task over a nearer deadline. A High priority task with no due date, or one due nine months from now, scores 14. A Low priority task due within the month already scores 15, and beats it. Time sets the ceiling; priority only breaks ties between tasks that are already similarly urgent.

The scores still stack within a tier. A High priority task due today scores 104. An overdue task of any priority scores at least 105 and will continue appearing as the Main Quest until you resolve it, archive it, or make peace with its existence.

The Council does not consider how long the task will take, how much you dread it, how many times you have quietly moved it to tomorrow, or whether finishing it would actually matter. Those are judgment calls. The Council only counts points.

The second-highest scoring task is displayed as the Recommended Next Quest — a polite suggestion from an entity that has never experienced a Tuesday afternoon.

The Council only lets tasks compete for Main Quest, Recommended Next Quest, Quick Wins, or Upcoming Threats if they are overdue, undated, or due within your configured planning horizon — 15 days by default. A task due a month out still scores exactly as the table says, but it cannot be crowned "the single most important thing to do right now" until it's actually close, so the Command Center reflects what deserves your attention today rather than everything eventually on the calendar.

Set that horizon yourself from `[9] Settings` → Oath Calendar → **Show up to**, with `Left`/`Right`. Choose Today, Tomorrow, 1 week, 15 days, 1 month, 6 months, 1 year, or All (no limit). The setting syncs across your devices like the rest of the Oath Calendar.

Press `o` from the Dashboard to open the current Main Quest directly in its workspace.

### Scrolls and Codices
Notes are scrolls organized into codices — thematic collections tied to your projects. Write in Markdown, search across your full knowledge base, and share scrolls with your fellowship.

### Campaign Atlas
Every Campaign has an **Atlas** for mapping ideas, decisions, and possible paths. Create multiple Charts and open one in **The Cartographer**, a keyboard-first tree editor. Branches can be nested, folded, marked, renamed, reordered, and shared through the same encrypted device and Fellowship sync as the rest of the Campaign.

In the native app, open section `5` in a Campaign. Use `n` for a new Chart or sibling branch, `a` for a child branch, `e` to rename, `Space` to mark, `Enter` to fold, `J`/`K` to reorder, `y` to copy the indented Chart, and `x` to export Markdown, text, self-contained HTML, and PDF files.

Atlas marks and colors: `t` cycles ✓, ✗, and no mark; `#` toggles sibling numbering; `Alt+↑`/`Alt+↓` add or remove stars. `H` hides a branch and `Ctrl+H` shows or hides hidden branches. `B` opens a 16-color picker (`0` clears the color); a color choice applies to the selected branch and all descendants, including their connectors. New children inherit their parent's color.

Atlas view controls: `Ctrl+arrows` pan, `c` centers the active branch, `C` locks or unlocks the center, `m` or `~` selects the root, and `g`/`G` select the first or last visible branch. `w`/`W` adjust node width, `z`/`Z` adjust line spacing, and `|` toggles aligned levels. Search Everywhere (`/`) also finds Atlas charts and branches, Treasury entries, accounts, categories, and Codex folders.

### Zen Tree
Every completed task waters a Zen Tree that lives in your dashboard. It grows through stages across hundreds of levels. It is the most honest measure of your consistency.

### Hall of Legends
Rare relics drop during long focus sessions. Legendary titles unlock through extraordinary milestones. The Hall of Legends displays everything you have earned — and what is still out of reach.

### Focus Sessions
Full-featured focus timer with selectable durations, ambient soundscapes (Rain, Pines, Ocean, Lo-Fi, and more), and automatic XP rewards for completed sessions. Your music stays with you across sessions.

### Great Chronicle
A unified activity log showing your achievements, task completions, fellowship messages, and realm-wide events in a single scrollable feed. History is written by those who show up.

### Hero Classes
Choose your calling at character creation. Six distinct classes — Task Paladin, Code Warlock, Mind Sage, Systems Architect, Time Chronomancer, Arch Accountant — each with unique passive bonuses, power trees, and specialization paths that reward playing to your strengths.

### Living Chapters
Cooperative world events that unfold in real time across all players. The realm's story advances only when its heroes contribute. Each chapter unlocks lore, memory fragments, and chronicle entries that become part of the permanent record.

### Relics
Collectible items discovered through focus sessions and long-form work. Each relic carries a unique description and rarity tier. Some are common. Some have never been found.

### Progression
Every action earns XP. XP drives levels. Levels unlock class powers, new titles, and deeper lore. Specializations let you redirect your growth. Achievements mark the moments worth remembering.

### The Treasury

Every Campaign has a Treasury — a full ledger for the money behind the work. Press `4` in a Campaign workspace to open it. You get overall and per-category budgets; Spending, Savings, and Cash accounts; income, expense, and transfer entries with vendors, due dates, payment dates, notes and recurrence; plus estimated, actual, and billable amounts on individual Quests.

The Treasury summarizes Budget, Income, Paid, Committed, Saved, and Available at a glance, warns at 80%, 90%, and 100% of any budget, tracks upcoming and overdue payments, and exports the whole ledger to CSV and JSON with `x`. Transfers move money between accounts without changing Campaign income or spending totals.

You can create any number of Spending, Savings, Cash, or Other accounts (for example, bank1 for Spending and bank2 for Savings). Press `E` to browse every account and its balance; select one and press Enter to rename it or change its type. Defaults can be edited too. To reassign an existing transaction, select it, press `e`, change the Account field (and Destination for transfers), then save. Paid transactions keep their amount, payment date, and history; account balances recalculate immediately. This corrects where a transaction was recorded. Use a Transfer entry when money actually moves between accounts.

Choose the currency your Campaign works in — **USD** or **MXN**:

- Press `$` in the Treasury to switch. Amounts display with the currency symbol and thousands separators (`MX$1,234,567.89`).
- Questline does not convert between currencies. It has no exchange rate and never invents one. You pick the denomination you are working in, and the numbers stay exactly as you entered them.
- Switching relabels the existing ledger rather than converting it, so totals never silently mix denominations. The Chronicle records the switch.

Currency is per Campaign, so different Campaigns can be kept in different currencies.

Treasury keys: `r` show all transactions from every month (clear filters), `Home`/`End` first/last transaction, `n` record, `e` edit, `d` delete, `a` approve, `p` settle payment, `f` filter by transaction type, `F` filter by status, `g` filter by account, `s` sort, `A` add an account, `E` view all accounts and edit their name/type, `B` budgets, `c` categories, `$` currency, `x` export. Press `$` on a Quest in the Ledger to set its costs.

Press `E` to manage accounts: select one with ↑/↓, press Enter to rename it or change its type, `A` to add one, or Delete to remove an unused account. Deletion requires a zero balance and no transaction history, including planned, cancelled, transferred, or deleted entries. Unused default accounts such as Savings can also be removed and stay removed after syncing. Workspace footers show primary actions and keep `F1` visible for the full contextual shortcut reference, even on narrow terminals.


### Encrypted Sync and Fellowship

Questline now has an encrypted sync path for private data. Your tasks, notes,
projects, journals, and progress are encrypted on your device before they are
uploaded. The server stores encrypted data and does not receive your account
decryption key.

Encrypted sync works across the CLI and web app. A Transfer Code can move your
identity to another trusted computer so it can derive the same encryption key.
Treat that code like a master password: anyone who gets it can access your
encrypted data.

Fellowship projects use their own project key. Members receive encrypted key
envelopes, project routes are opaque, and removing a member rotates the key so
the old route can no longer receive new edits. A project becomes local again
when its last companion is removed.

Shared Campaigns now include a keyboard-first teamwork loop:

- Exchange the public **Companion Key** and compare its short fingerprint.
- Use Fellowship **My Quests** (`y`) to see assigned work across Campaigns.
- In the Quest Ledger, use `a` to manage Quest bearers, `g` to advance a
  Quest Stance, `Shift+G` to move it back, and `c` to convene the encrypted
  **Quest Council**.
- Quest Council mentions bind to stable Companion Keys. Authors can revise with
  `Ctrl+E` or withdraw with `Ctrl+D` while retaining a sync tombstone.
- Fellowship **Council Notices** (`b`) provide deep-links, filters, read/unread
  controls, and account-encrypted read-state synchronization.
- Owners and Stewards administer assignments. Companions work and discuss;
  Observers remain read-only in Quest Councils.
- Fellowship **Treasury** (`t`) shows a shared Campaign's totals, who recorded
  each movement, and exactly what your own role may do.

Decrypted notice and discussion content stays on trusted clients. The server
receives encrypted payloads plus unavoidable routing metadata, never a plaintext
Quest or Council message.

#### Treasury in a Shared Campaign

The whole Treasury syncs end-to-end encrypted. In a shared Campaign every
treasury event — the Campaign treasury, ledger categories, category budgets,
ledger entries, and Quest financials — is sealed with that Fellowship's project
key and routed through its opaque route. In a private Campaign the same data
uses your account key. The server stores ciphertext; it never receives an
amount, a vendor, or an entry title in the clear.

Money deserves separation of duties, so whoever records a cost is not who
approves or settles it:

| Action | Owner | Steward | Companion | Observer |
|---|:---:|:---:|:---:|:---:|
| View Treasury | Yes | Yes | Yes | Yes |
| Record entry | Yes | Yes | Yes | No |
| Edit/delete own Planned entry | Yes | Yes | Yes | No |
| Edit/delete any entry | Yes | Yes | No | No |
| Approve entry | Yes | Yes | No | No |
| Settle payment | Yes | Yes | No | No |
| Change entry date | Yes | Yes | No | No |
| Set budgets | Yes | Yes | No | No |
| Manage categories | Yes | Yes | No | No |
| Switch currency | Yes | No | No | No |
| Quest estimated/actual cost | Yes | Yes | Yes | No |
| Quest billable amount and payment status | Yes | Yes | No | No |

A Companion owns an entry only while it is still `Planned`. Once it is approved,
paid, or cancelled it belongs to the Owner and Stewards. Authorship is recorded
as the author's Companion Key when the entry is created and never changes, so
editing someone else's entry does not transfer ownership of it. The status field
in the entry form is not a shortcut either: saving anything other than `Planned`
requires the right to approve or settle. The same goes for the entry's date —
editing an entry shows a Date field (`YYYY-MM-DD`, `today`, `tomorrow`, or
`in N days`) so an Owner or a Steward can correct or backdate when a movement
actually occurred; a Companion can still edit their own Planned entry, but the
date itself is Owner/Steward-only and reverts if they try to change it.

The Treasury footer only advertises the shortcuts your role can actually use,
and the Quest Codex (`?`) grays out the rest.

You can also turn cloud sync off and use Questline locally. The local-only
choice also lets you quit without waiting for a sync operation.

The encrypted rollout is additive for now. Older accounts can continue using
the legacy path while they migrate. The encrypted server database is separate
from the old database so the migration can be verified and rolled back safely.

---

## Living Chapters — The Realm Moves When You Do

Questline is not a solo game.

Every player who runs Questline is part of the same realm. And that realm has a story that only moves when its heroes work.

**Chapter One: The Notification Swarm** is live.

The realm is under siege by an endless flood of interruptions — alerts, pings, distractions without end. The only answer is focus. Every task completed, every focus session run, every ritual honored, every reflection written, every Zen Tree watering — all of it counts toward the chapter's collective objectives.

When the chapter closes:

- Every contributing hero receives 5,000 XP.
- New lore entries unlock across the Library.
- Memory fragments surface for those who earned them.
- A permanent chronicle entry is written into the realm's history.
- The next chapter begins.

The Great Chronicle screen shows exactly where the realm stands. You can see other heroes' contributions, watch objectives tick forward in real time, and know that your work — however small — is part of something larger.

This is not a leaderboard. There are no winners. The realm succeeds or it does not, and that depends entirely on whether its people show up.

---

## Why Questline Exists

I was tired of productivity apps that felt like spreadsheets with notifications.

Every tool I tried was well-designed, well-intentioned, and somehow managed to make the act of organizing my work feel worse than just doing the work. The lists grew. The backlogs multiplied. The dashboards became things I avoided opening.

I started building Questline as a personal experiment. What if tasks had weight? What if finishing something felt like actually finishing something — not just moving a card from one column to another?

Tasks became quests. Notes became scrolls. Projects became campaigns with milestones and boss encounters. A small tree appeared on the dashboard and started growing every time I completed something. I found myself completing tasks just to see it grow.

What I did not expect was the world.

The lore started as flavor text. The chronicle started as a debug log. The Living Chapters started as a thought experiment about whether a productivity app could have a narrative. Somewhere along the way, Questline stopped being a productivity tool and became a world.

It is still a productivity tool. It tracks your tasks, manages your notes, runs your timers, and keeps everything in a local SQLite database that belongs entirely to you. But it is also something else — a place you return to, a character you build, a story you are part of whether you know it or not.

Build something. The realm is watching.

---

## Installation

### Linux and macOS

```bash
curl -fsSL https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.sh | bash
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.ps1 | iex
```

### Cargo

```bash
cargo install questline
```

### Upgrading from v1.1.3

Install v2.0 normally and launch Questline without `--profile`. The installers
replace only the executable; they do not remove the existing database,
`identity.key`, or `config.toml`. The default v2.0 launch uses the same
`questline.db` location as v1.1.3.

Before the first schema migration, Questline creates and verifies a
SQLite-consistent `questline-pre-v2.0.db` snapshot beside the live database.
This backup includes committed WAL data and is never overwritten. The upgrade
then adds the v2.0 tables and columns in place while retaining the user,
Campaigns, Quests and steps, Scrolls and Codices, journals, progression,
rituals, milestones, settings, Fellowship records, and local sync history.

`--profile <name>` intentionally opens an isolated profile directory. Do not
add that option during the first post-upgrade launch unless you want a separate,
empty profile.

If the account still uses the v1 plaintext cloud protocol, v2.0 asks which
computer holds the authoritative copy before publishing a complete encrypted
snapshot. Choose the computer with the fullest local data. The encrypted server
uses a separate database, and the legacy cloud history remains available during
the migration/rollback window until the replacement snapshot is confirmed.

---

## Community

Questline is actively developed and shaped by the people who use it.

If you run into a bug, have an idea, or just want to tell someone that a bonsai tree on a terminal made you more productive — you are in the right place.

- **Bug Reports**: Open an issue on [GitHub](https://github.com/gibranlp/Questline-cli/issues)
- **Feature Requests**: Start a discussion or open an issue with the feature label
- **General Feedback**: Use the in-app report tool (`R` on the About screen) to send feedback directly

Every report is read. Every suggestion is considered. The direction of Questline — including its future chapters — is shaped by the people who live in it.

If you find it useful, a star on the repository goes a long way toward helping other heroes find it.

---

## License

Questline is released under the MIT License.

You are free to use, modify, distribute, and build upon the project in accordance with the terms of the license.

If Questline helps you on your adventures, consider starring the repository and sharing it with fellow heroes.

---

## Changelog

### v2.0.5 — Campaign Sharing

- Invite Companions to a specific campaign from the CLI or from the SpectrumOS Questline widget.
- Refresh Fellowship invitations during background sync and apply accepted invitations without overwriting newer campaign data.
- Protect shared Scrolls against stale edits and enforce read-only access when saving.

### v2.0.4 — Music and Savings
*November 26, 2026*

- Browse and play your Stash music library directly in Questline.
- Track savings accounts, invested funds, and estimated interest in Treasury.
- Hydration reminders respect updated settings, focus sessions, and daily goals.
- Keep the CLI up to date with changes made through SpectrumOS widgets.

### v2.0.3 — Profiles Across Every PC

- Reliable encrypted sync with durable local changes, retries, transactional imports, and safer shutdown.
- Independent encrypted profile backups, guarded identity/file restores, and private Transfer Codes.
- Portals: shared Favorites, categories, and visit counts across Questline and SpectrumOS.
- Background syncing with Questline closed and shared Cloud Sync/Auto Sync controls.
- SpectrumOS profile export, backups, restore previews, and safe completed-task pruning.
- Updated bundled SQLite to include the upstream WAL-reset corruption fix.

### v2.0.2 — The Backlog Has Learned to Knock
*October 17, 2026*

- SpectrumOS shell actions announce actual XP gains, level-ups and newly unlocked achievements. The hero gets the reward; the backlog gets the memo.
- Background Swarm and hydration reminders work with the terminal closed and pause while the full app is open, keeping the Swarm from forming a committee.
- SpectrumOS water reminders show daily progress, stay blue until dismissed or handled with **Drink**, and use Questline's native hydration log and daily rewards. Swarm cards stay purple.
- Reminder hours, interval, daily target and focus pauses follow existing Questline settings. Dismissal records no drink; repeated actions cannot count the same reminder twice.
- Pending water reminders survive service restarts. Autosaved shell creations reuse their IDs, preserving drafts without spawning duplicate quests, scrolls or Treasury entries.

### v2.0.0 — Encrypted Fellowship
*Unreleased*

- Private sync-v2 encrypts content with AES-256-GCM before it leaves the CLI or
  browser.
- Every stored encrypted event carries a durable Ed25519 author signature. The
  signature covers the complete envelope, including ciphertext, nonce, scope,
  route, device, and author identity, and is verified before decryption.
- Rust and WebCrypto use the same identity-based key derivation, so trusted
  devices can restore the same account data.
- Encrypted snapshots replace previous backups instead of duplicating the full
  history on every export.
- A trusted signed snapshot performs a per-account cutover: old unsigned account
  history is retired, future unsigned writes are rejected, and clients reject
  unsigned pulls without rewriting Fellowship authorship.
- New-device restore, migration, cursor recovery, replay protection, and
  suspicious remote-page quarantine are safer.
- Fellowship projects use per-project encryption keys and opaque routing IDs.
- Invitations contain encrypted project details and are checked before they are
  accepted; repeated acceptance is safe after a crash.
- Removing a Fellowship member rotates keys and routes. Removing the last
  companion returns the project to local mode.
- Production security checks cover request replay, duplicate event IDs,
  ciphertext substitution, cross-identity forgery, concurrent invitation
  acceptance, interrupted rotation rollback, removed-member revocation,
  retired-route write rejection, and replacement-route delivery isolation.
- Sync Settings show the active protocol and provide a local-only mode.
- The webapp now protects Markdown previews, browser key storage, account cache,
  and encrypted API envelopes more carefully.
- The existing legacy sync path remains available during migration. It will be
  removed only after the encrypted rollout and compatibility window are complete.
- Added Companion Key fingerprints, cross-Campaign My Quests, Quest bearers,
  six Quest Stances, encrypted Quest Councils with identity-backed mentions,
  and actionable Council Notices.
- Council Notice read state synchronizes as a separate account-encrypted opaque
  entity; decrypted notice text remains local.
- Owner/Steward assignment administration is enforced from signed event
  metadata, and Quest Council authorship is checked against the event signer.
- Production retention checks found no private-field markers in available API,
  admin, PHP error, or Apache logs; no migrated account retains a legacy backup;
  and encrypted event storage contains ciphertext rather than JSON plaintext.
- The server still sees routing metadata such as account, device, event, entity,
  operation, timestamp, approximate size, and sync frequency. Questline therefore
  describes this as end-to-end encrypted content, not zero metadata knowledge.
- Legacy plaintext history remains intentionally available for unmigrated users
  and rollback. It must not be deleted until migration is complete, the rollback
  window closes, runtime and migration database credentials are separated, and
  hosting-provider snapshot retention is confirmed.

**Campaign planning and exploration:**

- Added private Campaign starter templates for Software Release, Content Sprint,
  and Event Launch workflows, available from the Campaigns screen with a
  keyboard-first preview and confirmation flow.
- Campaign structure can be exported and imported as a versioned, identity-free
  JSON blueprint. Portable templates exclude sharing state, identities,
  assignments, completion history, comments, notes, activity, dates, and
  encryption keys.
- Added preview-first local `.ics` calendar import. Calendar events become
  due-dated Quests only after explicit confirmation, repeated imports are
  idempotent, and reconciliation must be requested explicitly.
- Calendar reconciliation updates event-controlled titles, descriptions, and
  due times while preserving Quest priority, completion, XP, and assignments.
  Cancellations remain visible without deleting or completing the Quest.
- IANA calendar timezones and daylight-saving transitions are resolved before
  import, with malformed, ambiguous, and nonexistent times rejected safely.
- Added the native credential-vault foundation required for future authenticated
  calendar subscriptions. Provider login remains disabled until its OAuth and
  export-isolation security checks are complete.
- Somewhere beyond the usual menus, a class-specific terminal Easter egg now
  waits for heroes who uncover the Forgotten Archive.
- Heroes who carry a record out of the Archive find an unsigned note describing
  a floor below it. The floor is not catalogued. It answers to its own name, it
  is windowless, and it opens only for those who type the right thing.

**Campaign Treasury:**

- Added the Campaign Treasury: overall and per-category budgets, income and
  expense entries with vendors, due and payment dates, notes and recurrence,
  Quest-level estimated, actual, and billable amounts, budget warnings at 80%,
  90%, and 100%, upcoming and overdue payment tracking, and CSV/JSON export.
- Each Campaign chooses whether it works in USD or MXN. Questline performs no
  currency conversion and holds no exchange rate; switching relabels the existing
  ledger so totals never mix denominations silently, and the Chronicle records
  the change. Amounts render with the currency symbol and thousands separators.
- The full Treasury now syncs end-to-end encrypted. Shared Campaigns seal every
  treasury entity with the Fellowship project key and its opaque route; private
  Campaigns use the account key. Verified by round-trip tests that assert no
  entry title, vendor, or category name appears in cleartext on the wire, and
  that a wrong Fellowship key cannot open a treasury envelope.
- Treasury permissions now follow Fellowship roles, with separation of duties:
  Companions record their own entries and may amend them only while `Planned`;
  Owners and Stewards approve, settle, budget, and manage categories; only the
  Owner switches the Campaign currency; Observers audit but never alter. Entry
  authorship is stored as the author's Companion Key, is set at creation, and is
  immutable, so editing another member's entry never transfers ownership.
- Fellowship gained a **Treasury** tab (`t`) showing a shared Campaign's totals,
  who recorded each movement, and the permission matrix with your own role
  highlighted. The Treasury footer and Quest Codex now hide or gray out the
  actions your role cannot perform.
- Fixed a treasury sync defect that could lose data silently: a ledger row whose
  Campaign, category, or Quest had not arrived yet was dropped permanently while
  the sync still reported success. Such a row is now reported and retried on the
  next sync.
- Fixed an Observer in a shared Campaign being able to queue a treasury write the
  server rejects. Because that rejection rolls back the entire push batch, one
  such edit previously stalled that account's whole sync.
- Fixed `p` in the Treasury pausing audio instead of settling a payment, and `s`
  stopping audio instead of sorting the ledger. Both shortcuts were shadowed by
  global audio keys and had never worked.

**Cross-device sync:**

- XP history, daily quests, streaks, and hydration now sync across devices on
  the same profile — previously they stayed stuck on whichever PC earned them.
- Daily quests are now generated deterministically per day, so every device
  gets the same 5 quests instead of each PC rolling its own random set.
- Fixed a bug where Zen Tree progress could silently fail to sync because of a
  random per-device ID mismatch, and where a tree that had already reset for a
  new day could have yesterday's watering count resurrected by an older device.
- Removed the unused `daily_quests` table and model (dead code).

**Release-hardening pass:**

- The full encryption implementation was audited against the design: private
  sync-v2, HKDF account keys, AES-256-GCM with fail-closed decryption, the
  four-layer replay protection, protocol lock, Transfer-Code migration and
  new-device restore, and Fellowship key rotation/removal were all verified in
  code.
- CLI ↔ web cryptographic interoperability is now locked by shared test vectors
  in the CLI itself: the account key derivation, the Fellowship X25519 public
  key, and a browser-produced key envelope all decrypt and verify byte-for-byte
  in the Rust client, so encrypted data stays portable across devices.
- Fixed a specialization XP bug: task-focused specializations (Bug Hunter,
  Execution Knight, and their class equivalents) now grant their +10% bonus on
  every quest and task completion, not only high-priority ones.
- Removed unreachable key-handling code and repaired the test suite so it runs
  clean, keeping unrelated failures from masking a real encryption regression.

**Fellowship, Currency, and Sync Hardening:**

- Fixed the Dashboard's Fellowship widget counting unread Chronicle messages
  and Council Notices from private, non-shared Campaigns toward its Unread and
  Mentions totals. Both are now scoped to shared Campaigns only, matching the
  rule that Fellowship is for shared projects.
- Campaign Currency now offers five more denominations — EUR, GBP, CAD, AUD,
  and CHF — alongside USD and MXN. As before, Questline performs no currency
  conversion; switching only relabels the existing ledger.
- Fixed a crash risk where a malformed or malicious hex field in a sync
  server's response could panic the client instead of being rejected as an
  invalid key envelope.
- Cloud Sync Reset now re-confirms the remote Fellowship history was actually
  replaced after the snapshot upload, instead of trusting a successful
  response alone.
- Fixed a queued Quest assignment change that could survive a Fellowship
  access revocation and go out under the wrong encryption scope on the next
  sync.
- Removing a Companion from a Fellowship now also clears their assigned
  Quests, so those Quests correctly reappear in Council Briefing's workload
  breakdown and unassigned queue instead of silently vanishing from both.
- Fixed the Command Center dashboard mislabeling a High-priority Quest due
  more than a month out as demanding immediate action instead of showing its
  actual due-date urgency.
- Task-list filters (My Quests, Assignee, Unassigned, Blocked, Review) in a
  Campaign workspace no longer query the database once per Quest on every
  render frame, fixing a performance drag on larger Campaigns.
- Sync now caches a shared Campaign's encryption key once per push batch
  instead of re-reading it for every pending change, speeding up syncing a
  large batch of offline edits.
- Removed duplicate encrypt/decrypt helper functions in the sync engine that
  had drifted into two names for the same operation.
- Fixed yank/copy in the Notes editor (and other Copy to Clipboard actions)
  silently failing under WSL: the clipboard helper now detects WSL at runtime
  and hands text to Windows via `clip.exe` (falling back to PowerShell's
  `Set-Clipboard`) instead of only trying Linux tools like `wl-copy`/`xclip`
  that have no display to talk to. It also checks that the clipboard command
  actually succeeded instead of just that it launched, so a failed copy is no
  longer reported as if it worked.
- Added mouse support to the Notes editor on Windows, macOS, and Linux:
  click to place the cursor, click-and-drag to select text, double-click to
  select a word, and scroll wheel to scroll. Right-click pastes from the
  system clipboard, backed by a new cross-platform clipboard-read helper
  (`pbpaste`/PowerShell `Get-Clipboard`/`wl-paste`/`xclip`/`xsel`) alongside
  the existing copy helper. Scroll-wheel support was also added to the About,
  Great Chronicle, and Library screens. Click-to-select in other list screens
  is planned as a follow-up.
- Extended click-to-select to the Archive, Gateway, Great Chronicle,
  Onboarding, Hall of Legends, and Focus screens: clicking a row/option/card
  now does what Enter or Up/Down would have — e.g. clicking an Archived
  Campaign selects it, clicking a Gateway option activates it immediately,
  and clicking either side of the Great Chronicle moves focus between the
  Realm Activity feed and the Chapter panel.
- Extended click-to-select to Campaigns and the Command Center: both lists
  interleave non-selectable rows (the pinned "All Campaigns" entry and a
  "Shared Campaigns" divider; "-- Quick Wins --"/"-- Sidequests --"/"--
  Daily --" dividers) among the real, clickable ones, so clicking now maps
  the row you actually clicked back to the right campaign or quest instead
  of an off-by-however-many-dividers-are-above-it one.
- Extended click-to-select to Soundscapes, the Lore Library, and Settings:
  click a source to select it (and, under Local Folder, click a track or
  Random Shuffle in the nested list); click a category, entry, or the
  details pane in the Library to move focus there; click a theme, an
  Alerts & Audio row, or an Oath Calendar row in Settings to focus it (a
  click only selects — several of those rows are live toggles, and a
  misclick flipping one would be worse than requiring the existing
  Enter/Space keys to commit).
- Extended click-to-select to Character, Sync, and tab-switching in
  Fellowship: click an Adventure Log entry (even the hand word-wrapped,
  variable-height ones) or a Reflections row to select it, or the
  Reflection Detail pane to focus it; on Sync, click "Press [Enter] to
  Sync Now", the Cloud Sync row, or the Auto Sync row to activate them
  immediately, same as their keybindings (Sync has no existing selection
  index at all, unlike every other screen here, and most of it is
  read-only stats text with no keyboard action to hook into — only these
  three rows got a click target); in Fellowship, click a tab to switch to
  it and click a row in that tab's list — Shared Campaigns, Invitations,
  Companions, My Quests, Council Notices, or the Chronicle chat transcript
  itself — to select it (Activity and Treasury are read-only, nothing to
  select there). Chat messages are variable height and manually scrolled
  rather than a real list widget, so a click maps the screen line back to
  whichever message's line range it fell in. Project Workspace is now fully
  covered too: click a sidebar row to jump straight to that tab (same as
  pressing 1-5), and click within whichever tab is open — a quest in Tasks,
  a milestone (including its requirement sub-rows) in Overview, a ledger
  row in Treasury, a chronicle entry in Journal, or a scroll (skipping
  non-selectable "── Unassigned ──" dividers) or the preview pane in Notes.
  The Tasks tab's Kanban/quest-board view — a separate rendering mode from
  the list view, 6 status columns of cards — is clickable too: click any
  card in any column to select it. This closes out Phase 2 entirely — every
  list, table, and menu in the app now supports click-to-select.
- Added double-click-to-open on top of click-to-select on Campaigns,
  Dashboard, Project Workspace (including Kanban), Fellowship, Character,
  Sync, Focus, Soundscapes, the Lore Library, Settings, the Archive, and
  Onboarding — every screen where a keyboard action beyond plain selection
  already existed. Double-clicking a row now does what Enter (or, for a
  Treasury entry, 'e'; for a Class Quest, Space; for an archived Campaign,
  'r') would have — open a Campaign into its War Room, open a Quest's edit
  modal or drill into its steps on the Kanban board, open a Scroll in the
  Editor, open a Treasury entry, accept a pending Fellowship invitation,
  jump to a Council notice's target, open a "My Quests" entry in its
  Campaign, jump straight to a Reflection's detail pane, start a Focus
  session with whichever duration/Campaign/Quest/Soundscape is currently
  selected, play a Soundscape (or a Local Folder track), start/complete a
  Class Quest, apply a theme or flip an Alerts toggle in Settings, restore
  an archived/completed Campaign, or confirm a class and finish
  Onboarding. Rows with no existing keyboard "open" action (the pinned
  "All Campaigns" row, Journal, Milestones, Companions, Chat messages, the
  Adventure Log, Sync's already-immediate toggles, every Library category
  besides Class Quests, and Settings' Sound Volume/Oath Calendar rows,
  which are +/- adjustable rather than Enter-activated) are unchanged —
  double-click stays a no-op there beyond selecting. Archive's Delete
  action stays keyboard-only on purpose: double-click mirrors 'r' (restore
  — reversible, one step) rather than Delete (permanent, and already
  gated behind its own confirm modal). Great Chronicle, Hall of Legends,
  and Gateway are the only screens left without it: the first two have no
  "open" action to mirror at all beyond moving focus/selection, and
  Gateway already activates on the very first click, same as Sync. Also
  fixed a pre-existing bug where pressing Enter on Fellowship's Chat tab,
  when no Campaign is shared yet, never actually marked its fallback
  notification read — the branch handling that case sat after an
  unconditional `active_screen == Fellowship` arm that always matched
  first, so it could never run.
- Added scroll-wheel support to the 13 screens that had none: Archive,
  Onboarding, Hall of Legends, Focus, Campaigns, Dashboard, Soundscapes,
  Settings, Character, Fellowship, and Project Workspace (Editor, Great
  Chronicle, and Library already had it).
  The wheel now does exactly what Up/Down/'k'/'j' already did on each
  screen — cycling a selection with the same wrap-around, or scrolling a
  raw offset with the same clamp, as the keyboard. Multi-pane screens route
  the wheel to whichever pane makes sense for that screen: Character and
  Project Workspace's Scrolls-tab preview target the pane the cursor is
  actually over (matching their click behavior); Focus and Settings target
  whichever field/row is currently focused, regardless of cursor position
  (matching Great Chronicle/Library's existing convention); Fellowship's
  always-visible left Campaign list scrolls independently of whichever tab
  is active, while its sub-list (Invites/Companions/My Quests/Council/Chat)
  scrolls whatever that tab is currently showing — including the Chat
  transcript's message-browsing cursor, which has no raw scroll offset of
  its own to begin with. Gateway and Sync need no scroll wheel at all —
  Gateway's 2 options both fit on screen with nothing to page through, and
  Sync's rows are static stats/toggles, not a navigable list.
- Added basic mouse support to modals — all 63 `ModalType` variants, which
  were previously 100% keyboard-only (every mouse event was swallowed
  outright while any modal was open). Clicking outside a modal's popup now
  cancels it, exactly like pressing Esc — including a handful of modals
  where Esc isn't a pure discard (`NewProject`/`EditProject` actually save
  the draft on Esc; `EncryptionMigrationPrompt` and `UpdateAvailable` have
  their own Esc side effects) — clicking outside faithfully reproduces
  whichever of those a modal's own Esc keybinding already does, rather than
  inventing new "cancel" behavior. Confirm-style dialogs (Archive/Delete/
  Conquer a Campaign, remove a Companion, prune old Quests, clean up local
  history, and 5 more) now have real Yes/No button targets: clicking Yes
  confirms and clicking No cancels, matching Enter/Esc exactly, and
  clicking the dialog's message text (not a button) is an inert no-op
  rather than an accidental confirm. `EncryptionMigrationPrompt` and
  `HydrationReminder`, which offer three choices instead of two, get three
  real buttons the same way. `QuitConfirm` is the one holdout still using a
  single click-anywhere-inside zone, since its hint text ("Are you sure you
  want to quit? [Y/N]") has no separate Yes/No substrings to split a
  button out of. List-picker modals (Theme, Milestone Tier/Template, Assign Quest, Refile
  Codex/Quest/Scroll, Council Briefing, Share Scroll/Journal permissions,
  and more) support clicking a row or item to select it, same as Up/Down —
  never confirming/activating it, matching how click-to-select already
  works everywhere else in the app. Progress modals (Cloud Backup/Sync/
  Restore) only become clickable once they're actually done — clicking
  one mid-run does nothing, same as any key. Three list-pickers
  (`RefileTask`, `SelectProjectForAction`, `RefileScroll`) use ratatui's
  auto-scrolling list widget; clicking correctly accounts for that scroll
  by replicating ratatui's own "keep the selection visible with minimal
  scroll" formula, so a click still lands on the right row even once the
  list has scrolled. Clicking a field inside the 9 multi-field forms that
  have one (`NewProject`/`EditProject`, `NewTask`/`EditTask`,
  `TreasuryEntry`, `TreasuryBudget`, `TaskFinancials`, `DailyReflection`,
  `NewRitual`, `InviteMember`, `HydrationSettings`) now jumps keyboard
  focus there, same as Tab — including disambiguating Priority/Due-Type/
  Due-Value on `NewTask`/`EditTask`, which all share one row and need
  their horizontal position, not just which row, to tell apart. Of those
  fields, the ones with real mid-string cursor state — Campaign Name/
  Description, Quest Title, and Treasury Title/Amount — also move the
  cursor to the exact character clicked, same as clicking mid-line already
  does in the Notes editor, rather than only focusing the field. Quest
  Description is the one holdout still click-to-focus-only: unlike every
  other field here, it has two divergent rendering/scroll models of its
  own (a soft-wrapped-and-scrolled plain-text fallback, and a separate
  vim-style editor overlay once it matches the field's content), neither
  of which is the simple shape every other cursor-capable field has, so
  repositioning its cursor mid-text was left out of this pass. Actually
  typing into a field stays keyboard-only. Implementation note: unlike
  every other screen's click support, a modal's popup bounds are
  recomputed fresh from the same layout math its own render code uses,
  rather than captured during rendering — no existing render function
  needed to change to add this, at the cost of the two staying in sync by
  convention rather than by construction.
- Added mouse support to the task calendar (the month-grid date picker
  opened from a Quest's due-date field, or the campaign planner opened
  with `C`): click a day to select it, same as the arrow keys; double-
  click a day to confirm it, same as Enter/Space (opens a new Quest
  seeded with that date in planner mode, or writes the date back into the
  Quest modal that opened the picker); click outside the calendar to
  cancel it, same as Esc.
- Closed out the last two mouse-support gaps. The Prologue's final page
  has a real "Don't show this again" checkbox (previously `x`-only) that's
  now clickable too. The About screen's title bar visually reads `[R] Send
  Report` like a button; it's now a real click target that opens the Bug
  Report modal, same as pressing `r` — and the scroll wheel now also
  scrolls its two panels, matching the arrow keys. Its `[Support]` label,
  right next to it, deliberately stays unclickable: it isn't wired to any
  key on this screen either, a pre-existing gap the mouse-support pass
  didn't invent and isn't the place to fix. Every other screen was
  reviewed and found to need nothing further: Intro is a splash screen any
  key/click already dismisses identically, and Restore is a single
  always-focused text field with nothing else to click.

**Dashboard Layouts, Chronicle Editing, and a Bug-Fix Pass:**

- **New Dashboard looks:** Press `m` on the Dashboard to switch between 4 views — the classic layout, a Journey Map (your tasks shown as a trail), Today's Agenda (tasks grouped by how urgent they are), and a Deadline Timeline (a calendar strip of what's coming up). Whichever one you pick is remembered the next time you open Questline.
- **Consistent Dashboard deadlines:** Every Command Center layout now displays
  due dates as `11-sep-2026`, and Quick Wins are ordered by their nearest due
  date with undated work last.
- **Cleaner recurring Quests:** A new occurrence carries forward only unfinished
  steps. Completed steps remain part of the finished occurrence instead of
  reopening in the next week, month, or year.
- **Sync keeps moving through conflicts:** Malformed remote events are
  selectively quarantined while valid events in the same cloud page continue
  to apply. Handled conflicts no longer disable automatic sync.
- **Smaller, calmer reminders:** The hydration reminder uses a compact centered
  panel, and Notification Swarm alerts disappear after ten seconds.
- **Treasury accounts and savings:** Every Campaign starts with Spending,
  Savings, and Cash accounts, supports custom accounts and neutral transfers
  between them, and shows Saved plus individual account balances. Account
  assignments are included in encrypted sync and CSV/JSON exports. Income,
  expense, transfer, and adjustment categories are kept separate; changing an
  entry's type immediately switches its category choices. Built-in income
  categories include Salary, Bonus, Freelance, Business Income, Investment
  Income, Interest, Rental Income, Gift, Refund, and Other Income. Custom
  categories choose their transaction type when created.
- **Safe upgrade from v1.1.3:** The normal launch keeps using the historical
  database, identity, and configuration paths. Before migrating the schema,
  Questline writes and verifies a one-time `questline-pre-v2.0.db` snapshot
  that includes committed WAL data, then preserves all legacy records in place.
- **Edit Chronicle entries:** Press `e` on a Chronicle entry to fix or change what you wrote, instead of only being able to add new ones.
- **Water reminders no longer interrupt you:** The hydration reminder used to be able to pop up while you were writing a note, editing a task, or typing anything else — and typing would then accidentally hit its buttons instead of your text. It now waits until you're free.
- **Fixed a few crashes:** The app could close unexpectedly if the terminal window was too small, if a shared project got deleted while you were looking at it, or if your profile briefly went missing during a sync hiccup. All three are now handled safely.
- **Fixed search sometimes acting on the wrong task:** Searching for a task and pressing Enter could leave the list showing everything again while your next keypress (like Space or Delete) still acted on the filtered list underneath — meaning it could hit a different task than the one you saw on screen. This is fixed.
- **Removed leftover test data:** Users with cloud sync turned off could occasionally see fake companions and chat messages appear from an old internal testing feature that should never have run for real users. It's now removed for good.
- **Faster startup, smoother screens:** Questline now starts faster, and screens with lots of tasks or money entries (like the Task board and Treasury) respond more smoothly instead of slowing down.
- **Tidied up old code:** Removed a half-finished, never-activated Spotify feature left over from an old version, keeping the codebase cleaner.

### v1.1.3 — The Chronicle Remembers
*Released 2026-07-29*

- **Safer multi-device sync:** Sync now protects projects, quests, steps, scrolls, codices, and earned progress from older or incomplete data arriving from another device.
- **Better conflict protection:** Suspicious cloud changes are stopped before they can unlink or remove local work, and automatic sync pauses when Questline needs the user to review a problem.
- **Clearer sync health:** The Sync screen now shows local and cloud positions, remaining activity, backup state, and clearer progress while transferring a large history.
- **Stronger restore and device transfer:** Restored devices begin from the correct cloud position, automatic sync stays paused until the user is ready, and transfer codes remain locked until their backup is complete.
- **New recovery controls:** Added simple options to clean old local sync history or rebuild cloud sync from a trusted device when recovery is needed.
- **Progress is protected:** An older device can no longer reduce the hero's level or XP after newer progress has already been earned.
- **Improved shared campaigns:** Sync better preserves campaign links, step parents, scroll locations, companion work, and deletions across Fellowship devices.
- **macOS notification fixes:** Alerts now work more reliably on macOS, with better support for the notification tools available on each system and an easy alert test.
- **Improved Music screen:** Local music is easier to browse and control, the local player opens by default, and Forest, Rain, Ocean, and interface sounds received playback improvements.
- **Achievement Library:** Achievements can now be explored in the Library with their requirements, current progress, unlock dates, and missing soundscapes.
- **Hydration reliability:** Water reminders can appear over every screen, overnight schedules work correctly, and the dashboard clearly shows when hydration is paused or preparing its next reminder.
- **More keyboard navigation:** `h`, `j`, `k`, and `l` now work in more lists and menus, with clearer selected rows across themes.
- **Quick Notes:** Press `Ctrl+N` or choose Create Note from the Command Palette to open a scroll over the Dashboard, write its title, choose its campaign, and begin editing immediately.
- **Cross-campaign scroll filing:** Press `R` on a scroll to move it to another campaign, leave it ungrouped there, or file it directly into one of that campaign's codices.
- **Clearer Focus Sanctuary:** Active sessions now feature a large responsive countdown plus a quiet progress compass showing elapsed time, remaining time, completion percentage, and expected finish time.
- **Safer note editing:** `Ctrl+S` saves without closing the editor. Closing a changed scroll asks whether to save, discard, or keep editing, while an unchanged scroll closes immediately.
- **Silent note autosave:** Changed scrolls save automatically every few seconds without sounds or popups. A small `Autosaved` message appears in the editor status bar.
- **Better pasting and scrolling:** Large clipboard pastes are inserted at once, paragraphs and accented characters are preserved, wrapped text scrolls inside the editor, and the cursor remains visible without adding spaces inside words.
- **Clearer campaign totals:** The Campaigns list now labels open quests as `!(n)`, steps as `->(n)`, and scrolls as `#(n)`.
- **Quest Calendar:** Press `C` from Campaigns or a campaign workspace to view due quests from all campaigns in a full month calendar and create a new quest directly on any selected day. Due dates also anchor daily, weekly, monthly, and yearly recurring quests.
- **Quest Kanban:** Press `k` in a Campaign's Quest workspace to toggle between the detailed Ledger and a six-column stance board. The board uses the same offline Quest Stances and permissions as the Ledger.
- **Quest dependencies:** Press `l` on a Quest to link or unlink blockers. Unresolved blockers appear in the Ledger and are marked with `⛓` on Kanban cards; dependency cycles are rejected locally and during encrypted sync.
- **Council Briefing:** Press `B` in a shared Campaign for an offline team summary of blocked, review, overdue, due-soon, and unassigned Quests, Companion workload and presence, and recent activity. Enter opens the selected queue or Companion workload in the Quest Ledger.
- **Teamwork search and commands:** Global Search includes active Quest Council messages, Campaign Chronicle messages, Companions, Atlas charts and nodes, and Treasury records from the local encrypted cache. The command palette can open Atlas and Treasury, create an Atlas chart, add or color a selected branch, center a node, toggle hidden nodes, and open My Quests, Kanban, Council Briefing, blocked/review queues, and the selected Quest Council.
- **Workload and review visibility:** Council Briefing labels Companion workload as available, balanced, or overloaded and shows open/high/blocked/overdue counts. Its Awaiting Judgment panel names assignees, flags unassigned reviews, and identifies Owner/Steward review responsibility.

---

### v1.1.2 — The Command Center Holds
*Released 2026-07-26*

- **Today's Command Center:** Replaced Today's Workload with Today's Command Center, giving the dashboard tighter control over important tasks, quick wins, sidequests, and daily work.
- **Settings tab:** Added the `[9] Settings` screen for themes, alerts, audio, and Oath Calendar configuration.
- **Timezone handling:** Questline now distinguishes the user's local time from UTC server time, improving date handling across sync and shared systems.
- **Sync shortcut changed:** Global sync now uses `Ctrl+Y`.
- **Vim-like task descriptions:** Task and step descriptions now support vim-like editing controls.
- **Task save shortcut:** `Ctrl+S` now saves tasks and steps.
- **New themes:** Added new theme options, including Terminal Default, Pywal-compatible themes, and additional visual styles.
- **Step unmarking:** Steps can now be unmarked from the task editing window.
- **Word deletion shortcut:** `Ctrl+Backspace` now erases complete words.
- **OS notification icons:** Added icons for OS notifications through `notify-send`, `dunstify`, `gdbus`, `kdialog`, and `zenity`.
- **Oath Calendar:** Configure active streak days so rest days, such as Sundays off, do not break your streak.
- **Focus pause shortcut:** Active focus sessions can now be paused. You start with 1 pause, then unlock 2 at level 10, 3 at level 20, 4 at level 30, and 5 at level 40.
- **Quest burst setting:** Added a Settings option to choose the ambient effect used when finishing a quest or sidequest, including an Off option.

---

### v1.1.1 — The World Before the Swarm
*Released 2026-07-23*

- **Massive World Lore expansion:** The World Lore of Questline is now roughly 200 pages of unlockable history, covering the Realm before the Notification Swarm.
- **Book Two begins:** The Notification Swarm is now positioned as the beginning of Book Two, with the pre-Swarm world documented as its own foundation.
- **Hydration system:** Set a daily water target, get reminders, log glasses, and earn XP when the target is met.
- **Daily Adventures expanded:** Five daily adventures now generate from a broader pool, including focus sessions, full hydration, sidequests, notes, journals, tree care, and high-priority work.
- **Sync and restore improvements:** Manual sync performs fuller state reconciliation, restore avoids replaying stale history, and backup/restore progress is easier to read.
- **Fellowship sync improvements:** Shared projects now backfill existing project history for new companions instead of opening as empty shells.
- **Supporter webapp in progress:** Work has started on the donor/supporter webapp. It is not released yet, but development is underway.

---

### v1.1.0 — The Nodes Remember
*Released 2026-07-14*

- **Multi-device sync deduplication:** A new `processed_remote_events` table tracks every applied sync event. Already-processed events are skipped on subsequent syncs, ending the conflict accumulation that previously inflated counts into the tens of thousands.
- **Device heartbeat:** Each device now broadcasts its identity during every sync. All your nodes appear in the Sync screen with last-seen timestamps and online status.
- **Fellowship presence:** Companions in shared projects show as online or offline in the project companion list, chat title, and Companions tab. Presence decays after 10 minutes of inactivity.
- **Real-time companion sync:** Shared project workspaces sync every 8 seconds and trigger an immediate sync on open. Chat polling also runs in the background while working inside a shared project.
- **Companion task ownership badges:** Tasks created by companions in shared projects display their owner's username next to the task title.
- **Dashboard progression tree:** The Adventurer panel now shows your current unlocked class power and the next milestone to reach, styled in your class color.
- **New Evergrowth rendering and dashboard layout:** Updated visual presentation for the Evergrowth panel and overall dashboard structure.
- **Navigation reorder:** Sections renumbered — `6` = Fellowship, `7` = Great Chronicle, `8` = Sync Settings.
- **Sync-sealed exit:** Ctrl+C no longer quits. Pressing `q` opens the quit confirm; confirming triggers a final sync before the application closes.

---

### v1.0.9 — The Scrollkeeper Awakens
*Released 2026-07-11*

- **Vim-like note editor:** Notes now open in a full modal editor with Normal, Insert, and Visual modes. Navigate with hjkl, yank lines, delete words, undo and redo up to 100 steps. Press `?` inside any note for the full keybind reference.
- **Nested codex tree view:** Codices that contain other codices now display as an always-expanded tree. The full hierarchy is visible at a glance — no more drilling in and pressing Back to see what is inside.
- **Move codices:** A codex and everything inside it can now be relocated to any other parent codex, or moved back to the root, using the same refile flow as notes.
- **Notification wrapping:** Long notification messages now wrap cleanly inside the popup instead of being cut off.
- **Home / End in descriptions:** The Home and End keys now work in the task and step description field, jumping to the start or end of the current line.
- **Focus session attribution:** Each focus session is now stamped with the hero who completed it. The Chapter One contribution counter no longer double-counts sessions that sync across multiple devices.

---

### v1.0.8 — The Focus Session Listens Now
*Released 2026-07-06*

- **Real music visualizer:** The spectrum bars in the Focus tab now show the actual sound playing — not an animation. Every beat, drop, and frequency comes through as it happens.
- **Works with any music player:** If you use Spotify, VLC, mpv, or anything else on your system, the visualizer picks it up automatically. It reads what your speakers are outputting, so no special setup is needed.
- **Local soundscapes also visualized:** White Noise, Lo-Fi, Rain, Forest — all local soundscapes show their real frequency content in the bars.
- **Smooth response:** Bars jump up instantly when the music hits and fall off gradually, the same way a real VU meter behaves.
- **Search goes to the exact item:** Searching for a note now takes you to that note, not just its project. Same for tasks, steps, and milestones — the cursor lands on the right row.
- **Results ranked by relevance:** Exact title matches appear first, followed by partial matches, then content matches.
- **Search covers more:** Steps (subtasks) and milestones are now included in search results.
- **Press / to search:** Hitting `/` from any screen opens Search Everywhere instantly.

---

### v1.0.7 — Music, Motion, and a New Address
*Released 2026-07-01*

- **New home:** The sync server and website moved from `questline.gibranlp.dev` to [`questlinecli.com`](https://questlinecli.com). Existing users with the old URL saved will need to update it in the Sync screen.
- **Media Player tab:** Added MPRIS support — works with any player on your system. Open Spotify, VLC, Rhythmbox, or mpv and control it directly from the Music tab. No login, no setup.
- **Music visualizer in Focus:** A spectrum bar display now lives between the session options and the forecast panel. It animates while your soundscape plays and stays visible during the session.
- **Companion tree animation:** The Evergrowth in the active focus session now grows step by step from its first stage up to its current one, then holds at full growth for a moment before repeating.
- **Realm Activity feed:** Live feed of hero activity across the realm, visible from the Great Chronicle screen.

---

### v1.0.6 — Sync Engine Overhaul
- Fixed 10 synchronization bugs including WAL mode, delete tombstones, `updated_at` on Task, focus session sync, journal entry updates, device ID filtering, sequence cursor, and daily cleanup routines.

### v1.0.5 and earlier
- See [GitHub Releases](https://github.com/gibranlp/Questline-cli/releases) for full history.


### Desktop notifications in 2.0.2

SpectrumOS shell actions now report actual awarded XP, level-ups and newly unlocked achievements. These notifications follow Questline's external-notification setting; rewards are calculated by the existing game services, not by the desktop widget. Autosave does not replay old rewards or achievements.

Run `questline desktop-notifications` to keep the Notification Swarm and hydration reminders alive without leaving the terminal app open. SpectrumOS starts this command in a user service. Water reminders follow your existing hydration interval, active hours and focus-pause preference; they remind you to drink and do not record a drink automatically. The Swarm retains its chapter progression, cooldowns and session limit. The notifier uses local cached chapter progress and does not refresh chapter progress from the server or grant chapter rewards.

The full terminal app holds a presence lock while running, so the background service pauses its reminders instead of duplicating them. SpectrumOS focus sessions also pause Swarm interruptions and, when configured, water reminders. Use Questline's existing external-notification toggle to silence both rewards and reminders.

In SpectrumOS, Swarm notifications keep Questline's purple palette and water reminders keep its blue palette across wallpaper changes. Water reminders show today's progress (for example `3/12 today`) and stay visible until dismissed with **Ctrl + Space** or handled with **Drink**. Drink uses Questline's native hydration log, daily target XP and achievements. Dismissing a reminder does not record a drink. Pending reminders survive service restarts, and the next interval begins after the reminder is handled. New reminders stop when the daily target is reached.

### Portals and synced Favorites

Open **[0] Portals** to manage categorized web bookmarks. SpectrumOS Favorites uses the same local Questline records and encrypted sync, with a desktop background service for use without an open terminal. See [Portals and SpectrumOS Favorites](docs/portals.md) for controls, commands, migration, and sync behavior.

SpectrumOS also exposes a **Sync** tab for preferences, manual sync, profile export, backup, identity/file/cloud restore, and previewed task pruning. See [the Sync widget guide](docs/sync-widget.md).
