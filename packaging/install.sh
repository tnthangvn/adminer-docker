#!/bin/sh
set -eu

NAME=adminer-instrument
RELEASES="${ADMINER_INSTRUMENT_RELEASES:-https://github.com/tnthangvn/adminer-docker/releases}"

usage() {
  cat <<EOF
Install, upgrade or remove Adminer Instrument on Linux x64, Linux arm64 and macOS arm64.

Usage: install.sh [--version VERSION]
       install.sh --uninstall [--purge]

  --version VERSION  install this version instead of the latest one
  --uninstall        remove the app and keep the saved profiles
  --purge            with --uninstall: also delete the saved profiles and their key
  --help             show this text
EOF
}

say() { printf '%s\n' "$*"; }
fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}
has() { command -v "$1" > /dev/null 2>&1; }

release_file() {
  system="$(uname -s)" machine="$(uname -m)"
  if [ "$system" = Darwin ] && [ "$(sysctl -n hw.optional.arm64 2> /dev/null || true)" = 1 ]; then
    machine=arm64
  fi
  case "$system $machine" in
    "Linux x86_64" | "Linux amd64") say "$NAME-linux-x86_64" ;;
    "Linux aarch64" | "Linux arm64") say "$NAME-linux-aarch64" ;;
    "Darwin arm64") say "$NAME-macos-aarch64" ;;
    *) fail "there is no build for $system $machine, only for Linux x64, Linux arm64, macOS arm64 and Windows x64" ;;
  esac
}

download() {
  if has curl; then
    curl --fail --silent --show-error --location --output "$2" "$1"
  elif has wget; then
    wget -q -O "$2" "$1"
  else
    fail "curl or wget is needed to download the app"
  fi || fail "could not download $1"
}

sha256() {
  if has sha256sum; then
    sha256sum "$1"
  elif has shasum; then
    shasum -a 256 "$1"
  else
    fail "sha256sum or shasum is needed to check the download"
  fi | cut -d ' ' -f 1
}

install_app() {
  file="$(release_file)"
  if [ -n "$version" ]; then
    from="$RELEASES/download/v$version"
  else
    from="$RELEASES/latest/download"
  fi

  mkdir -p "$bin_dir"
  work="$(mktemp -d "$bin_dir/.$NAME.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM

  say "Downloading $from/$file"
  download "$from/SHA256SUMS.txt" "$work/sums"
  download "$from/$file" "$work/app"
  expected="$(awk -v file="$file" '$2 == file || $2 == "*" file { print $1; exit }' "$work/sums")"
  [ -n "$expected" ] || fail "SHA256SUMS.txt does not list $file, nothing was installed"
  [ "$(sha256 "$work/app")" = "$expected" ] || fail "the checksum of the download is wrong, nothing was installed"

  chmod 755 "$work/app"
  installed="$("$work/app" --version)" || fail "the downloaded app does not run here, nothing was installed"
  mv -f "$work/app" "$app"

  say "Installed $installed in $app"
  say "If the app is running, stop it and start it again to use this version."
  case ":$PATH:" in
    *":$bin_dir:"*) say "Start it with: $NAME" ;;
    *)
      say "$bin_dir is not in your PATH. Start the app with its full path, or add this line to the startup file of your shell:"
      say "  export PATH=\"\$HOME/.local/bin:\$PATH\""
      ;;
  esac
}

config_dir() {
  if [ -n "${ADMINER_INSTRUMENT_HOME:-}" ]; then
    say "$ADMINER_INSTRUMENT_HOME"
  elif [ "$(uname -s)" = Darwin ]; then
    say "$HOME/Library/Application Support/$NAME"
  else
    case "${XDG_CONFIG_HOME:-}" in
      /*) say "$XDG_CONFIG_HOME/$NAME" ;;
      *) say "$HOME/.config/$NAME" ;;
    esac
  fi
}

uninstall_app() {
  if [ -e "$app" ]; then
    rm -f "$app"
    say "Removed $app"
    say "If the app is still running, stop it with Ctrl+C."
  else
    say "$app is not installed."
  fi

  dir="$(config_dir)"
  [ -d "$dir" ] || return 0
  if [ -z "$purge" ]; then
    say "Your saved profiles are still in $dir"
    return 0
  fi

  (: < /dev/tty) 2> /dev/null || fail "--purge has to ask first, so run it in a terminal. The profiles in $dir were kept"
  printf 'Delete the saved profiles and their key in %s? This cannot be undone. [y/N] ' "$dir" > /dev/tty
  read -r answer < /dev/tty || answer=
  case "$answer" in
    y | Y | yes | Yes | YES) ;;
    *)
      say "The profiles in $dir were kept."
      return 0
      ;;
  esac
  rm -f "$dir/master.key" "$dir/master.key.tmp" "$dir/store.lock" "$dir/profiles.enc" "$dir/profiles.enc."*
  if rmdir "$dir" 2> /dev/null; then
    say "Deleted $dir"
  else
    say "Deleted the profiles and the key. Other files are left in $dir"
  fi
}

main() {
  version='' uninstall='' purge=''
  while [ $# -gt 0 ]; do
    case "$1" in
      --version)
        [ $# -ge 2 ] || fail "--version needs a version, for example 1.0.0"
        version="${2#v}"
        shift
        ;;
      --uninstall) uninstall=1 ;;
      --purge) purge=1 ;;
      --help)
        usage
        exit 0
        ;;
      *)
        usage >&2
        fail "unknown option: $1"
        ;;
    esac
    shift
  done
  case "$version" in
    *[!0-9A-Za-z.-]*) fail "$version is not a version" ;;
  esac
  [ -z "$purge" ] || [ -n "$uninstall" ] || fail "--purge only works together with --uninstall"
  [ -z "$version" ] || [ -z "$uninstall" ] || fail "--version does not work together with --uninstall"

  bin_dir="${HOME:?}/.local/bin"
  app="$bin_dir/$NAME"
  if [ -n "$uninstall" ]; then uninstall_app; else install_app; fi
}

main "$@"
