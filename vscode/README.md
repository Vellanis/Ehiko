# ehiko for VS Code

Private, encrypted, anonymous version control — with everything you'd expect from git in VS Code, plus team setup, anonymous reviews and a history graph, all without the terminal.

## Get going in a minute

- **No project yet?** The ehiko view (activity bar) offers **Start a project here**, **Join a team with a code** and **Practice first**. Joining asks for the code, your name and a password, waits until the team lets you in, then opens the project.
- **Want teammates?** **Invite a teammate** gives you a short code like `tiger-maple-river-4821` to send them. When they ask to join, you get a notification with a **Let them in** button.
- **New to it?** **ehiko: Take the tour** walks through everything.

## Everyday work (Source Control panel)

- Changed files appear like they do for git. **Click a file** to see a side-by-side diff with your last save; changed lines are marked in the editor gutter too.
- Type what you did and press **Ctrl+Enter** (Cmd+Enter on Mac) to save and share it with the team for review.
- Per file: open, see changes, **throw away changes**, or see the file's history.
- The `...` menu has **Save on this computer only**, **Change the last save**, **Share for review**, **Undo last action**, **Start or switch idea**, **Invite a teammate**, **How do I…?** and more.
- Overlapping changes get their own group, a notification, and **Keep mine / Keep theirs / Keep both** buttons.

## The ehiko view

From top to bottom: **Your work**, **Assistant**, **Reviews**, **Team** and **Ideas** — everything stays inside VS Code and follows your theme.

- **Reviews** — what's waiting, with how many approvals each needs. Expand one to see its files and comments; click a file for the diff, or **Open all changes** for a multi-file diff. Approve, comment or like — never with your name attached.
- **Ideas** — your branches. Switch, bring one into the current line, share, or delete.
- **Team** — whether the host is online, who's waiting to join, team changes waiting for votes, the members, and the org chart. Run an **access review** or check the **action journal** from the view's menu.

## Your work

The idea you're on and whether the project is local or a team, a box for what you changed, and one **Save** button (Ctrl+Enter). Below it, one row of icons: share, get latest, undo, switch idea, history graph, and **⋯** for the rest. Then your changes and the history — click a version to see its files, go back to it, compare, or take it back.

## Colors

**⋯ → Colors** (or **ehiko: Colors** in the command palette) picks a scheme — Match my theme, Ocean, Forest, Violet, Sunset or Graphite — with a live preview as you move through the list. For your own, set **ehiko.accentColor** (buttons) and **ehiko.teamColor** (team badge) to hex colors like `#2563eb`.

## Assistant

The **Assistant** section uses Ollama, which runs an AI model on your own computer — what you write never leaves it, and it only ever suggests:

- **Write my save message** — reads your changes and fills in the box in Your work
- **Explain them** — your changes in plain words; **Check for mistakes** — likely bugs, typos, leftover debugging, passwords or keys
- **Summarize it for me** — what a teammate's proposal does and what's worth checking
- **Rewrite** — puts your comment in a neutral style so your writing doesn't give you away, then **Post** it anonymously
- **Suggest a fix** — for files with overlapping changes; opens side by side, and nothing changes until you choose “Use it”
- **What changed lately?** and **Ask** — a quick catch-up, and how to do something

- **Ask the model** — anything you like, optionally with the open file and/or your changes attached (Ctrl+Enter runs it)

Pick the model at the top, or **Download another…** to get one from the Ollama library. To use Ollama on another machine (say a GPU box on your network), set **ehiko.ollamaAddress** to its `host:port` — that machine then sees what you send it.

## Leaving files out, and going back

- Right-click a file or folder in the Explorer (or a change in Source Control) → **Don't track this**. It goes into `.ehikoignore`, which works like `.gitignore`; **More → Ignored files** opens it. ehiko's own `.ehiko` folder is hidden from the Explorer and search, and Git ignores it.
- In **History**, click a version: **Go back to this version** puts all your files back as they were then, and **Restore** next to a file does it for just that file. Either one shows up as changes you can save — or undo.
- **Undo** takes back your last ehiko action. Undoing a save keeps its edits in your files and asks whether you want them gone too.

## Reviewing a proposal

Proposals in **Reviews** show their state at a glance — ready, out of date, or how many approvals are still needed. Expand one to see who needs to agree (one line per group, ticked when done), the changed files (click for a side-by-side diff) and the discussion. Hover a proposal for **Approve**, **Comment**, **Like** and **Open all changes**. Approvals, likes and comments never show who made them.

## Team org chart

**ehiko: Team org chart, rules and roles** (or the button in the Team view) shows how the team is organised:

- Who decides team changes and how many votes that takes, above the groups and their members.
- Every member with their groups, roles (decider, auditor, votes held, validator) and when they joined.
- The rules for changes to main (which files, who can change them, who approves, how many approvals).
- People waiting to join, team changes waiting for votes, where your vote goes, hosting and block ordering, and who can reveal an author.
- If you decide team changes: let people in, vote, change someone's groups, remove a member, or change who decides and how many votes are needed — each one goes to a vote as usual.

## History graph

**ehiko: Open history graph** (Ctrl+Alt+H) draws every version and idea as a graph. Click a version to see its files and open any diff, compare it with your working files, take it back, or copy it.

## File history

Right-click a file (explorer, editor tab or Source Control) → **History of this file** to pick any version that touched it and see exactly what changed.

## Status bar

Your idea (branch) with a quick switcher, the team host's status (click to sync), how many proposals wait for review, and how many people wait to join.

## Requirements and privacy

Needs the `ehiko` program on your PATH (or set **ehiko.path**). If it's missing, the extension offers to install it.

The extension doesn't send anything anywhere itself: it runs the ehiko program in your workspace folder and shows the results. Passwords you type when joining or inviting are handed only to that program for that one run and are never stored by the extension.

## Settings

| Setting | Default | |
|---|---|---|
| `ehiko.path` | `ehiko` | where the program is |
| `ehiko.refreshSeconds` | 30 | how often to check the team |
| `ehiko.notifications` | on | new reviews, people asking to join, overlapping changes |
| `ehiko.confirmDiscard` | on | ask before throwing away changes |
| `ehiko.showInSourceControl` | on | offer ehiko in the Source Control panel in non-ehiko folders |
| `ehiko.showFileHistoryButton` | off | a History button in the editor title bar |
