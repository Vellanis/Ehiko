# Commands

This page lists Ehiko's commands with a short explanation. Run `ehiko help` to see the same list in your terminal.

Words in capitals are things you fill in. Words in square brackets are optional.

## Everyday work

- `ehiko` shows where you are and what you might do next. Outside a project, it offers to start a project, join a team or practise.
- `ehiko save "MESSAGE"` saves a version of your files and, on a team, sends it for review.
- `ehiko undo` takes back the last thing you did, including the changes it made to your files.
- `ehiko idea NAME` starts a side idea, or switches to it if it already exists.
- `ehiko ideas` lists your side ideas.
- `ehiko share` sends your work to the team for review.
- `ehiko sync` brings in the team's latest work.
- `ehiko conflicts` shows overlapping changes side by side.
- `ehiko keep mine`, `ehiko keep theirs` and `ehiko keep both` choose what to keep when changes overlap.
- `ehiko ui` opens these actions in your browser.
- `ehiko ask "QUESTION"` suggests a command for what you want to do, but does not run it.
- `ehiko practice` makes a small sample project to try things in.

## Starting and joining

- `ehiko start [FOLDER] [--preset PRESET]` starts a project. The presets are `just-me`, `small-team`, `company` and `open-source`.
- `ehiko invite [--hours N]` prints a short code for teammates and starts hosting in the background if needed.
- `ehiko join CODE` joins a team with a code or an `ehiko://join/` link.
- `ehiko host` lets teammates reach this computer. Add `--background` to keep it running in the background, `--stop` to stop it, or `--relay ADDRESS` to be reachable through a relay.

## Saving your work

- `ehiko changes` lists the files you changed.
- `ehiko compare` shows the exact lines that changed.
- `ehiko record "MESSAGE"` saves a version without sharing it. Add `--amend` to replace your last version.
- `ehiko history` lists past versions.
- `ehiko show [VERSION] FILE` prints a file as it was in a version.
- `ehiko discard [FILES]` throws away edits you have not saved.
- `ehiko restore VERSION [FILES]` puts files back to how they were in a version, as changes you can save.
- `ehiko ignore PATTERN` tells Ehiko to leave matching files alone. Add `--list` to see the patterns or `--remove PATTERN` to remove one.

## Side branches

- `ehiko branch NAME` makes a branch, and `ehiko switch NAME` goes to it.
- `ehiko combine NAME` brings a branch into the current one. Add `--abort` to cancel.
- `ehiko move NAME` replays your work on top of another branch. Add `--continue` or `--abort` when it stops.
- `ehiko copy-change VERSION` takes one change from somewhere else.
- `ehiko reverse VERSION` undoes one old change.

## Working with your team

- `ehiko propose` suggests your work for the main version. `ehiko save` and `ehiko share` do this for you.
- `ehiko review` lists numbered proposals and their comments.
- `ehiko approve N` approves proposal number N anonymously.
- `ehiko comment N "TEXT"` comments on proposal number N anonymously.
- `ehiko like N` likes proposal number N anonymously.
- `ehiko admit NAME [GROUPS]` votes to let in someone who ran `ehiko join`.
- `ehiko votes` lists team changes that are waiting for votes, and `ehiko vote N` votes for one.
- `ehiko settings [NAME VALUE]` shows or proposes team rules, such as who decides, how many votes are needed, the auditors, the host, the ordering mode, the relay and the AI model.
- `ehiko config [NAME VALUE]` shows or changes this computer's own settings, such as `relay`, `lan`, `autoshare`, `mesh` and `upnp`.
- `ehiko members` lists people and groups.
- `ehiko access` gives an access review. Add `--export FILE.csv` to save it.

## Agreeing without a single host

- `ehiko delegate NAME` privately gives your vote to another member, and `ehiko delegate me` takes it back.
- `ehiko validators` shows how many votes each member holds.
- `ehiko validate` runs a validator, so that your votes help agree on new changes.
- `ehiko settings ordering validators` proposes that vote holders agree on each change, with the host as a fallback.

## Moving the team

- `ehiko vote-host INVITE` votes to move hosting to another computer.
- `ehiko settings backup-hosts INVITE[,INVITE] [--after 10m]` proposes backup hosts. If the host stays offline longer than the waiting time, members' computers vote for the first backup that answers. `ehiko settings backup-hosts off` removes them.
- `ehiko password` sets your password on the current host.
- `ehiko relay [--listen ADDRESS]` runs a relay that hosts behind routers can connect through.

