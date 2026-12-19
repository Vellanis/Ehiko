# Getting started

This guide explains how to install Ehiko, how to start your own project and how to join a team.

## Install Ehiko

### From a release

You can install Ehiko with one line, without Rust. The script downloads the right build for your computer, checks it against the published checksums and puts `ehiko` on your PATH. You can also download the program yourself from the [releases page](https://github.com/Vellanis/Ehiko/releases/latest).

On Linux and macOS, run this in a terminal.

```sh
curl -fsSL https://github.com/Vellanis/Ehiko/releases/latest/download/install.sh | sh
```

On Windows, run this in PowerShell.

```powershell
irm https://github.com/Vellanis/Ehiko/releases/latest/download/install.ps1 | iex
```

### From source

You can also build Ehiko yourself with Rust 1.89 or newer, which you can install from https://rustup.rs.

```sh
git clone https://github.com/Vellanis/Ehiko
cd Ehiko
cargo install --path .
```

Cargo puts the `ehiko` program in its `bin` folder, which is normally already on your PATH. Run `ehiko version` to check that it worked.

### Choose how Ehiko works for you

After installing, the install script runs `ehiko setup`. If you installed another way, Ehiko offers the setup before your first command, and asks again until it's done. You can also run `ehiko setup` yourself at any time. It asks about the basics:

- **New or returning.** On a computer without an identity, you can start fresh or bring yours back with your recovery password or your 26 recovery words.
- **Your recovery password.** If you're new, you choose a recovery password of at least 12 characters. It brings your identity back on any computer. Ehiko doesn't store it, so keep it in a password manager or on paper. If you press Enter instead, Ehiko makes 26 random recovery words, shows them after the password step and asks for two of them to check.
- **Your password.** Ehiko asks for it either when you start working or only when you bring back a backup.
- **Your backups.** Keep compressed backups on this computer, in a folder you choose, or both.
- **Working with a team.** Whether `ehiko save` also sends your work for review, and whether your changes go out through a random teammate's computer, so the host sees that teammate's address instead of yours.
- **Your network.** Whether this computer keeps a copy of the team's history for teammates, asks your router to open a port, finds teammates on your network, and which relay to use.
- **The assistant.** If a model server runs on your computer, setup offers to use it for the assistant.

At the end, setup lists the commands for more choices, such as `ehiko config` for this computer and `ehiko settings` for your team. It then shows the X and LinkedIn pages of Akim Kern, who built Ehiko, where you can subscribe for updates, and the GitHub page, where you can star Ehiko.

### Keeping Ehiko up to date

Run `ehiko upgrade` to install the newest release. Ehiko only installs a release whose manifest is signed with the Ehiko release key, and it checks the size and fingerprint of the download before it replaces anything. Run `ehiko upgrade --check` to see whether a newer release exists without installing it.

Ehiko can convert a project made by Ehiko 0.14 or older to the new format and keep its saved versions. The new format doesn't encrypt files. It's your choice: in a terminal, Ehiko asks when you open such a project, and in VS Code the extension shows a Convert button. You can also run `ehiko convert` in the project. If the project was made with another identity, Ehiko asks for that identity's recovery words, recovery password or identity key, which is the code older versions showed with `ehiko recovery-code`. To start over without the old history, delete the project's `.ehiko` folder and run `ehiko start`; your files stay. After converting, the old copy is in a `.ehiko-unused-old` folder in the project, and you can delete it once your project looks right. A team link from the old version isn't carried over, so run `ehiko invite` to work with others again.

### Uninstalling Ehiko

Run `ehiko uninstall`. It lists what it will remove and asks you to type `uninstall` before it does anything. It stops background hosting, then removes your identity, settings, agents and backups, and the program if Ehiko's installer put it there. It removes the installer's PATH entry on Windows too. Your projects, the history in each project's `.ehiko` folder and the VS Code extension stay. With `--keep-data`, only the program is removed.

Keep your recovery password or recovery words if you might come back to your teams as the same person.

## Try it first with a practice team

Run `ehiko practice` before anything else. Ehiko plays three teammates, Ana, Ben and Cleo, on your computer, with the same commands real teammates use. You share a change, Ana comments on a line, Cleo comments and Ben approves, and you see that none of them is named. Then someone asks who wrote Cleo's comment, and the team takes a majority vote, 3 of the 4 of you, to reveal it in front of everyone. Nothing leaves your computer, and the practice team is removed afterwards.

Then Ehiko makes a small sample project called `ehiko-practice` where you can try saving, undoing and side ideas without touching any real work. Delete the folder when you are done. Run `ehiko practice --alone` to get only the sample project.

## Start your own project

Open a terminal in the folder you want to keep versions of and run `ehiko start`.

```sh
ehiko start --preset just-me
```

You can also give a folder name, and Ehiko creates it for you.

```sh
ehiko start myproject --preset just-me
```

The first time you use Ehiko, it creates an identity for you. Your identity is a private key that is stored in your home folder, protected for your user account and by your password, if you set one. Your recovery password or 26 recovery words move your identity to another computer or get it back after a lost laptop, so keep them somewhere safe.

If the folder already contains a Git repository, Ehiko brings in its history automatically.

### Choosing a preset

A preset sets sensible rules for the kind of project you are starting. You can change the rules later.

- `just-me` is for a project only you work on.
- `small-team` lets any teammate approve a change.
- `company` needs two approvals for a change, and admins decide team changes.
- `open-source` lets all members vote on team changes.

The rules are written to a file called `ehiko.policy` in your project, and you can edit it.

## Save your first version

Edit some files in any program you like, then run:

```sh
ehiko save "Wrote the first notes"
```

Ehiko has no staging area. The files in your folder are the pending change, so a save includes all the files you changed.

These commands help you look around:

```sh
ehiko changes
ehiko compare
ehiko history
```

`ehiko changes` lists the files you changed since your last save. `ehiko compare` shows the exact lines. `ehiko history` lists your saved versions.

If you make a mistake, `ehiko undo` takes back your last command, including any changes it made to your files.

## Invite teammates

When you want others to work with you, run:

```sh
ehiko invite
```

If the project is not shared yet, Ehiko founds a team and starts hosting it from your computer in the background. It then prints a code like `tiger-maple-river-4821` and a link like `ehiko://join/tiger-maple-river-4821@203.0.113.5:7070`. Send either one to your teammate.

A code expires after seven days. You can make it expire sooner with `ehiko invite --hours 2`. A code only lets someone ask to join, so a leaked code does not let anyone in by itself.

## Join a team

Run `ehiko join` with the code you received.

```sh
ehiko join tiger-maple-river-4821
```

On the same network, the code finds the host by itself. On a different network, the part of the link after `@` tells Ehiko which computers to ask. Ehiko asks for your name and a password, and then waits until a member lets you in.

A member lets you in with:

```sh
ehiko admit YOUR-NAME
```

In the VS Code extension, members who decide team changes can click **Let NAME in** instead.

## Ask for help

Run `ehiko` with no arguments inside a project to see where you are and what you might want to do next.

Run `ehiko ask` with a question in plain words to get a suggested command. Ehiko only suggests the command and does not run it.

```sh
ehiko ask "how do I get back yesterday's version?"
```

Run `ehiko help` to see the list of commands. The [commands page](COMMANDS.md) explains each one.
