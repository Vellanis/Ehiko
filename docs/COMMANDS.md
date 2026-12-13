# Ehiko commands

This page explains Ehiko's commands in plain words. You only need the first two sections to get going. Run `ehiko help` to see a short list in your terminal.

**How to read this page.** Words in CAPITALS are things you fill in, such as a name or a message. Words in [square brackets] are optional. Text after `#` in the examples explains the line and isn't typed.

| Section | What it covers |
|---|---|
| [Everyday work](#everyday-work) | Saving, undoing and side ideas |
| [Starting and joining](#starting-and-joining) | New projects, invites and hosting |
| [Saving and going back](#saving-and-going-back) | Seeing changes and old versions |
| [Branches](#branches) | Combining and moving work |
| [Working with your team](#working-with-your-team) | Proposals, reviews and votes |
| [Team rules and settings](#team-rules-and-settings) | Who decides and how |
| [Moving or sharing the host](#moving-or-sharing-the-host) | Backup hosts, validators and relays |
| [Git](#git) | Coming from Git or going back to it |
| [Safety and upkeep](#safety-and-upkeep) | Backups, recovery and updates |
| [Assistant](#assistant) | AI models on your own computer |
| [Less common](#less-common) | Privacy extras and tools for experts |
| [Referring to versions](#referring-to-versions) | How to name a version |

## Everyday work

These are the commands most people use each day.

```sh
ehiko save "Fix the login page"   # save a version
ehiko undo                        # take it back
ehiko idea dark-mode              # try something on the side
ehiko switch main                 # go back to the main version
```

| Command | What it does |
|---|---|
| `ehiko` | Tells you where you are and what you might do next. Outside a project, it offers to start one, join a team or practise. |
| `ehiko save "MESSAGE"` | Saves a version of your files with a short note about what you did. On a team, it also sends the version for review. |
| `ehiko undo` | Takes back the last thing you did, such as a save or a switch. |
| `ehiko idea NAME` | Starts a side idea, so you can try something without touching the main version. If the idea exists, it switches to it. |
| `ehiko ideas` | Lists your side ideas. |
| `ehiko share` | Sends your saved work to the team. On the main version, it becomes a proposal. On an idea, teammates can see the idea. |
| `ehiko sync` | Brings in your team's latest work. |
| `ehiko conflicts` | Shows places where two changes edited the same lines, side by side. |
| `ehiko keep mine` / `theirs` / `both` | Picks which version to keep where changes overlap. |
| `ehiko ui` | Opens these actions in your browser. |
| `ehiko ask "QUESTION"` | Suggests the command for what you want to do. It doesn't run it. |
| `ehiko practice` | Makes a small sample project where you can try things safely. |

## Starting and joining

```sh
ehiko start myproject   # start a project in a new folder
ehiko invite            # get a code for teammates
ehiko join CODE         # a teammate joins with that code
```

| Command | What it does |
|---|---|
| `ehiko start [FOLDER]` | Starts a project. In a folder that already uses Git, it brings in the Git history too. |
| `ehiko start --preset PRESET` | Starts a project with ready-made rules. The presets are `just-me`, `small-team`, `company` and `open-source`. |
| `ehiko start --no-git` | Starts a project in a Git folder without bringing in the Git history. |
| `ehiko invite [--hours N]` | Prints a short code, such as `tiger-maple-river-4821`, that teammates use to join. The code expires after N hours. If nobody hosts the team yet, this computer starts hosting in the background. |
| `ehiko join CODE [FOLDER]` | Joins a team with a code. A member then lets you in, and your copy of the project appears in FOLDER. |
| `ehiko admit NAME [GROUPS]` | Lets in someone who ran `ehiko join`. You can also put them in groups, such as `admins`. |
| `ehiko host` | Lets teammates reach this computer, so it keeps the team's encrypted history. |
| `ehiko host --background` / `--stop` | Starts hosting in the background, or stops it. |
| `ehiko host --relay ADDRESS` | Hosts through a relay, for teammates outside your network. |

## Saving and going back

| Command | What it does |
|---|---|
| `ehiko changes` | Lists the files you changed since your last save. |
| `ehiko compare` | Shows the lines you added and removed. |
| `ehiko record "MESSAGE"` | Saves a version on this computer without sharing it. |
| `ehiko record --amend` | Replaces your last saved version, for example to fix its message. |
| `ehiko record --desc "TEXT"` | Adds a longer description to the version. |
| `ehiko history` | Lists your past versions, newest first. |
| `ehiko show [VERSION] FILE` | Prints a file as it was in an older version. |
| `ehiko discard [FILES]` | Throws away edits you haven't saved. Without file names, it throws away all of them. |
| `ehiko restore VERSION [FILES]` | Puts files back to how they were in an older version. You then save them as a new version. |
| `ehiko ignore PATTERN` | Tells Ehiko to leave matching files alone, such as `*.log`. The patterns live in `.ehikoignore`. |
| `ehiko ignore --list` / `--remove PATTERN` | Shows the patterns, or removes one. |

## Branches

A branch is a separate line of work. Ideas are branches too.

| Command | What it does |
|---|---|
| `ehiko branch [NAME]` | Makes a branch. Without a name, it lists your branches. |
| `ehiko branch --delete NAME` | Deletes a branch. |
| `ehiko switch NAME` | Goes to a branch and shows its files. |
| `ehiko combine NAME` | Brings the work from another branch into the one you are on. Add `--abort` to cancel. |
| `ehiko move NAME` | Replays your work on top of another branch, so it starts from that branch's latest version. Add `--continue` after fixing overlaps, or `--abort` to cancel. |
| `ehiko copy-change VERSION` | Copies one change from somewhere else into your branch. |
| `ehiko reverse VERSION` | Adds a new version that undoes one old change. |

## Working with your team

When you save on a team, your version becomes a proposal. Teammates review it, and once it has enough approvals it becomes part of the main version. Approvals, comments and likes are anonymous.

```sh
ehiko review                    # see proposals, numbered
ehiko approve 1                 # approve proposal 1
ehiko comment 1 "Nice, thanks"  # comment on it
```

| Command | What it does |
|---|---|
| `ehiko review` | Lists open proposals with numbers, what each still needs, and the comments. |
| `ehiko approve N` | Approves proposal number N. |
| `ehiko approve N --group GROUP` | Approves on behalf of one of your groups, when the rules ask for an approval from that group. |
| `ehiko comment N "TEXT"` | Comments on proposal number N. Within one proposal, your comments share one pseudonym. |
| `ehiko like N` | Likes proposal number N. |
| `ehiko propose` | Proposes your work for the main version. `ehiko save` and `ehiko share` do this for you. |
| `ehiko members` | Lists the people and groups in the team. |
| `ehiko access [--export FILE.csv]` | Gives an access review: who can do what, and anything that looks risky. |

If main changes before your proposal is approved, `ehiko review` tells you. Run `ehiko move server/main`, then `ehiko propose` again.

## Team rules and settings

Team rules change by vote, so no single person decides alone.

| Command | What it does |
|---|---|
| `ehiko votes` | Lists team changes waiting for votes. |
| `ehiko vote N` | Votes for team change number N. |
| `ehiko settings` | Shows the team's rules and this computer's settings. |
| `ehiko settings who-decides GROUP` | Proposes which group votes on team changes, such as `admins` or `everyone`. |
| `ehiko settings votes-needed N` | Proposes how many votes a team change needs. |
| `ehiko settings auditors A,B --needs N` | Proposes the auditors. Together, N of them can reveal who wrote an abusive entry. |
| `ehiko settings unmask-needs N` | Changes how many auditors must agree. |
| `ehiko settings ai-model NAME` | Proposes one AI model for the whole team. Each member can still pick their own. |
| `ehiko config` | Shows this computer's own settings. |
| `ehiko config NAME on` / `off` | Changes one of them. See the list below. |

This computer's settings are:

- `autoshare`: `ehiko save` also shares your work. When it is off, add `--share` to share one save.
- `lan`: find teammates on your network by invite code.
- `mesh`: keep a copy of the team's history and pass it on to teammates.
- `upnp`: ask your router to open a port so teammates elsewhere can reach you.
- `relay`: the relay that invite codes and hosts behind routers use.

## Moving or sharing the host

| Command | What it does |
|---|---|
| `ehiko vote-host INVITE` | Votes to move hosting to another computer. Once enough votes arrive, members follow the new host. |
| `ehiko settings host INVITE` | Does the same as `vote-host`. |
| `ehiko settings backup-hosts INVITE[,INVITE] [--after 10m]` | Proposes backup hosts. If the host stays offline longer than the waiting time, members move to the first backup that answers. Use `off` to remove them. |
| `ehiko settings ordering validators` | Lets members who hold votes agree on each change together, with the host as a fallback. Use `host` to switch back. |
| `ehiko validators` | Shows how many votes each validator holds. |
| `ehiko validate` | Runs a validator on this computer, so your votes help agree on changes. |
| `ehiko delegate NAME` / `me` | Gives your vote to another member privately, or takes it back. |
| `ehiko peers` | Shows teammates' computers this one knows, and how they reach it. |
| `ehiko relay [--listen ADDRESS]` | Runs a relay. Hosts behind routers connect through it, and invite codes are found through it. |
| `ehiko password` | Sets your password on the current host. |

## Git

You can bring a Git project in, keep using Git's command names, and write a Git copy back out.

| Command | What it does |
|---|---|
| `ehiko import-git [PATH]` | Brings in a Git repository's history. Add `--force` to bring it into a project that already has versions. |
| `ehiko export-git FOLDER` | Writes a plain Git copy. Authors and times are hidden. |
| `ehiko init`, `status`, `diff`, `commit`, `log`, `checkout`, `merge`, `rebase`, `cherry-pick`, `revert`, `clone`, `pull`, `push`, `fetch` | Git's names for the matching Ehiko commands. For example, `ehiko commit -m "MESSAGE"` saves and `ehiko checkout -b NAME` starts a branch. |

Ehiko keeps its own files out of Git, so a project can use both.

## Safety and upkeep

| Command | What it does |
|---|---|
| `ehiko backups` | Lists the copies Ehiko keeps of your projects, in case a project folder is deleted. |
| `ehiko bring-back N [--into FOLDER]` | Brings a deleted project back from backup number N. Use `--here` inside the folder it was in. |
| `ehiko recovery-code` | Shows your recovery code. It is your identity key, so store it offline. |
| `ehiko recovery-code --file FILE` / `--saved` | Writes a printable copy, or confirms you have stored it. |
| `ehiko journal` | Shows a signed record of the actions taken on this computer. Add `--verify` to check nobody changed it, or `--export FILE` to save it. |
| `ehiko upgrade [--check]` | Installs the newest signed release of Ehiko. With `--check`, it only looks. |
| `ehiko sbom [--out FILE]` | Writes a list of what Ehiko is built from, in CycloneDX format. |
| `ehiko version` | Prints which version of Ehiko you have. |

## Assistant

The assistant uses AI models that run on your own computer, through Ollama or a server with an OpenAI-compatible API, such as LM Studio, llama.cpp or vLLM. It can only do what you allow in each project, and its edits land in a new idea for you to review.

```sh
ehiko ai allow read                  # let it read this project
ehiko ai ask "Where is the login?"   # ask a question
ehiko ai allow edit                  # let it edit, in a separate idea
ehiko ai do "Add a dark mode"        # give it a task
```

| Command | What it does |
|---|---|
| `ehiko ai` | Shows the model you use and what the assistant may do here. |
| `ehiko ai allow read` / `edit` / `propose` | Lets it read your files, edit them in a new idea, or propose its work to the team. |
| `ehiko ai allow run "COMMAND"` | Lets it run one command, such as `npm test`, in a temporary copy of the project. |
| `ehiko ai deny PERMISSION` | Takes a permission back. |
| `ehiko ai permissions` | Shows what it may do here. |
| `ehiko ai ask "QUESTION"` | Answers a question about your project. Add `--file PATH` to focus on one file, `--changes` to include your unsaved edits, or `--budget N` to limit how much it reads. |
| `ehiko ai do "TASK" [--steps N]` | Works on a task and saves the result as a new idea. |
| `ehiko ai swarm "TASK" [--helpers N] [--models A,B]` | Splits a task between several helpers who work at once. A checker then combines their work. |
| `ehiko ai review [N] [--models A,B] [--comment]` | Lets one or more models review a proposal or your unsaved changes. With `--comment`, the review is posted as an anonymous comment. |
| `ehiko ai models` | Lists your model servers. |
| `ehiko ai add NAME URL [--kind ollama\|openai] [--model M]` | Adds a model server. |
| `ehiko ai use NAME` / `remove NAME` / `test [NAME]` | Picks the server you use, removes one, or checks that one answers. |
| `ehiko ai share` | Lends your model to your team over an encrypted connection. Teammates add it with `ehiko ai add NAME CODE --shared`. |

Smaller helpers for everyday tasks:

| Command | What it does |
|---|---|
| `ehiko assist title` | Suggests a save message for your changes. |
| `ehiko assist explain` | Explains your changes in plain words. |
| `ehiko assist check` | Looks for mistakes before you save. |
| `ehiko assist file PATH` | Explains a file. |
| `ehiko assist summarize VERSION [BASE]` | Summarizes a change. |
| `ehiko assist catchup [N]` | Summarizes the team's recent work. |
| `ehiko assist resolve FILE` | Suggests how to combine overlapping changes in a file. |
| `ehiko assist paraphrase "TEXT"` | Rewrites text so your writing style is harder to recognize. |
| `ehiko assist status` | Shows whether your model is running and which models it offers. |
| `ehiko assist pull MODEL` | Downloads a model through Ollama. |
| `ehiko assist model NAME` | Picks the Ollama model the helpers use. |
| `ehiko assist prompt "TEXT"` | Prints the text the helpers would send to the model, so you can check it. |

## Less common

### Privacy extras

| Command | What it does |
|---|---|
| `ehiko cover [--every 5m]` | Sends a small encrypted message on a fixed clock. Your actions wait for the next message and take its place, and large saves go out in equal pieces. This hides when you work and how big your saves are. The VS Code extension starts it for you. |
| `--now` | Added to a command while cover runs, it sends right away. The host then sees when you sent it and roughly how big it is. |
| `ehiko audit request ID --reason "TEXT"` | Asks the auditors to reveal who wrote one entry. The request is visible to all members. |
| `ehiko audit approve ID` | An auditor approves such a request. |
| `ehiko heads` / `ehiko witness LINE` | Checks that the host shows members the same history. One member shares a line from `heads`, another checks it with `witness`. |

### Your identity on this computer

| Command | What it does |
|---|---|
| `ehiko login NAME` / `ehiko logout` | Unlocks your identity on this computer, or removes it. |
| `ehiko recover NAME --server ADDRESS --key CODE` | Sets a new password on a host with your recovery code. |

### For experts and scripts

| Command | What it does |
|---|---|
| `ehiko watch [--every SECONDS]` | Keeps the project in sync until you stop it. |
| `ehiko bench` | Measures how fast Ehiko runs on your computer. |
| `ehiko api CALL` | Prints project information as JSON for editors and scripts. The calls are `state`, `team`, `proposal N`, `activity`, `diff`, `filediff`, `history`, `changes` and `file-history`. Add `--offline` to `state` to skip the network. |
| `ehiko serve` | Runs a plain host for a team that registers with accounts. `ehiko host` is the simpler choice. Add `--seal-empty` to seal blocks even when nothing happens. |
| `ehiko host --data FOLDER --follow ADDRESS` | Runs a host that keeps a copy of another host's history, ready to take over. |
| `ehiko register`, `connect`, `copy`, `send`, `update` | Lower-level forms of joining, syncing and sharing. `ehiko update --rebuild` checks the team's whole history again from the start. |
| `ehiko admin add`, `remove`, `groups`, `auditors`, `threshold`, `pending`, `approve` | Lower-level forms of the team rule commands, for teams that register with accounts. |
| `ehiko release keygen` / `sign` | For maintainers who publish signed releases of Ehiko. |

## Referring to versions

Commands that take a VERSION accept any of these:

- a branch or idea name, meaning its latest version, such as `main`
- `server/NAME`, meaning the team's copy of a branch, such as `server/main`
- `@`, meaning where you are now
- a version id from `ehiko history`, written in the numbers `0` to `9` and the letters `a` to `f`
- a change id, written in the letters `k` to `z`, which stays the same when a change is moved or amended

The number from `ehiko review` refers to a proposal in `approve`, `comment` and `like`.