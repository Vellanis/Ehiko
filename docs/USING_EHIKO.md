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

Ehiko keeps a compressed backup of each project, with its history and the unsaved edits it had the last time Ehiko ran there. If the folder is deleted, run `ehiko bring-back --here` in an empty folder in the same place, or click Start a project here in VS Code. `ehiko backups` lists every backup, and `ehiko bring-back NUMBER --into FOLDER` brings one back somewhere else. If you set a password, Ehiko asks for it first. [Keeping your work safe](#keeping-your-work-safe) explains the choices.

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

If someone abuses anonymity, any member can ask who wrote one entry with `ehiko audit request ID --reason "REASON"`, using an id from `ehiko review --ids`. Every member sees the request. Each member who agrees runs `ehiko audit approve REQUEST`, and once more than half of all members agree, the author is revealed to everyone. A team can instead name a few auditors with `ehiko settings auditors NAME,NAME --needs 2`, and go back with `ehiko settings auditors majority`.

### Comments on lines

To point at one line, add the file and line number. In VS Code, open a proposal's changes and click the plus next to a line.

```sh
ehiko comment 1 "This can be empty" --file src/save.rs --line 42
ehiko resolve c:1a2b3c4d
```

`ehiko review` shows each comment with its file and line, and marks the ones that are resolved.

### Checks

A team can list its tests in a file called `ehiko.checks` on main, one per line, such as `tests: cargo test`. `ehiko check 1` runs them on proposal 1 in a temporary folder and posts the result anonymously. `ehiko review` then shows how many members saw each check pass or fail.

Checks run the proposal's code on your computer, so Ehiko asks first. Only run them on code from people you trust.

## Issues

Issues keep track of bugs, tasks and ideas. They are anonymous unless you add `--name`.

```sh
ehiko issue new "Saving fails on Windows" --body "It happens on the second save" --label bug
ehiko issues
ehiko issue comment 1 "Same here"
ehiko issue assign 1 ana
```

When you fix one, write "fixes #1" in your save message. The issue closes when your change reaches main. The VS Code extension lists issues in its Issues view.

## Finding things

`ehiko search TEXT` finds text in your files. With `--history`, it lists the saves that added or removed it. `ehiko blame FILE` shows which save last changed each line. Saves carry no names, so blame shows the save and its message.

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

The host stores the team's history and gives the code only to members. It does not decide what is allowed. Members' computers check the rules and signatures themselves.

If the host disappears or the team wants to move, another member runs `ehiko host` and the members who decide team changes run `ehiko vote-host` with the new host's invite. Once enough votes arrive, members follow the new host. The old host's permission is not needed.

To make this happen on its own, a member who can host runs `ehiko host`, and the team names that computer as a backup with `ehiko settings backup-hosts INVITE --after 10m`. If the host is then offline for ten minutes, members' computers vote for the backup by themselves.

A team can also let several members agree on each change together, so that no single computer puts changes in order. This is described in [How Ehiko works](HOW_IT_WORKS.md#agreeing-without-a-single-host).

## A team without a host

A team can stop needing a host altogether. Members' computers then keep the history, agree on each change and let newcomers in. The host's computer can be switched off for good.

1. Each member who holds votes keeps a validator running with `ehiko validate --background`. It starts again with the same command after a restart, and `ehiko validate --stop` stops it.
2. The team lets validators agree on changes with `ehiko settings ordering validators`.
3. The team votes to run without a host with `ehiko settings host none`.

From then on, `ehiko invite` gives a line that points to a member's validator, and newcomers join with it as usual. Their request goes to the validators, and a member lets them in with `ehiko admit NAME`. On a new computer, members get their identity back with their recovery password or recovery words instead of a host password.

The team keeps working while validators holding more than two thirds of the votes are online. With fewer, changes wait until enough of them are back. To name a host again later, vote with `ehiko settings host INVITE`.

### Who sees your address

Ehiko passes your changes to a teammate's computer first, so the host and validators see that teammate's address instead of yours. The teammate sees yours. If no teammate's computer can be reached, Ehiko sends them straight on. `ehiko config hide-sender off` turns this off.

## Teammates on other networks

Members' computers that run Ehiko form a small peer network. They tell each other about new changes and about other members' computers, so the history spreads from whichever computer has it.

A computer behind a home router asks the router to open a port. If that does not work, it keeps a connection open to a teammate whose computer can be reached, and others reach it through that teammate. If the host is offline when you save, your change is passed to teammates' computers and goes in when the host is back.

Run `ehiko peers` to see which teammates' computers this one knows about and how others can reach it.

At least one member's computer must be reachable from the internet for teammates on other networks to connect. If none is, a team can run a relay with `ehiko relay --listen 0.0.0.0:7071` on any reachable machine and point the host at it with `ehiko config relay ADDRESS`. A relay only passes traffic on, but connections aren't encrypted, so it can read what passes through.

## The VS Code extension

The [Ehiko extension](https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko) brings Ehiko into VS Code. Install it from the Visual Studio Marketplace, or search for **Ehiko** in VS Code's Extensions panel. Its source code is in the `vscode/` folder. Changed files appear in the Source Control panel with side-by-side diffs. The Ehiko view adds Your work, Assistant, Reviews, Team and Ideas sections, a history graph and an org chart. You can start a project, join a team and invite teammates without opening a terminal.

If Ehiko is not installed, the extension offers to download it. It only accepts a download that is signed with the Ehiko release key. The [extension README](../vscode/README.md) describes it in detail.

## The assistant

Ehiko works with AI models that run on your own computer, so your code stays with you. It talks to [Ollama](https://ollama.com) and to servers with an OpenAI-compatible API, such as LM Studio, llama.cpp, vLLM, Jan or LocalAI. Answers appear as they are written, and Ollama keeps the model loaded between questions, so follow-up answers start faster.

### Choosing a model

`ehiko ai models` lists your model servers and what they offer. `ehiko ai add NAME URL` adds a server, for example `ehiko ai add lmstudio http://127.0.0.1:1234`. Ehiko finds out which kind of server it is. `ehiko ai use NAME` picks the model you use, and `--model NAME` picks one for a single command. `ehiko ai test` checks that it answers.

A server on another computer receives your code, so Ehiko only uses it if you add it with `--remote`. Ehiko speaks plain HTTP. To use a cloud model, run a local gateway such as LiteLLM and add its local address.

The team can agree on one model with `ehiko settings ai-model NAME`, which goes through a vote like other team rules. Everyone uses that model unless they pick their own.

### What the assistant may do

In each project you decide what the assistant may do. Nothing is allowed until you allow it.

- `ehiko ai allow read` lets it pick the files it needs to answer.
- `ehiko ai allow edit` lets it change files. Its changes land in a new idea, and your own files stay as they are.
- `ehiko ai allow run "cargo test"` lets it run that command to check its work. Commands run on a copy of your files. Only the commands you allow can run, without a shell.
- `ehiko ai allow propose` lets it send its idea to the team for review, anonymously like any proposal.

`ehiko ai deny WHAT` takes a permission back, and `ehiko ai permissions` shows them. In VS Code, the assistant panel has a switch for each.

### Working with it

- `ehiko ai ask "QUESTION"` answers questions about your project. With read permission, it finds the relevant files itself.
- `ehiko ai do "TASK"` works on a task step by step: it reads, edits and runs the commands you allowed. You get a summary and the name of the new idea. Look at it with `ehiko compare @ IDEA`, try it with `ehiko switch IDEA`, or take it with `ehiko combine IDEA`.
- `ehiko ai swarm "TASK"` splits a task between several helpers who work at the same time. A checker then combines their work and fixes what doesn't fit. `--helpers N` sets how many, and `--models a,b` lets different models take part.
- `ehiko ai review [N]` lets each of your models review a proposal, or your unsaved changes, and say whether it would approve. `--comment` posts the result as your anonymous comment.

### Sharing a model with the team

A teammate with a strong computer can run `ehiko ai share` in the team's project. It prints a code, and others add the model with `ehiko ai add NAME CODE --shared`. Requests are signed so that only members of the team can use the model, and the signature doesn't show which member asked. The person sharing it can still see the network address a request comes from. The person sharing it does see the questions and code that are sent, like any teammate could.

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

## Agents

Agents are team members that an AI model runs. Each one has its own identity, its own copy of the project and its own model, so agents can come from different AI labs. Their comments, approvals and proposals are anonymous like everyone else's, so an approval doesn't show whether a person or an agent sent it. Reviews that agents post start with "AI review". The same rules apply too: an agent can't approve its own change or approve twice.

```sh
ehiko agent add reviewer --model qwen2.5-coder:14b
ehiko agent allow reviewer approve check fix
ehiko agent run reviewer
```

`agent add` asks the team to let the agent in, in the `agents` group (`--groups` puts it in other groups). If you decide on team changes alone, it joins at once. Otherwise the team votes, like for a person. An agent's name is 2 to 32 lower-case letters, digits, `-` or `_`, starting with a letter.

An agent starts with one job, `review`: it reads each new proposal with its model and posts the review as an anonymous comment. When the author saves a new version of the proposal, the agent reviews that version too. `ehiko agent allow` gives it more jobs:

- `approve` approves a proposal when all of its models would approve.
- `check` runs the team's checks from `ehiko.checks` on each new proposal and posts the result.
- `fix` works on open issues labelled `agent` or assigned to the agent. It makes the change in its own copy, proposes it for review and says so on the issue.
- `run "cargo test"` lets it run that command to test its fixes.

`ehiko agent deny` takes jobs back. `ehiko agent list` shows this team's agents on this computer, with their models and jobs.

### An agent's models

`--model` sets the model an agent uses. To give it several, separate them with commas:

```sh
ehiko agent add reviewer --model llama3.2,qwen2.5-coder
```

Without `--model`, an agent reviews with your default model and the other models you added with `ehiko ai add`, and it fixes issues with your default model.

When an agent reviews a proposal, each of its models reads the change on its own and either approves it or asks for changes. With the `approve` job, the agent approves only when all of its models approve. If one of them asks for changes, the agent doesn't approve and reports how many would, like "2 of 3 models would approve". With one model, the agent approves when that model does. Different models notice different problems, so asking several of them makes a wrong approval less likely.

### One agent or several

An agent is one member, however many models it uses. It gives one approval at most, and it has one vote when the team decides to reveal an author. Several agents with one model each are several members: each gives its own approval, which counts toward the approvals your team's rules ask for, and each has its own vote. Separate agents give AI more weight in the team, while one agent with several models stays one careful voice.

If agents shouldn't be able to approve on their own, write the team's rules so that a change also needs an approval from a group of people. Votes on team rules and on revealing an author are not agent jobs, but an agent is a member, so it counts toward the majority needed to reveal an author.

### Running agents

`ehiko agent run` keeps the agents working on new proposals and issues, once a minute by default (`--every 5m` changes that, `--once` runs one round). Agents work while this command runs on your computer, and they use your model servers, the same ones as `ehiko ai`. Their keys stay in your Ehiko folder, outside the project and its backups.

`ehiko agent remove NAME` deletes an agent from this computer. It stays a member until the team removes it with `ehiko admin remove NAME`.

## Git

Ehiko understands Git's command names, so `commit`, `status`, `log`, `checkout`, `merge`, `pull` and `push` all work.

Ehiko stays out of Git's way. Its `.ehiko` folder hides itself from Git, and in a Git repository Ehiko adds `ehiko.policy` and `.ehikoignore` to `.git/info/exclude`, which only affects your computer.

`ehiko import-git PATH` brings in the history of a Git repository. `ehiko start` does this automatically when the folder already has one. Local branches come in with their names. Branches that only exist on a remote, such as `origin/feature`, come in as `feature`. If a local branch and its remote differ, the remote one comes in as `origin-NAME`. Tags, submodules, authors and dates stay out. `ehiko export-git DIR` writes a plain Git copy of your project, with authors and times hidden.

Ehiko does not keep a live two-way connection with GitHub. To put a copy there, write one with `ehiko export-git` and push it with Git.

## Keeping your work safe

Ehiko works like a wallet. Your identity key opens your projects. A password protects the key on this computer, and your recovery password or 26 recovery words get it back on any computer. Run `ehiko setup` to make these choices. Until you do, Ehiko offers it before each command you type in a terminal.

### Your password

Set it with `ehiko protect`. You choose when Ehiko asks for it:

- `ehiko config ask-password restore` asks only when you bring back a backup. Day to day, nothing changes.
- `ehiko config ask-password session` asks when you start working, then stays unlocked for the hours in `ehiko config unlock-hours`. `ehiko lock` locks it sooner. With `unlock-hours 0`, Ehiko asks for each command.

If you forget the password, your recovery password or recovery words still work.

### Your recovery password and words

During setup you choose a recovery password, and Ehiko makes your identity from it. Ehiko doesn't store it, so keep it in a password manager or on paper. Anyone who knows it can act as you, so use a long sentence that only you would think of. Extra spaces and line breaks don't matter, but capital letters do. If you skip it, Ehiko makes a random identity instead.

`ehiko recovery-code` shows 26 recovery words for your identity, whichever way it was made. Write them on paper and keep them offline. On a new computer, `ehiko recover` asks for your recovery password or the words and puts your identity back. You can paste the whole printed list, numbers included.

### Where backups go

Backups stay on this computer unless you turn that off with `ehiko config backup-here off`. To survive a lost or broken computer, also keep them in a folder you choose, such as a USB stick or a folder that syncs to the cloud:

```sh
ehiko config backup-folder E:\
```

The folder gets your projects, compressed, and a copy of your password file. Anyone with the folder can read the code in it. On a new computer, bring a project back from it:

```sh
ehiko bring-back 1 --from E:\
```

Ehiko asks for your password. Without the password, add your recovery password or all 26 recovery words with `--words "TEXT"`.

In a team, the host also keeps the shared history. After you get your identity back, joining the team again brings that history back. Ideas you hadn't shared are only in your own backups.

## Security tools

- `ehiko journal` shows a signed record of the actions taken on this computer, and `ehiko journal --verify` checks that nobody has edited or removed entries.
- `ehiko heads` and `ehiko witness` check whether the host shows members the same history.
- `ehiko sbom` writes a software bill of materials.
