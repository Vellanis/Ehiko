<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.png">
    <img src="docs/assets/banner-light.png" alt="Ehiko: anonymous code review, hosted by your team. A street of houses, each team linked to its host." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/Vellanis/Ehiko/releases/latest"><img src="https://img.shields.io/github/v/release/Vellanis/Ehiko?label=download&color=4b47c4&style=flat-square" alt="Download the latest release"></a>
  <a href="https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko"><img src="https://img.shields.io/visual-studio-marketplace/v/Vellanis.ehiko?label=VS%20Code&color=4b47c4&style=flat-square" alt="VS Code extension"></a>
  <a href="https://discord.gg/4mXDn2ysyd"><img src="https://img.shields.io/badge/chat-Discord-4b47c4?style=flat-square" alt="Discord"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-4b47c4?style=flat-square" alt="License: AGPL-3.0"></a>
</p>

Ehiko is code hosting that your team runs itself. It keeps the history of your code on your own computers, and teammates review changes, comment on lines, track issues and run checks anonymously. You can use it from the terminal or with the [Ehiko extension for VS Code](https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko). The website is [ehiko.org](https://ehiko.org).

<p align="center">
  <a href="docs/GETTING_STARTED.md"><img src="https://img.shields.io/badge/Get_started-4b47c4?style=for-the-badge" alt="Get started"></a>
  <a href="docs/USING_EHIKO.md"><img src="https://img.shields.io/badge/Guide-4b47c4?style=for-the-badge" alt="Guide"></a>
  <a href="docs/COMMANDS.md"><img src="https://img.shields.io/badge/Commands-4b47c4?style=for-the-badge" alt="Commands"></a>
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/Contributing-4b47c4?style=for-the-badge" alt="Contributing"></a>
</p>

### What it's for

<img src="docs/assets/icons/hosted.svg" width="18" align="top" alt=""> **Your own hosting.** Your team hosts its code on its own computers, with history stored compressed. 

<img src="docs/assets/icons/anonymous.svg" width="18" align="top" alt=""> **Anonymous reviews.** Approve, comment on lines, open issues and report test results anonymously, or add your name when you want.

<img src="docs/assets/icons/rules.svg" width="18" align="top" alt=""> **Team decisions.** Agree on rules together instead of one admin deciding.

<img src="docs/assets/icons/agents.svg" width="18" align="top" alt=""> **Agents on the team.** Add AI agents as members. They review proposals, run checks, fix issues and approve each other's work, and their approvals are anonymous like everyone else's. See [agents](docs/USING_EHIKO.md#agents).

### How it looks

<p align="center">
  <img src="docs/assets/screenshot-vscode.png" alt="The Ehiko panel in VS Code" width="634">
</p>

This is the Ehiko extension for VS Code. You type what you changed and press **Save**, review your teammates' changes, and switch between side ideas from one panel. The assistant uses AI models that run on your own computer, through Ollama, LM Studio, llama.cpp or vLLM, so your code stays with you. You decide what it may do in each project, and its changes land in a separate idea for you to review.

### How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/how-it-works-dark.png">
    <img src="docs/assets/how-it-works-light.png" alt="You save a change, your team hosts it, and teammates approve it anonymously" width="100%">
  </picture>
</p>

You save a change on your computer. A computer your team runs stores it, compressed. Teammates approve it anonymously, and members' computers check the team's rules. The [how it works](docs/HOW_IT_WORKS.md) page explains the details.

### Who can see what

Code is stored plain and compressed, so the team, the host and your network can read it. The host only hands the code to team members. People outside the team see the team's names and votes, which they need to join, but not its code or comments.

Approvals, comments, issues and check results carry no names. Ring signatures prove that a team member sent them without showing which one. When a teammate's computer is online, your changes go out through it, so the host sees that teammate's network address instead of yours. Revealing who wrote one anonymous entry takes a majority vote of all members, and the whole team sees the request and the result. A team can name a smaller group of auditors instead.

If the host goes offline, the team can let validators carry on, let a backup host take over, or vote to run with no host at all. The [limitations](docs/LIMITATIONS.md) page lists what Ehiko doesn't hide.

### Get started

Download Ehiko for Windows, Linux or macOS from the [latest release](https://github.com/Vellanis/Ehiko/releases/latest). You don't need Rust. Or install it with one line, which also checks the download.

On Windows, run this in PowerShell.

```powershell
irm https://github.com/Vellanis/Ehiko/releases/latest/download/install.ps1 | iex
```

On Linux and macOS, run this in a terminal.

```sh
curl -fsSL https://github.com/Vellanis/Ehiko/releases/latest/download/install.sh | sh
```

You can also build it from source with Rust 1.89 or newer: `cargo install --path .` in a copy of this repository.

If you use VS Code, install the [Ehiko extension](https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko) from the Visual Studio Marketplace, or search for **Ehiko** in the Extensions panel. Then open a folder, click the **E** icon and choose **Start a project here**.

To see what Ehiko does before you invite anyone, run `ehiko practice`. Ehiko plays three teammates on your computer who comment on and approve your change anonymously, and then the team votes, by majority, to reveal who wrote one comment. Then it makes a sample project for you to try things in. Nothing leaves your computer.

```sh
ehiko practice
```

If you prefer the terminal, these commands start a project and invite your team.

```sh
ehiko start myproject      # start a project
ehiko save "First notes"   # save a version
ehiko invite               # get a code for teammates
ehiko join CODE            # a teammate joins with the code
```

The [getting started guide](docs/GETTING_STARTED.md) explains each step.

### Learn more

The [limitations](docs/LIMITATIONS.md) and [threat model](docs/THREAT_MODEL.md) pages explain what Ehiko protects. To report a vulnerability, see the [security policy](SECURITY.md). For bugs and ideas, open an [issue](https://github.com/Vellanis/Ehiko/issues) or ask on [Discord](https://discord.gg/4mXDn2ysyd).

Ehiko is free software under the [GNU Affero General Public License, version 3](LICENSE).

If you appreciate the work or enjoyed using Ehiko feel free to star it!

> [!WARNING]
> **Ehiko is experimental and has not been audited. Feel free to contact the founder to report bugs, suggest features, ask questions.**
