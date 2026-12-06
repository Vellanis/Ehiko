<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.png">
    <img src="docs/assets/banner-light.png" alt="ehiko: private, anonymous version control" width="100%">
  </picture>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-4b47c4?style=flat-square" alt="License: AGPL-3.0"></a>
  <a href="docs/LIMITATIONS.md"><img src="https://img.shields.io/badge/status-early%20prototype-b06f12?style=flat-square" alt="Status: Experimental"></a>
</p>

<br>

Ehiko is version control for teams that want privacy. It keeps the history of your files, encrypts everything, and lets teammates review changes without names.


## What it's for

<table>
  <tr>
    <td width="33%" valign="top">
      <img src="docs/assets/icons/encrypted.svg" width="32" alt=""><br>
      <b>Private history</b><br>
      Keep versions of your files on a host that can't read them.
    </td>
    <td width="33%" valign="top">
      <img src="docs/assets/icons/anonymous.svg" width="32" alt=""><br>
      <b>Anonymous reviews</b><br>
      Approve and comment on changes without your name attached.
    </td>
    <td width="33%" valign="top">
      <img src="docs/assets/icons/rules.svg" width="32" alt=""><br>
      <b>Team decisions</b><br>
      Agree on rules together instead of one admin deciding.
    </td>
  </tr>
</table>

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/how-it-works-dark.png">
    <img src="docs/assets/how-it-works-light.png" alt="You save a change, the host keeps it scrambled, the team approves it" width="100%">
  </picture>
</p>

Your change is encrypted on your computer. The host stores it but can't read it. Teammates approve it without names, and every computer checks the team's rules. [More details](docs/HOW_IT_WORKS.md).

<p align="center">
  <img src="docs/assets/screenshot-vscode.png" alt="Ehiko in VS Code" width="100%">
</p>

## Get started

Ehiko has no downloads yet. Build it with Rust 1.89 or newer:

```sh
git clone https://github.com/Vellanis/Ehiko
cd Ehiko
cargo install --path .
```

Then start a project and invite your team:

```sh
ehiko start myproject      # start a project
ehiko save "First notes"   # save a version
ehiko invite               # get a code for teammates
ehiko join CODE            # a teammate joins with the code
```

Ehiko has been used on Windows. Its automated tests also pass on Linux. The VS Code extension is in [`vscode/`](vscode/README.md).

## Learn more

- [Getting started](docs/GETTING_STARTED.md)
- [Commands](docs/COMMANDS.md)
- [How it works](docs/HOW_IT_WORKS.md)
- [Limitations](docs/LIMITATIONS.md)
- [Contributing](CONTRIBUTING.md)

## License

[AGPL-3.0](LICENSE)

> [!WARNING]
> Ehiko is an early prototype and has not been audited. Don't use it for real secrets yet. See [Limitations](docs/LIMITATIONS.md).