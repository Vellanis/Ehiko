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
| [Issues](#issues) | Bugs, tasks and ideas the team tracks |
| [Checks](#checks) | Running the team's tests on proposals |
| [Team rules and settings](#team-rules-and-settings) | Who decides and how |
| [Moving or sharing the host](#moving-or-sharing-the-host) | Backup hosts, validators and relays |
| [Git](#git) | Coming from Git or going back to it |
| [Password, recovery and backups](#password-recovery-and-backups) | Protecting your identity and getting work back |
| [Upkeep](#upkeep) | The journal and updates |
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
| `ehiko ask "QUESTION"` | Suggests the command for what you want to do. It doesn't run it. |
| `ehiko practice` | Plays a practice team on your computer: three teammates comment on and approve your change anonymously, and the team votes by majority to reveal who wrote one comment. Then it makes a small sample project where you can try things safely. `--alone` makes only the sample project. |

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
| `ehiko host` | Lets teammates reach this computer, so it keeps the team's history. |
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
| `ehiko search TEXT` | Finds text in your files and shows each line with its file and line number. Add `--path FOLDER` to look in one place, or `--case` to match capitals. |
| `ehiko search TEXT --history` | Lists the saves that added or removed lines with that text. |
| `ehiko search TEXT --in-version VERSION` | Looks in an older version instead of your files. |
| `ehiko blame FILE` | Shows which save last changed each line of a file. Saves carry no names, so it shows the save and its message. |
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

When you save on a team, your version becomes a proposal. Teammates review it, and once it has enough approvals it becomes part of the main version. Approvals, comments, likes and check results are anonymous.

```sh
ehiko review                    # see proposals, numbered
ehiko compare 1                 # see what proposal 1 changes
ehiko approve 1                 # approve proposal 1
ehiko comment 1 "Nice, thanks"  # comment on it
ehiko comment 1 "Typo" --file README.md --line 12   # comment on one line
```

| Command | What it does |
|---|---|
| `ehiko review` | Lists open proposals with numbers, what each still needs, and the comments. |
| `ehiko compare N` | Shows the lines proposal N adds and removes compared with the team's main. |
| `ehiko approve N` | Approves proposal number N. |
| `ehiko approve N --group GROUP` | Approves on behalf of one of your groups, when the rules ask for an approval from that group. |
| `ehiko comment N "TEXT"` | Comments on proposal number N. Within one proposal, your comments share one pseudonym. |
| `ehiko comment N "TEXT" --file PATH --line L` | Comments on one line of a file in proposal N. |
| `ehiko resolve c:ID` | Marks a comment thread as done. The ids, such as `c:1a2b3c4d`, are in `ehiko review`. Add `--reopen` to open it again. |
| `ehiko like N` | Likes proposal number N. |
| `ehiko propose` | Proposes your work for the main version. `ehiko save` and `ehiko share` do this for you. |
| `ehiko members` | Lists the people and groups in the team. |
| `ehiko access [--export FILE.csv]` | Gives an access review: who can do what, and anything that looks risky. |

If main changes before your proposal is approved, `ehiko review` tells you. Run `ehiko move server/main`, then `ehiko propose` again.

## Issues

Issues are bugs, tasks and ideas the team keeps track of. They carry no name unless you add `--name`.

```sh
ehiko issue new "Saving fails on Windows" --label bug   # open one
ehiko issues                                          # list open issues
ehiko issue 3                                         # read one with its comments
```

| Command | What it does |
|---|---|
| `ehiko issues` | Lists open issues. Add `--closed` or `--all` to see others, `--label NAME` or `--assigned NAME` to filter. |
| `ehiko issue new "TITLE"` | Opens an issue. Add `--body "TEXT"` for details, `--label A,B` for labels and `--assign NAME` to give it to someone. |
| `ehiko issue N` | Shows issue N with its details, comments and history. |
| `ehiko issue comment N "TEXT"` | Comments on issue N. |
| `ehiko issue close N` / `reopen N` | Closes or reopens issue N. Text after the number is added as a comment. |
| `ehiko issue label N A,B` / `unlabel N A` | Adds or removes labels. |
| `ehiko issue assign N NAME` / `unassign N NAME` | Gives the issue to a member, or takes it back. |
| `ehiko issue link N PROPOSAL` | Links a proposal to the issue. |
| `ehiko issue edit N "TITLE" [--body "TEXT"]` | Changes the title or the details. |

A save message with "fixes #3", "closes #3" or "resolves #3" closes issue 3 when the change reaches main.

## Checks

Checks run the team's tests on a proposal before people vote. The team lists them in a file called `ehiko.checks` on main, one per line.

```text
tests: cargo test
lint: cargo clippy -- -D warnings
```

| Command | What it does |
|---|---|
| `ehiko check N` | Runs the checks on proposal N in a temporary folder and posts pass or fail anonymously. Without N, it checks all open proposals. It asks first, because this runs the proposal's code. Add `--yes` to skip the question. |
| `ehiko check N --run-timeout 10m` | Stops a check that takes longer. The default is 15 minutes. |
| `ehiko checks [N]` | Lists the team's checks and how each proposal did. |

Each member's result counts once per check and version. `ehiko review` shows the results next to each proposal.

## Team rules and settings

Team rules change by vote, so no single person decides alone.

| Command | What it does |
|---|---|
| `ehiko votes` | Lists team changes waiting for votes. |
| `ehiko vote N` | Votes for team change number N. |
| `ehiko settings` | Shows the team's rules and this computer's settings. |
| `ehiko settings who-decides GROUP` | Proposes which group votes on team changes, such as `admins` or `everyone`. |
| `ehiko settings votes-needed N` | Proposes how many votes a team change needs. |
| `ehiko settings auditors majority` | Proposes that revealing who wrote an abusive entry takes a majority vote of all members. New teams start this way. |
| `ehiko settings auditors A,B --needs N` | Proposes named auditors instead. Together, N of them can reveal who wrote an abusive entry. |
| `ehiko settings unmask-needs N` | Changes how many auditors must agree, when the team has named auditors. |
| `ehiko settings ai-model NAME` | Proposes one AI model for the whole team. Each member can still pick their own. |
| `ehiko config` | Shows this computer's own settings. |
| `ehiko config NAME on` / `off` | Changes one of them. See the list below. |

This computer's settings are:

- `autoshare`: `ehiko save` also shares your work. When it is off, add `--share` to share one save.
- `lan`: find teammates on your network by invite code.
- `mesh`: keep a copy of the team's history and pass it on to teammates.
- `upnp`: ask your router to open a port so teammates elsewhere can reach you.
- `relay`: the relay that invite codes and hosts behind routers use.
- `hide-sender`: pass your changes to a teammate's computer first, so the host and validators see that teammate's address instead of yours. It is on unless you turn it off.

## Moving or sharing the host

| Command | What it does |
|---|---|
| `ehiko vote-host INVITE` | Votes to move hosting to another computer. Once enough votes arrive, members follow the new host. |
| `ehiko settings host INVITE` | Does the same as `vote-host`. |
| `ehiko settings host none` | Votes to run the team without a host. Validators then agree on each change, and newcomers join through them. It needs `ordering validators` first. |
| `ehiko settings backup-hosts INVITE[,INVITE] [--after 10m]` | Proposes backup hosts. If the host stays offline longer than the waiting time, members move to the first backup that answers. Use `off` to remove them. |
| `ehiko settings ordering validators` | Lets members who hold votes agree on each change together, with the host as a fallback. Use `host` to switch back. |
| `ehiko validators` | Shows how many votes each validator holds. |
| `ehiko validate` | Runs a validator on this computer, so your votes help agree on changes. |
| `ehiko validate --background` / `--stop` | Keeps the validator running in the background, or stops it. |
| `ehiko delegate NAME` / `me` | Gives your vote to another member anonymously, or takes it back. |
| `ehiko peers` | Shows teammates' computers this one knows, and how they reach it. |
| `ehiko relay [--listen ADDRESS]` | Runs a relay. Hosts behind routers connect through it, and invite codes are found through it. |
| `ehiko password` | Sets your password on the current host. |

## Git

You can bring a Git project in, keep using Git's command names, and write a Git copy back out.

| Command | What it does |
|---|---|
| `ehiko import-git [PATH]` | Brings in a Git repository's history, with its local and remote branches. Add `--force` to bring it into a project that already has versions. |
| `ehiko export-git FOLDER` | Writes a plain Git copy without authors and times. |
| `ehiko init`, `status`, `diff`, `commit`, `log`, `checkout`, `merge`, `rebase`, `cherry-pick`, `revert`, `clone`, `pull`, `push`, `fetch` | Git's names for the matching Ehiko commands. For example, `ehiko commit -m "MESSAGE"` saves and `ehiko checkout -b NAME` starts a branch. |

Ehiko keeps its own files out of Git, so a project can use both.

## Password, recovery and backups

Ehiko keeps your identity key on this computer. Your password protects it, and your recovery password or 26 recovery words get it back on any computer. Your backups are compressed copies of your projects. Bringing one back as yourself needs your password or your words.

```sh
ehiko setup                         # choose a password, check your words, pick backups, sharing and network
ehiko protect                       # set or change your password
ehiko bring-back 1                  # bring a deleted project back, with your password
ehiko bring-back 1 --from E:\       # on a new computer, from your backup folder
```

| Command | What it does |
|---|---|
| `ehiko setup` | Walks you through the basics: a new identity with a recovery password you choose (or 26 random recovery words), or your existing one, when Ehiko asks for your password, where backups go, sharing, network and the assistant. At the end it shows where to follow news about new versions and the GitHub page to star. Until it's done, Ehiko offers it before each command you type in a terminal. `--status` says whether it has been done. |
| `ehiko protect` | Sets your password, or changes it after asking for the current one. |
| `ehiko unlock` | Asks for your password and keeps Ehiko unlocked for the hours you chose. |
| `ehiko lock` | Locks Ehiko now, so it asks for your password next time. |
| `ehiko recovery-code` | Shows your 26 recovery words. `--file FILE` writes a printable copy, and `--saved` stops the reminder. If you use a recovery password, you don't need the words, and `--password` stops the reminder without showing them. |
| `ehiko recover [--key "TEXT"]` | Gets your identity back on this computer from your recovery password or your 26 recovery words. Without `--key` it asks, without showing what you type. Add `--force` to replace a different identity that is already here. |
| `ehiko backups [--from FOLDER]` | Lists your project backups, newest first. With `--from`, it lists the backups in a folder, such as a USB stick. |
| `ehiko bring-back N [--into FOLDER]` | Brings back project number N, with its history and the unsaved edits it had. It asks for your password. Use `--here` inside the folder it was in. |
| `ehiko bring-back N --from FOLDER` | Brings a project back from a backup folder. On a new computer, your password opens it, and this computer then has your identity too. |
| `ehiko bring-back N --from FOLDER --words "TEXT"` | Does the same with your recovery password or recovery words, when you don't have the password. If they belong to a different identity than the one that made the backup, for example because of a typo, it stops before changing anything. |

These settings belong to this computer. Change them with `ehiko config NAME VALUE`.

- `ask-password`: `restore` asks for your password only to bring back a backup. `session` asks when you start working, then stays unlocked.
- `unlock-hours`: how long Ehiko stays unlocked in `session` mode. With `0`, it asks for each command.
- `backup-here`: keep backups on this computer.
- `backup-folder`: also keep backups in this folder, such as a USB stick or a folder that syncs to the cloud. Use `off` to stop.

## Upkeep

| Command | What it does |
|---|---|
| `ehiko journal` | Shows a signed record of the actions taken on this computer. Add `--verify` to check nobody changed it, or `--export FILE` to save it. |
| `ehiko upgrade [--check]` | Installs the newest signed release of Ehiko. With `--check`, it only looks. |
| `ehiko convert [--words TEXT]` | Converts a project made by Ehiko 0.14 or older to the new format, which doesn't encrypt files. Its saved versions, branches and undo history are kept, and the old copy stays in `.ehiko-unused-old`. If the project was made with another identity, give that identity's recovery words, recovery password or identity key with `--words`, or type it when asked. Your identity on this computer stays the same. |
| `ehiko uninstall [--keep-data] [--yes]` | Removes Ehiko from this computer: your identity, settings, agents and backups, and the program if Ehiko's installer put it there. It asks you to type `uninstall` first, unless you add `--yes`. Projects, their history and the VS Code extension stay. With `--keep-data`, only the program is removed. |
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
| `ehiko ai share` | Lends your model to your team. Teammates add it with `ehiko ai add NAME CODE --shared`. |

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

## Agents

Agents are team members that an AI model runs on your computer. Their comments, approvals and proposals are anonymous, like everyone else's.

| Command | What it does |
|---|---|
| `ehiko agent add NAME [--model A,B] [--groups G]` | Adds an agent to the team. It asks to join like a person, and you or the team let it in, in the `agents` group or the groups you name. `--model` takes one model or several separated by commas. Without it, the agent uses your models. |
| `ehiko agent allow NAME JOBS` | Gives it jobs: `review` posts its model's review as an anonymous comment, `approve` approves when all of its models would, `check` runs the team's checks, `fix` works on issues labelled `agent` or assigned to it and proposes a fix, and `run "COMMAND"` lets it run a command to test its fixes. |
| `ehiko agent deny NAME JOBS` | Takes jobs back. |
| `ehiko agent list` | Lists this team's agents on this computer, with their model and jobs. |
| `ehiko agent run [NAME] [--once] [--every 60s]` | Lets the agents work on new proposals and issues, once or on a schedule. They work while this command runs. |
| `ehiko agent remove NAME` | Removes an agent from this computer. `ehiko admin remove NAME` takes it out of the team. |

## Less common

### Privacy extras

| Command | What it does |
|---|---|
| `ehiko audit request ID --reason "TEXT"` | Asks the team to reveal who wrote one entry. The entry ids are in `ehiko review --ids`. All members see the request, your name and the reason. It prints the request's id. |
| `ehiko audit approve ID` | Votes to reveal, using the request's id. The vote carries your name. With the majority rule, the author is revealed once more than half of all members agree. With named auditors, once enough of them agree. |
| `ehiko heads` / `ehiko witness LINE` | Checks that the host shows members the same history. One member shares a line from `heads`, another checks it with `witness`. |

### Your identity on this computer

| Command | What it does |
|---|---|
| `ehiko login NAME` / `ehiko logout` | Unlocks your identity on this computer, or removes it. |
| `ehiko recover NAME --server ADDRESS --key "TEXT"` | Sets a new password on a host with your recovery password or recovery words. |

### For experts and scripts

| Command | What it does |
|---|---|
| `ehiko watch [--every SECONDS]` | Keeps the project in sync until you stop it. |
| `ehiko bench` | Measures how fast Ehiko runs on your computer. |
| `ehiko api CALL` | Prints project information as JSON for editors and scripts. The calls are `state`, `team`, `proposal N`, `activity`, `diff`, `filediff`, `history`, `changes` and `file-history`. Add `--offline` to `state` to skip the network. |
| `ehiko serve` | Runs a plain host for a team that registers with accounts. `ehiko host` is the simpler choice. Add `--seal-empty` to make blocks even when nothing happens. |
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

The number from `ehiko review` refers to a proposal in `approve`, `comment`, `like` and `check`.
