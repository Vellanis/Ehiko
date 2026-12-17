<p align="center">
  <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/banner-light.png" alt="Ehiko: code hosting your team runs" width="100%">
</p>

Ehiko is code hosting that your team runs itself. It keeps the history of your code on your own computers, and teammates review changes, track issues and run checks anonymously. This extension brings Ehiko into VS Code, so you can save, review and work with a team without opening a terminal.

## What it's for

<table>
  <tr>
    <td width="33%" valign="top">
      <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/icons/hosted.png" width="32" alt=""><br>
      <b>Your own hosting</b><br>
      Your team hosts its code on its own computers, with history stored compressed.
    </td>
    <td width="33%" valign="top">
      <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/icons/anonymous.png" width="32" alt=""><br>
      <b>Anonymous reviews</b><br>
      Approve, comment on lines, open issues and report test results anonymously.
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
  <img src="https://raw.githubusercontent.com/Vellanis/Ehiko/main/docs/assets/how-it-works-light.png" alt="You save a change, your team hosts it, and the team approves it" width="100%">
</p>

You save a change on your computer. A computer your team runs stores it, compressed. Teammates approve it anonymously, and members' computers check the team's rules. The [how it works](https://github.com/Vellanis/Ehiko/blob/main/docs/HOW_IT_WORKS.md) page explains the details.

## Reviews, issues and checks

The Reviews view lists proposals with their approvals and check results. Open a proposal's changes and click the plus next to a line to comment on it, or resolve a thread when it's done. **Run checks** runs the team's tests from `ehiko.checks` on a proposal and posts the result without your name. The Issues view lists the team's issues, and you can open, comment on and close them from there.

## Who can see what

Code is stored plain and compressed. The host gives it only to team members, and people outside the team see only names and votes. Approvals, comments, issues and check results carry no names, and your changes go out through a teammate's computer when one is online. The [limitations](https://github.com/Vellanis/Ehiko/blob/main/docs/LIMITATIONS.md) page lists what Ehiko doesn't hide.

If the host goes offline, the team can let validators carry on, let a backup host take over, or vote to run with no host at all.

## Get started

If the Ehiko program isn't installed, the extension offers to download it. You can also get it from the [releases page](https://github.com/Vellanis/Ehiko/releases/latest), or build it from source as the [getting started guide](https://github.com/Vellanis/Ehiko/blob/main/docs/GETTING_STARTED.md) shows. Then open a folder in VS Code, click the **E** icon and choose **Start a project here**. To work with others, click **Invite a teammate** and share the code it copies.

If a project folder is deleted by accident, open an empty folder in the same place and click **Start a project here**. Ehiko offers to bring the project back from its backup, with the unsaved edits it had. Ehiko also hides its own files from Git.

The first time, the extension offers **Set up**, which opens Ehiko's setup in a terminal. There you choose a recovery password and a password, and pick where backups go, such as a USB stick. If you choose to unlock once per session, the extension asks for your password when Ehiko is locked. **ehiko: Lock now** locks it again.

## Learn more

The website is [ehiko.org](https://ehiko.org). The source code and all the documentation are in the [original Ehiko repository](https://github.com/Vellanis/Ehiko). If you find a bug or have an idea, please open an [issue](https://github.com/Vellanis/Ehiko/issues). Ehiko and this extension are free software under the [GNU Affero General Public License, version 3](https://github.com/Vellanis/Ehiko/blob/main/LICENSE).

> **Ehiko is experimental and has not been audited.** The [limitations](https://github.com/Vellanis/Ehiko/blob/main/docs/LIMITATIONS.md) page explains where its protection currently ends.
