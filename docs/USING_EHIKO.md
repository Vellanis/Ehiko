# Using Ehiko

This guide explains the things you do with Ehiko from day to day. It assumes you have already started or joined a project, as described in [Getting started](GETTING_STARTED.md).

## Saving and going back

### Saving a version

Run `ehiko save` with a short message that says what you did.

```sh
ehiko save "Fix the login page"
```

If you are on a team, `ehiko save` also sends your work to the team for review. If you only want to keep a version on your own computer, use `ehiko record` instead, or turn off automatic sharing with `ehiko config autoshare off`.

`ehiko record --amend "Better message"` replaces your last saved version, which is useful when you forgot a file or want a better message.

### Seeing what changed

- `ehiko changes` lists the files you changed since your last save.
- `ehiko compare` shows the exact lines that changed.
- `ehiko history` lists your saved versions.
- `ehiko show VERSION FILE` prints a file as it was in an earlier version.

### Undoing things

`ehiko undo` takes back the last command you ran, and it puts your files back too. Run it again to go further back, or run `ehiko undo --list` to see what it can take back.

`ehiko discard` throws away the edits you have not saved yet. `ehiko discard notes.txt` does this for one file only.

### Going back to an earlier version

`ehiko restore VERSION` puts your files back to how they were in that version. `ehiko restore VERSION notes.txt` does it for one file only. The restored files appear as normal changes, so you can look at them, save them, or undo the restore.

`ehiko reverse VERSION` undoes one old change while keeping the changes that came after it.

### If the project folder is deleted

After you save, Ehiko keeps a backup of each project's history in a `backups` folder next to your identity. The backup is encrypted like the project. If the folder is deleted, open an empty folder in the same place and click Start a project here in VS Code, or run `ehiko bring-back --here`. `ehiko backups` lists every backup, and `ehiko bring-back NUMBER --into FOLDER` brings one back somewhere else. Changes you had not saved are not in the backup. Set `EHIKO_BACKUP=off` to turn backups off.

### Leaving files out

Some files are not worth saving, such as build output or log files. Add a pattern for them with `ehiko ignore`.

```sh
ehiko ignore node_modules/ "*.log"
```

The patterns are kept in a file called `.ehikoignore`, which follows the same rules as `.gitignore`. Ehiko also respects an existing `.gitignore`. Run `ehiko ignore --list` to see the patterns and `ehiko ignore --remove PATTERN` to remove one.

Ehiko leaves out the temporary files that editors create, such as `~$report.docx` from Word, `.swp` files from Vim and `Thumbs.db` from Windows.

## Side ideas

A side idea is a separate line of work that does not touch the main version until you want it to. Git calls this a branch.

```sh
ehiko idea new-menu
```

This starts a side idea called `new-menu` and switches to it. Run `ehiko ideas` to list your side ideas, and `ehiko switch main` to go back.

When the idea is ready, `ehiko share` sends it to the team for review. You can also bring it into the current line yourself with `ehiko combine new-menu`.

## When changes overlap

Sometimes you and a teammate change the same part of the same file. Ehiko then shows both versions next to each other.

```sh
ehiko conflicts
```

Choose what to keep with one of these commands:

```sh
ehiko keep mine
ehiko keep theirs
ehiko keep both
```

You can also name specific files, such as `ehiko keep theirs notes.txt`.

## Reviews

When you save on a team, your change becomes a proposal for the main version. Teammates see it with `ehiko review`, which numbers each proposal.

```sh
ehiko review
ehiko approve 1
ehiko comment 1 "Could we add a test?"
ehiko like 1
```

If main changes before your proposal is approved, `ehiko review` says so. Bring your work up to date with `ehiko move server/main`, then run `ehiko propose` again. The new version replaces the old proposal.

Approvals, comments and likes don't carry your name. Members can check that they come from real members, and that nobody approved their own change or approved twice. Within one proposal, your comments keep the same pseudonym, so the conversation stays easy to follow without revealing who you are.

A proposal joins the main version when it has as many approvals as the team's rules require.

