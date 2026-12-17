# Contributing to Ehiko

Thank you for wanting to help. This page explains how you can help, and how to build and test Ehiko.

## Reporting bugs and ideas

Open an [issue](https://github.com/Vellanis/Ehiko/issues) to report a bug, ask a question or suggest an idea. For a bug, please include your operating system, the Ehiko version (`ehiko version`), what you did and what happened.

Please report security problems privately, as described in [SECURITY.md](SECURITY.md), and not in a public issue.

## Contributing code

Ehiko does not accept pull requests at the moment. If you would like to contribute code, please email akim.kern@gmail.com and tell us what you have in mind. We can then talk about how to work together.

Please do not paste code into issues. Describe the problem or idea instead.

## Building

You need Rust 1.89 or newer.

```sh
git clone https://github.com/Vellanis/Ehiko
cd Ehiko
cargo build
```

The program is written to `target/debug/ehiko`. Run `cargo install --path .` to install your build as `ehiko`.

## Running the tests

One command runs all the tests. You do not need Bash or Python. Continuous integration runs them on Windows, Linux and macOS.

```sh
cargo test
```

To check that the whole project works before you send a change, run the check script. It builds Ehiko, runs all the Rust tests and the VS Code extension tests, checks the no-comments rule, and ends with a short summary that says what passed and what failed.

```sh
powershell -ExecutionPolicy Bypass -File scripts/check.ps1   # Windows
sh scripts/check.sh                                          # Linux and macOS
```

The extension tests need Node.js.

The unit tests check the cryptography against official test vectors and cover storage, diffs, merging, the policy rules, the peer network messages and more. The tests in the `tests/` folder start real Ehiko processes and act out complete scenarios:

- `tests/adversarial.rs` uses modified clients and a dishonest host, and checks that honest members reject the tricks it tries.
- `tests/teams.rs` covers hosting, joining, reviews, team votes (including the team's AI model), moving the host and Git import and export.
- `tests/consensus.rs` runs four validators and checks agreement, delegation, fallback and recovery.
- `tests/tokens.rs` checks the anonymous token quotas and double-spend protection.
- `tests/local.rs` runs the commands that work without a team.
- `tests/easy.rs` covers presets, the guided start, invite codes, relays and signed upgrades.
- `tests/terminal_only.rs` checks that Ehiko has no browser page and opens no browser.
- `tests/e2e.rs` runs a host, a relay and four members through the team features, including a shared AI model, an assistant that proposes its work and reviews by several models.
- `tests/mesh.rs` checks that teammates on different networks find each other through the peer network.
- `tests/vault.rs` checks the recovery words, the recovery password, the password and unlocking, backups on this computer and in a chosen folder, bringing a project back on a new computer, and the guided setup.
- `tests/hostless.rs` runs a team that votes to drop its host, keeps working with only members' computers and lets a newcomer join through a validator.
- `tests/restore.rs` checks going back to old versions, leaving files out and finding the right project folder.
- `tests/startover.rs` checks starting a project in a folder that already has an `.ehiko` folder.
- `tests/commands.rs` runs every command at least once and checks that it works, using Git's names too. It reads the list of commands from the source code, so a new command without a test fails it. It also runs every command with wrong input and checks that none of them crashes or hangs.
- `tests/options.rs` checks that every option and setting the code reads is used by a test, and that options which take a value are parsed as such. It then runs the options and settings that other tests don't reach.
- `tests/workflows.rs` follows how people use Ehiko: a first day on your own, moving from Git, Git branches that only exist on a remote, a week in a team of six, an older project after an upgrade, a crash in the middle of a save, two saves at once and a project with 3000 files.
- `tests/ai.rs` checks the assistant with a stand-in model: permissions, every tool it can use and its mistakes, paths outside the project, step and time limits, swarms, reviews by several models, OpenAI-compatible servers with keys and which model is used.
- `tests/backup.rs` checks that Ehiko stays hidden from Git and that a deleted project comes back from its backup.
- `tests/agents.rs` adds an agent to a team and checks that it reviews, runs checks, approves, fixes an issue and can't approve its own fix.

Add `-- --nocapture` to see each check's result as it runs.

To check the VS Code extension, run `node tests/vscode.js`. It checks that the scripts inside each panel parse, draws the assistant panel with sample data and checks what each button and switch does. It also checks how the extension asks for your password when Ehiko is locked, and that every command in package.json is registered.

## Project rules

These are the rules the code follows.

- **No third-party dependencies.** `Cargo.toml` has an empty `[dependencies]` section, and the VS Code extension uses only Node and VS Code's own APIs. Continuous integration checks this.
- **No comments in the code.** The code should explain itself through clear names and small functions. Continuous integration rejects lines in `src/` and `tests/` that start with `//` or `/*`.
- **Security changes need extra care.** If you change the protocol, the cryptography, the relay or the release process, please also review `docs/THREAT_MODEL.md`.

## License

Ehiko is licensed under the GNU Affero General Public License, version 3 (AGPL-3.0-only).
