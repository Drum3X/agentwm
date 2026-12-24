# agentwm: agent rules

> **Reset in progress (2026-12-24).** The project is no longer a standalone window manager but a **desktop environment** whose compositor depends on its own shell. Read `docs/YENI-BASLANGIC.md` first and follow its order. Until the new rules are written, "How work runs", "Checks", "Manual tests" and the documents listed below (except `docs/MIMARI.md`) are suspended. Instead: the main session writes the code itself; subagents only for large, independent pieces; run only the tests of what changed; no reviewers, cards or per-change docs. Design is made on the web first and moved to the shell once approved; write no other code before the owner has approved steps 1-4 there. "Rules without exceptions" and "Never force-push" still hold.

agentwm is a desktop environment (Rust, its compositor on Smithay) for its owner's daily use and, at the same time, a desktop that AI agents can use: the compositor has its own MCP server, agents see windows as structured data, work on their own virtual screens with their own seats, and reach the user's windows only with permission. All code is written by AI agents; the owner does not write or review code. They decide, test by hand and approve.

Where things are written (docs are in Turkish, plain language; code, identifiers, commit messages and this file in English):

- `docs/ROADMAP.md`: the plan. State, the cards in order, what done means. The only plan.
- `docs/MIMARI.md`: architecture and lasting decisions, the agent API, risks.
- `docs/TASARIM.md`: the UI rule book. `docs/LIQUIDGLASS.md`: how the glass works, its cost rules (§10), the island's behaviour (§11).
- `docs/DENEME.md`: only what still waits for the owner's eye.
- `docs/research/`: research. `docs/arsiv/`: history; never a source of current rules.

## How work runs

- Work moves in **cards** from `docs/ROADMAP.md`: one outcome, one commit, about 15-30 minutes. Split a bigger one before starting it.
- **Main session (orchestrator):** talks with the owner, settles design questions, briefs the workers, runs the quick check (`scripts/check`) after each card, the full one (`scripts/check --full`) and the install (`scripts/install`) once when the whole request is done, looks at the result, updates the docs' state. It does not write code.
- **Worker (subagent):** does one card. Reads only what the brief names, runs only the tests its change touches, commits, reports, stops. It does not run the full check, install, or start the next card.
- **Reviewer (fresh subagent, read-only):** for visible changes. Compares screenshots and the diff with `docs/TASARIM.md` and reports only real violations.
- Workers run one after another; several at once when their files do not overlap, each extra one in its own worktree. At most two run heavy tests at the same time: load breaks timing tests. Read-only reviewers may run at any time.
- A brief names: the outcome, the files to start from, what is out of scope, the tests to run, the evidence to bring back. Under about 40 lines; it points to the docs instead of repeating them.

### Worker rules

- Two failed attempts at the same problem: stop and report what you learned.
- The card turns out bigger than its brief: commit the finished, tested part and report the rest. Do not widen it.
- Never wait with `sleep` or `pgrep` loops (`pgrep -f` matches its own command line and hangs). Run a long command once in the foreground, or in the background and let its notification wake you.
- Screenshot grids: only the component the card touches.
- Report in at most 20 lines: commit, what changed, evidence, what is left open.

## Checks

- Everything runs in the dev shell: `nix develop -c <command>`.
- While working: `cargo test -p <crate> <filter>`; compositor behaviour: `cargo test -p agentwm-compositor --test headless <filter>`.
- Quick check per card, before its push: `scripts/check` (formatting, clippy, the fast tests and the slow ones the change touches; it names what it left out; logs in `target/check/`).
- Full check once, before the install: `scripts/check --full` (every test), or `--nix` (full, and builds the package) when dependencies, the flake or new files are involved. `scripts/install` refuses a commit without it.
- Slow tests (about 10 s or more) are listed in `.config/nextest.toml`; which files need which is in `scripts/changes.sh`. Keep both true when adding a slow test or a source file.
- Every change needs evidence. Layout logic: unit and property tests. Compositor behaviour: an integration test or a nested run, with a screenshot when it is visual. Agent API: MCP tests and a run of the agent task tests. "It compiles" is not evidence.
- A flaky test is a bug: fix its cause, do not just rerun it.

## Rules without exceptions

- Agent input must never reach the permission prompt or anything else that grants rights. Any change near input routing or permissions needs a test that shows this still holds.
- Never touch the user's running session: nested tests use their own temporary XDG dirs. Never start `agentwm`, `agentwm-shell` or a GUI program against it. Never write to the real `~/.config`.
- Never force-push or rewrite pushed history.
- `agentwm-layout` stays free of Wayland and Smithay types; so do the pure parts of `agentwm-agent` (permission rules, sessions, the action log).
- All UI is built from `agentwm-ui` components and follows `docs/TASARIM.md`. A new component, or any design choice not covered there, is decided with the owner first.
- Code copied or adapted from another project says where it came from (repository and commit) at the top of the file (for a whole crate, in its `lib.rs`).
- Keep comments to what the code cannot say itself. Keep files under about 1,500 lines.

## Git and releases

- One branch, `main`. One commit per card. The worker commits; the main session pushes after the quick check passes, without asking; the full check runs once before the install.
- Install once, when all the work of the owner's request is finished, not after every card; in between only when the owner wants to try something.
- GitHub CI runs only for finished stages: when a whole stage is done and approved, tag the commit `stage-N` and push the tag.
- When the owner says to go on, the previous piece counts as approved.

## Manual tests

- Only for what needs a human: looking, using it by hand, deciding. Never ask the owner to run what an agent can run.
- Keep them few, write them in the chat reply and in `docs/DENEME.md`, and delete them there once done.

## Crates

`agentwm-layout` (layout engine), `agentwm-anim` (springs, clock passed in), `agentwm-config` (config, hot reload), `agentwm-ipc` (`agentwm msg`), `agentwm-agent` (pure agent parts), `agentwm-mcp` (stdio MCP server and AT-SPI, so a frozen app never blocks the compositor), `agentwm-gfx` (glass shader, design numbers, colours), `agentwm-text` (fonts, shaping), `agentwm-ui` (component library), `agentwm-protocols` (glass protocol), `agentwm-shell` (shell and gallery), `agentwm-compositor` (the `agentwm` binary).
