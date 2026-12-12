<p align="center">
  <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/banner-light.png" alt="Ehiko: private, anonymous version control" width="100%">
</p>

Ehiko is version control for teams that want privacy. It keeps the history of your files, encrypts them, and lets teammates review changes anonymously. This extension brings Ehiko into VS Code, so you can save, review and work with a team without opening a terminal.

## What it's for

<table>
  <tr>
    <td width="33%" valign="top">
      <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/icons/encrypted.png" width="32" alt=""><br>
      <b>Private history</b><br>
      Keep versions of your files on a host that stores them only in encrypted form.
    </td>
    <td width="33%" valign="top">
      <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/icons/anonymous.png" width="32" alt=""><br>
      <b>Anonymous reviews</b><br>
      Approve and comment on changes anonymously.
    </td>
    <td width="33%" valign="top">
      <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/icons/rules.png" width="32" alt=""><br>
      <b>Team decisions</b><br>
      Agree on rules together instead of one admin deciding.
    </td>
  </tr>
</table>

## How it looks

<p align="center">
  <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/screenshot-vscode.png" alt="The Ehiko panel in VS Code" width="634">
</p>

Click the **E** icon in the activity bar to open Ehiko. Type what you changed and press **Save**, or use Ctrl+Enter. Your changes also appear in the Source Control panel with side-by-side diffs. The assistant uses AI models that run on your own computer, through Ollama, LM Studio, llama.cpp or vLLM, so your code stays with you. You choose what it may do in each project: read files, edit them in a separate idea, run the commands you allow, or propose its work to the team. It can also split a task between several helpers, let several models review a change, and use a model a teammate shares.

## How it works

<p align="center">
  <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/how-it-works-light.png" alt="You save a change, the host keeps it encrypted, and the team approves it" width="100%">
</p>

Your change is encrypted on your computer. The host stores it in encrypted form. Teammates approve it anonymously, and members' computers check the team's rules. The [how it works](https://github.com/Vellanis/Ehiko/blob/main/docs/HOW_IT_WORKS.md) page explains the details.

## What the host can see

The host stores your files, file names, save messages, comments and votes in encrypted form, and it does not learn which member did what. While VS Code is open, the extension sends a small encrypted message every 5 minutes, and your shared changes, approvals and comments take the place of these messages. Large saves go out in equal pieces. This hides when you work and how big your saves are, but a shared change can take around 5 minutes to reach your team. You can change the pace or turn this off with the **Cover Traffic** settings.

The host can still see when your editor is open, your network address, the time of team changes such as joins and votes, and the total size of the history. The [limitations](https://github.com/Vellanis/Ehiko/blob/main/docs/LIMITATIONS.md) page lists the rest.

The team keys and all connections also use ML-KEM, a method designed to resist future quantum computers, and connection keys are replaced every few minutes. If the host goes offline, the team can let validators carry on, or let a backup host it chose take over on its own.

## Get started

Download the Ehiko program from the [releases page](https://github.com/Vellanis/Ehiko/releases/latest), or build it from source as the [getting started guide](https://github.com/Vellanis/Ehiko/blob/main/docs/GETTING_STARTED.md) shows. Then open a folder in VS Code, click the **E** icon and choose **Start a project here**. To work with others, click **Invite a teammate** and share the code it copies.

If a project folder is deleted by accident, open an empty folder in the same place and click **Start a project here**. Ehiko offers to bring the project back from its backup. Ehiko also hides its own files from Git.

## Learn more

The website is [ehiko.org](https://ehiko.org). The source code and all the documentation are in the [original Ehiko repository](https://github.com/Vellanis/Ehiko). If you find a bug or have an idea, please open an [issue](https://github.com/Vellanis/Ehiko/issues). Ehiko and this extension are free software under the [GNU Affero General Public License, version 3](https://github.com/Vellanis/Ehiko/blob/main/LICENSE).

> **Ehiko is experimental and has not been audited.** The [limitations](https://github.com/Vellanis/Ehiko/blob/main/docs/LIMITATIONS.md) page explains where its protection currently ends.
