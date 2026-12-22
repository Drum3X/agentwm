# agentwm: agent rules

agentwm is a Rust + Smithay Wayland compositor that belongs to no desktop environment. It is a tiling window manager for its owner's daily use and, at the same time, a desktop that AI agents can use: the compositor has its own MCP server, agents see windows as structured data, work on their own virtual screens with their own seats, and reach the user's windows only with permission. All code is written by AI agents; the owner does not write or review code. They decide, test the result by hand at the end of each stage and approve. Read `docs/ROADMAP.md` (the plan) and `docs/research/` before starting work.

agentwm continues the Rust architecture of kwm (`~/Projects/kwm`, archived at github.com/Drum3X/kwm), which was dropped because it was tied to KDE Plasma. Code taken from kwm keeps working as it did unless the roadmap says otherwise; nothing KDE- or Plasma-specific comes across.

## Working rules

- Work inside the dev shell: `nix develop -c <command>`.
- Before calling anything done, run all of these and make them pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Run `nix build .#default` when dependencies or the flake change (once the package exists).
- Every change needs evidence. Layout logic gets unit and property tests. Compositor behaviour gets an integration test or a nested run, with a screenshot when it is visual. Agent API changes get MCP tests and, once they exist, a run of the agent task tests. "It compiles" is not evidence.
- `agentwm-layout` stays free of Wayland and Smithay types. It works with plain rectangles and is the most heavily tested crate. The same goes for the pure parts of `agentwm-agent` (permission rules, sessions, the action log).
- Agent input must never reach the permission prompt or anything else that grants rights. Any change near input routing or permissions needs a test that shows this still holds.
- Never touch the user's running session: nested tests use their own temporary XDG dirs. Never write to the real `~/.config`.
- When copying or adapting code from kwm or niri, say where it came from (repository and commit) at the top of the file (for a whole crate, in its `lib.rs`).
- Keep comments to what the code cannot say itself.
- All UI follows docs/TASARIM.md; new components and any design choice not covered there are decided with the owner first.
- Docs in `docs/` are written in Turkish, in plain language. Code, identifiers, commit messages and this file are in English.
- Commit and push on your own, without asking, once the checks above pass: one commit per finished, tested piece of work, pushed to `origin main`. Never force-push or rewrite pushed history.
- GitHub CI runs only for finished stages. When a whole stage of `docs/ROADMAP.md` is done and approved, tag that commit `stage-N` and push the tag; that runs CI. Until then the local checks above are the gate.
- After each finished piece, write the manual test steps in the chat reply as well as in `docs/DENEME.md`. Manual steps are only for what needs a human (looking, using it by hand, deciding). Never ask the owner to run tests, builds or commands an agent can run itself; run them and report the result.
- Keep manual steps to the minimum: leave out anything an agent run, a nested run or a task test has already shown, and say what was covered instead. The owner finds most problems in daily use. When the owner says to go on with the next stage, the previous stage counts as approved: tag it then.

## Layout

- `crates/agentwm-layout`: layout engine (from kwm-layout)
- `crates/agentwm-anim`: spring animations, pure, clock passed in (from kwm-anim)
- `crates/agentwm-config`: config file and hot reload (from kwm-config)
- `crates/agentwm-ipc`: `agentwm msg` socket and request types (from kwm-ipc)
- `crates/agentwm-agent`: the pure parts of agent support; so far the action log, later permissions and sessions
- `crates/agentwm-mcp`: the `agentwm mcp` stdio MCP server (rmcp); the AT-SPI bridge goes here too, so a frozen app never blocks the compositor
- `crates/agentwm-compositor`: the `agentwm` binary