## Git

- `ehiko import-git [PATH]` brings in a Git repository's history.
- `ehiko export-git FOLDER` writes a plain Git copy with authors and times hidden.
- Git's own command names also work: `init`, `status`, `diff`, `commit`, `log`, `checkout`, `merge`, `rebase`, `cherry-pick`, `revert`, `clone`, `pull`, `push` and `fetch`.

## Security and upkeep

- `ehiko journal` shows the signed record of actions on this computer. Add `--verify` to check it or `--export FILE` to save it.
- `ehiko backups` lists the backups Ehiko keeps of each project on this computer. `ehiko bring-back NUMBER` brings a deleted project back. Add `--into FOLDER` to choose where, or use `--here` in the folder it was in.
- `ehiko recovery-code` shows your recovery code. Add `--file FILE` to write a printable copy or `--saved` to confirm you have stored it.
- `ehiko upgrade` installs the newest signed release. Add `--check` to only look.
- `ehiko sbom [--out FILE]` writes a software bill of materials in CycloneDX format.
- `ehiko version` prints which version of Ehiko this is.

## Peer network

- `ehiko peers` shows the teammates' computers this one knows about, and how others reach it.

## Assistant

These commands use AI models on your own computer, through Ollama or an OpenAI-compatible server such as LM Studio, llama.cpp or vLLM.

- `ehiko ai` shows the model you use and what the assistant may do in this project.
- `ehiko ai ask "QUESTION" [--file PATH] [--changes]` answers questions about your project.
- `ehiko ai do "TASK" [--steps N]` works on a task. Its changes land in a new idea.
- `ehiko ai swarm "TASK" [--helpers N] [--models a,b]` splits a task between helpers who work at once, and a checker combines their work.
- `ehiko ai review [N] [--models a,b] [--comment]` lets several models review a proposal or your unsaved changes.
- `ehiko ai allow read | edit | run "COMMAND" | propose` sets what the assistant may do here, and `ehiko ai deny ...` takes it back. `ehiko ai permissions` shows them.
- `ehiko ai models` lists your model servers. `ehiko ai add NAME URL [--kind ollama|openai] [--model M] [--remote] [--key-env VAR]` adds one, `ehiko ai remove NAME` removes it, and `ehiko ai use NAME` picks the one you use. `ehiko ai test [NAME]` checks it answers.
- `ehiko ai share [--port P] [--public ADDRESS]` lends your model to your team. Teammates add it with `ehiko ai add NAME CODE --shared`.
- `ehiko settings ai-model NAME` proposes one model for the whole team.
- `ehiko assist title` suggests a save message.
- `ehiko assist explain` explains your changes in plain words.
- `ehiko assist check` looks for mistakes before you save.
- `ehiko assist file PATH` explains a file.
- `ehiko assist summarize VERSION [BASE]` summarizes a change.
- `ehiko assist catchup [N]` summarizes the team's recent work.
- `ehiko assist resolve FILE` suggests how to combine overlapping changes.
- `ehiko assist paraphrase "TEXT"` rewrites text so your writing style is harder to recognize.
- `ehiko assist status` shows whether your model is running and which models it offers.
- `ehiko assist pull MODEL` downloads a model through Ollama.

## Less common

- `ehiko login NAME`, `ehiko logout` and `ehiko recover NAME` manage your identity on this computer.
- `ehiko audit request ID --reason "TEXT"` and `ehiko audit approve ID` start and approve a logged request to reveal who made one entry.
- `ehiko cover [--every 5m]` sends one encrypted cover message on a fixed clock. Shared changes, approvals and comments wait for the next message, and large saves go out in equal pieces. This hides when you work and how big your saves are. The VS Code extension starts it for you.
- Add `--now` to a command to send it right away while cover traffic runs. The host then sees when you sent it and roughly how big it is.
- `ehiko heads` and `ehiko witness LINE` check whether the host shows members the same history.
- `ehiko watch [--every SECONDS]` keeps the project in sync until you stop it.
- `ehiko bench` measures how fast Ehiko runs on your computer.
- `ehiko serve`, `register`, `connect`, `copy`, `send`, `update`, `admin` and `api` are lower-level forms of the commands above.

## Referring to versions

You can refer to a version in several ways. A branch name means the latest version on that branch. `@` means where you are now. A number from `ehiko review` means that proposal. A version id is written in hexadecimal, and a change id is written in the letters `k` to `z`, so the two look different.
