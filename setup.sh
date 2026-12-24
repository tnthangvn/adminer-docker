#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
MUSL_TARGET="$(uname -m)-unknown-linux-musl"

step() { printf '\n== %s\n' "$*"; }
ok() { printf '   ok: %s\n' "$*"; }
warn() { printf '   warning: %s\n' "$*" >&2; }
fail() {
  printf '   error: %s\n' "$*" >&2
  exit 1
}
has() { command -v "$1" > /dev/null 2>&1; }

check_tools() {
  step "System tools"
  local tool
  for tool in git make cc; do
    has "$tool" || fail "$tool is missing, install it and run ./setup.sh again"
  done
  ok "git, make, cc"
}

setup_rust() {
  step "Rust"
  has rustup || fail "rustup is missing, install it from https://rustup.rs and run ./setup.sh again"
  ok "$(rustc --version)"
  if [[ "$(uname -sm)" =~ ^Linux\ (x86_64|aarch64)$ ]]; then
    rustup target add "$MUSL_TARGET"
    ok "target $MUSL_TARGET"
  fi
}

setup_node() {
  step "Node.js"
  local wanted nvm_script="${NVM_DIR:-$HOME/.nvm}/nvm.sh"
  wanted="$(tr -d 'v[:space:]' < .nvmrc)"
  if [[ "$(node -v 2> /dev/null || true)." != "v$wanted."* ]]; then
    [[ -s "$nvm_script" ]] || fail "Node.js $wanted is missing, install it (or nvm) and run ./setup.sh again"
    source "$nvm_script" --no-use
    nvm install "$wanted"
  fi
  ok "Node.js $(node -v)"
  has corepack || fail "corepack is missing, run: npm install --global corepack"
}

install_ui_dependencies() {
  step "UI dependencies"
  (cd ui && corepack pnpm install --frozen-lockfile)
}

generate_api() {
  step "API document and client"
  make api
  ok "docs/api.json"
}

install_git_hook() {
  step "Git pre-commit hook"
  local git_dir hook custom_path
  if ! git_dir="$(git rev-parse --path-format=absolute --git-common-dir 2> /dev/null)"; then
    warn "not a Git repository, skipped"
    return
  fi
  hook="$git_dir/hooks/pre-commit"
  if [[ ! -e "$hook" && ! -L "$hook" ]]; then
    mkdir -p "$git_dir/hooks"
    install -m 755 .githooks/pre-commit "$hook"
    ok "installed"
  elif cmp -s .githooks/pre-commit "$hook"; then
    ok "already installed"
  else
    warn "another pre-commit hook exists and was left unchanged, it can call: make precommit"
  fi
  if custom_path="$(git config --get core.hooksPath)"; then
    warn "core.hooksPath is $custom_path, so Git ignores .git/hooks; run make precommit by hand"
  fi
}

check_tools
setup_rust
setup_node
install_ui_dependencies
generate_api
install_git_hook

printf '\nDone. Start with: make dev\n'