## Team decisions

Team changes, such as adding a member, removing a member or changing a rule, go through anonymous votes.

- `ehiko members` lists the people and groups on the team.
- `ehiko admit NAME` votes to let in someone who asked to join.
- `ehiko votes` lists team changes that are waiting for votes, and `ehiko vote N` votes for one.
- `ehiko settings` shows the team's rules, and `ehiko settings NAME VALUE` proposes a change.

For example, `ehiko settings votes-needed 3` proposes that team changes need three votes, and `ehiko settings who-decides everyone` proposes that all members may vote on team changes.

`ehiko access` gives an access review that shows who can do what and points out anything unusual. `ehiko access --export review.csv` writes it to a spreadsheet file.

## Hosting

A team has a host that puts changes in order. The host can be any member's computer, which is what `ehiko invite` sets up, or a dedicated server started with `ehiko host --data DIR`.

The host stores data in encrypted form, and it does not decide what is allowed. Members' computers check the rules and signatures themselves.

If the host disappears or the team wants to move, another member runs `ehiko host` and the members who decide team changes run `ehiko vote-host` with the new host's invite. Once enough votes arrive, members follow the new host. The old host's permission is not needed.

To make this happen on its own, a member who can host runs `ehiko host`, and the team names that computer as a backup with `ehiko settings backup-hosts INVITE --after 10m`. If the host is then offline for ten minutes, members' computers vote for the backup by themselves.

