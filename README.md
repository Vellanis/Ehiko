<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.png">
    <img src="docs/assets/banner-light.png" alt="Ehiko: private, anonymous version control" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/Vellanis/Ehiko/releases/latest"><img src="https://img.shields.io/github/v/release/Vellanis/Ehiko?label=download&color=4b47c4&style=flat-square" alt="Download the latest release"></a>
  <a href="https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko"><img src="https://img.shields.io/visual-studio-marketplace/v/Vellanis.ehiko?label=VS%20Code&color=4b47c4&style=flat-square" alt="VS Code extension"></a>
  <a href="https://discord.gg/4mXDn2ysyd"><img src="https://img.shields.io/badge/chat-Discord-4b47c4?style=flat-square" alt="Discord"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-4b47c4?style=flat-square" alt="License: AGPL-3.0"></a>
</p>

Ehiko is version control for teams that want privacy. It keeps the history of your files, encrypts them, and lets teammates review changes anonymously. You can use it from the terminal or with the [Ehiko extension for VS Code](https://marketplace.visualstudio.com/items?itemName=Vellanis.ehiko). The website is [ehiko.org](https://ehiko.org).

<p align="center">
  <a href="docs/GETTING_STARTED.md"><img src="https://img.shields.io/badge/Get_started-4b47c4?style=for-the-badge" alt="Get started"></a>
  <a href="docs/USING_EHIKO.md"><img src="https://img.shields.io/badge/Guide-4b47c4?style=for-the-badge" alt="Guide"></a>
  <a href="docs/COMMANDS.md"><img src="https://img.shields.io/badge/Commands-4b47c4?style=for-the-badge" alt="Commands"></a>
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/Contributing-4b47c4?style=for-the-badge" alt="Contributing"></a>
</p>

### What it's for

<img src="docs/assets/icons/encrypted.svg" width="18" align="top" alt=""> **Private history.** Keep versions of your files on a host that stores them only in encrypted form.

<img src="docs/assets/icons/anonymous.svg" width="18" align="top" alt=""> **Anonymous reviews.** Approve and comment on changes anonymously.

<img src="docs/assets/icons/rules.svg" width="18" align="top" alt=""> **Team decisions.** Agree on rules together instead of one admin deciding.

### How it looks

<p align="center">
  <img src="docs/assets/screenshot-vscode.png" alt="The Ehiko panel in VS Code" width="634">
</p>

This is the Ehiko extension for VS Code. You type what you changed and press **Save**, review your teammates' changes, and switch between side ideas from one panel. The assistant uses AI models that run on your own computer, through Ollama, LM Studio, llama.cpp or vLLM, so your code stays with you. You decide what it may do in each project, and its changes land in a separate idea for you to review.

### How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/how-it-works-dark.png">
    <img src="docs/assets/how-it-works-light.png" alt="You save a change, the host keeps it encrypted, and the team approves it" width="100%">
  </picture>
</p>

Your change is encrypted on your computer. The host stores it in encrypted form. Teammates approve it anonymously, and members' computers check the team's rules. The [how it works](docs/HOW_IT_WORKS.md) page explains the details.

### What the host can see

The host stores your files, file and folder names, save messages, comments and votes in encrypted form, and it does not learn which member did what. While VS Code is open, the extension sends small encrypted messages on a fixed clock, and your actions take their place. Large saves go out in equal pieces. This hides when you work and how big your saves are, at the cost of speed: a shared change can take around 5 minutes to arrive.

The host can still see when your editor is open, your network address unless you use a relay, the time of team changes such as joins and votes, and the total size of the history. The [limitations](docs/LIMITATIONS.md) page lists the rest.

The team keys and all connections also use ML-KEM, a method designed to resist future quantum computers, and connection keys are replaced every few minutes. If the host goes offline, the team can let validators carry on, or let a backup host it chose take over on its own.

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

> [!WARNING]
> **Ehiko is experimental and has not been audited.**