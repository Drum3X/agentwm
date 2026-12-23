# shellcheck shell=bash
# What a set of changed files means for the checks. Sourced by scripts/check and scripts/install.

# Files that differ from commit $1, uncommitted and untracked ones included. A moved file counts
# at both its places.
changed_files() {
  git diff --name-only --no-renames "$1" &&
    git ls-files --others --exclude-standard
}

# Whether every path on stdin is documentation. (docs/ic-ice.toml is not: a test reads it.)
only_docs() {
  local path
  while IFS= read -r path; do
    case "$path" in
      "" | *.md | LICENSE) ;;
      *) return 1 ;;
    esac
  done
}

# The slow test modules the changed paths on stdin need: `a|b`, `-` for none, or `all`. A path
# not in the table needs all of them, as shared code (glass, shaders, theme, render) does.
slow_modules() {
  local path module found=
  while IFS= read -r path; do
    case "$path" in
      "" | *.md | LICENSE | docs/ic-ice.toml) ;;
      scripts/* | .github/* | tests/agent-tasks/*) ;;
      crates/agentwm-compositor/src/island.rs | crates/agentwm-compositor/src/island/*) found+="island|secondary|share|" ;;
      crates/agentwm-compositor/src/switcher.rs) found+="alt_tab|" ;;
      crates/agentwm-compositor/tests/headless/*support.rs) echo all; return ;;
      crates/agentwm-compositor/tests/headless/main.rs) echo all; return ;;
      crates/agentwm-compositor/tests/headless/*.rs)
        module=${path##*/}
        found+="${module%.rs}|"
        ;;
      crates/agentwm-layout/src/switcher.rs) found+="alt_tab|" ;;
      crates/agentwm-layout/* | crates/agentwm-mcp/*) ;;
      crates/agentwm-shell/src/*) found+="glass|island|secondary|share|theme|" ;;
      crates/agentwm-ui/src/widgets/island*) found+="island|secondary|share|" ;;
      # Shown only in the gallery, by pages no slow test opens.
      crates/agentwm-ui/src/widgets/action_button.rs) ;;
      crates/agentwm-ui/src/widgets/counter.rs) ;;
      crates/agentwm-ui/src/widgets/date_reel.rs) ;;
      crates/agentwm-ui/src/widgets/slide_to_confirm.rs) ;;
      crates/agentwm-ui/src/widgets/sweep.rs) ;;
      crates/agentwm-ui/src/tests/* | crates/agentwm-ui/src/tests.rs) ;;
      *) echo all; return ;;
    esac
  done
  found=${found%|}
  echo "${found:--}"
}