A team can also let several members agree on each change together, so that no single computer puts changes in order. This is described in [How Ehiko works](HOW_IT_WORKS.md#agreeing-without-a-single-host).

## Teammates on other networks

Members' computers that run Ehiko form a small peer network. They tell each other about new changes and about other members' computers, so the history spreads from whichever computer has it.

A computer behind a home router asks the router to open a port. If that does not work, it keeps a connection open to a teammate whose computer can be reached, and others reach it through that teammate. If the host is offline when you save, your change is passed to teammates' computers and goes in when the host is back.

Run `ehiko peers` to see which teammates' computers this one knows about and how others can reach it.

At least one member's computer must be reachable from the internet for teammates on other networks to connect. If none is, a team can run a relay with `ehiko relay --listen 0.0.0.0:7071` on any reachable machine and point the host at it with `ehiko config relay ADDRESS`. A relay only carries encrypted traffic.

## The browser page

Run `ehiko ui` inside a project to open the everyday actions in your browser. The page only answers your own computer and needs a private link that Ehiko creates each time, which keeps other people and other websites out.

## The VS Code extension

The [Ehiko extension](https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko) brings Ehiko into VS Code. Install it from the Visual Studio Marketplace, or search for **Ehiko** in VS Code's Extensions panel. Its source code is in the `vscode/` folder. Changed files appear in the Source Control panel with side-by-side diffs. The Ehiko view adds Your work, Assistant, Reviews, Team and Ideas sections, a history graph and an org chart. You can start a project, join a team and invite teammates without opening a terminal.

If Ehiko is not installed, the extension offers to download it. It only accepts a download that is signed with the Ehiko release key. The [extension README](../vscode/README.md) describes it in detail.

## The assistant

Ehiko works with AI models that run on your own computer, so your code stays with you. It talks to [Ollama](https://ollama.com) and to servers with an OpenAI-compatible API, such as LM Studio, llama.cpp, vLLM, Jan or LocalAI. Answers appear as they are written, and Ollama keeps the model loaded between questions, so follow-up answers start faster.

### Choosing a model

`ehiko ai models` lists your model servers and what they offer. `ehiko ai add NAME URL` adds a server, for example `ehiko ai add lmstudio http://127.0.0.1:1234`. Ehiko finds out which kind of server it is. `ehiko ai use NAME` picks the model you use, and `--model NAME` picks one for a single command. `ehiko ai test` checks that it answers.

A server on another computer receives your code unencrypted, so Ehiko only uses it if you add it with `--remote`. Ehiko speaks plain HTTP. To use a cloud model, run a local gateway such as LiteLLM and add its local address.

The team can agree on one model with `ehiko settings ai-model NAME`, which goes through a vote like other team rules. Everyone uses that model unless they pick their own.

### What the assistant may do

In each project you decide what the assistant may do. Nothing is allowed until you allow it.

- `ehiko ai allow read` lets it pick the files it needs to answer.
- `ehiko ai allow edit` lets it change files. Its changes land in a new idea, and your own files stay as they are.
- `ehiko ai allow run "cargo test"` lets it run that command to check its work. Commands run on a copy of your files. Only the commands you allow can run, without a shell.
- `ehiko ai allow propose` lets it send its idea to the team for review, anonymously like any proposal.

`ehiko ai deny ...` takes a permission back, and `ehiko ai permissions` shows them. In VS Code, the assistant panel has a switch for each.

### Working with it

- `ehiko ai ask "QUESTION"` answers questions about your project. With read permission, it finds the relevant files itself.
- `ehiko ai do "TASK"` works on a task step by step: it reads, edits and runs the commands you allowed. You get a summary and the name of the new idea. Look at it with `ehiko compare @ IDEA`, try it with `ehiko switch IDEA`, or take it with `ehiko combine IDEA`.
- `ehiko ai swarm "TASK"` splits a task between several helpers who work at the same time. A checker then combines their work and fixes what doesn't fit. `--helpers N` sets how many, and `--models a,b` lets different models take part.
- `ehiko ai review [N]` lets each of your models review a proposal, or your unsaved changes, and say whether it would approve. `--comment` posts the result as your anonymous comment.

### Sharing a model with the team

A teammate with a strong computer can run `ehiko ai share` in the team's project. It prints a code, and others add the model with `ehiko ai add NAME CODE --shared`. Requests are encrypted and signed so that only members of the team can use the model, and the person sharing it can't tell which member asked. The person sharing it does see the questions and code that are sent, like any teammate could.

### Smaller helpers

- `ehiko assist title` suggests a save message for your changes.
- `ehiko assist explain` describes your changes in plain words.
- `ehiko assist check` looks for likely mistakes, such as typos, leftover debugging code, passwords or keys.
- `ehiko assist file PATH` explains what a file does.
- `ehiko assist summarize VERSION` summarizes a change, which helps when you review.
- `ehiko assist catchup` summarizes what the team did recently.
- `ehiko assist resolve FILE` suggests how to combine overlapping changes.
- `ehiko assist paraphrase TEXT` rewrites a comment so that your writing style does not give you away.
- `ehiko assist pull MODEL` downloads a model through Ollama.

## Git

Ehiko understands Git's command names, so `commit`, `status`, `log`, `checkout`, `merge`, `pull` and `push` all work.

Ehiko stays out of Git's way. Its `.ehiko` folder hides itself from Git, and in a Git repository Ehiko adds `ehiko.policy` and `.ehikoignore` to `.git/info/exclude`, which only affects your computer.

`ehiko import-git PATH` brings in the history of a Git repository. `ehiko start` does this automatically when the folder already has one. `ehiko export-git DIR` writes a plain Git copy of your project, with authors and times hidden.

Ehiko does not keep a live two-way connection with GitHub, because GitHub can read what you store there, which is what Ehiko is designed to avoid.

## Security tools

- `ehiko recovery-code` shows your recovery code again. `ehiko recovery-code --file F` writes a printable copy.
- `ehiko journal` shows a signed record of the actions taken on this computer, and `ehiko journal --verify` checks that nobody has edited or removed entries.
- `ehiko heads` and `ehiko witness` check whether the host shows members the same history.
- `ehiko cover` sends one encrypted message every 5 minutes. Your shared changes, approvals and comments take the place of these messages, and large saves go out in equal pieces, so the host does not see when you work or how big a save is. The VS Code extension does this for you while VS Code is open. `--every 10m` changes the pace, and the whole team should use the same one.
- `ehiko sbom` writes a software bill of materials.
