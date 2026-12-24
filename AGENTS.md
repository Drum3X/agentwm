# agentwm: agent rules

agentwm is becoming a desktop environment: its own compositor (Rust, Smithay) and its own shell, which depend on each other, and a desktop that AI agents can use with permission. Agents write all the code; the owner decides, tries things by hand and approves.

**The project is starting over (2026-12-24).** The old plan, rules and design are gone on purpose; do not dig them out of git history unless the owner asks. What is settled and what is still to be talked about is in `docs/YENI-BASLANGIC.md`. New rules will be written there and here together with the owner.

## Talking

- Decisions come out of long, open conversations. No multiple-choice cards, no lists of questions to tick off, no pushing for a quick, clear answer.
- One subject at a time. Say what you think and why, bring examples and objections, ask what lies behind a wish, come back to earlier points.
- Something is decided only when the owner says so. Then write it down in `docs/YENI-BASLANGIC.md`, briefly.
- Write no code and install nothing before the conversations are finished, apart from design work on the web once the talk gets there.

## Working

- Lean: the main session writes the code; subagents only for large pieces that do not depend on each other. Run only the tests of what changed.
- Everything builds in the dev shell: `nix develop -c <command>`.

## Always

- Agent input must never reach the permission question or anything else that grants rights. A change near input or permissions needs a test that shows it.
- Never touch the owner's running session or the real `~/.config`; nested runs use their own temporary XDG dirs.
- Never force-push or rewrite pushed history.
- Code taken from another project names its source (repository and commit) at the top of the file.
- Docs are in Turkish, plain language; code, identifiers and commit messages in English.
