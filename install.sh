#!/bin/sh
# Puts em, all that Emulsion is, into ~/.local/bin (Linux and macOS):
#
#   curl -fsSL https://raw.githubusercontent.com/derekblair/emulsion/main/install.sh | sh
#
# One file, nothing else is changed. EM_DIR=... puts it into another folder,
# EM_VERSION=v0.1.0 takes that release and not the newest.
set -eu

repo=https://github.com/derekblair/emulsion
dir=${EM_DIR:-$HOME/.local/bin}
stop() { echo "$*" >&2; exit 1; }

system=$(uname -s) chip=$(uname -m)
# A shell under Rosetta says that it is on an Intel processor.
[ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" != 1 ] || chip=arm64
case $system-$chip in
  Linux-x86_64 | Linux-amd64) file=em-linux-x86_64 ;;
  Linux-aarch64 | Linux-arm64) file=em-linux-arm64 ;;
  Darwin-arm64) file=em-macos-arm64 ;;
  Darwin-x86_64) file=em-macos-x86_64 ;;
  *) stop "There is no ready-built em for $system on $chip. It can be built there with Rust: git clone $repo && cd emulsion && cargo build --release" ;;
esac
if [ -n "${EM_VERSION:-}" ]; then from=$repo/releases/download/$EM_VERSION; else from=$repo/releases/latest/download; fi

if command -v curl >/dev/null; then
  get() { curl -fsSL "$1" -o "$2"; }
elif command -v wget >/dev/null; then
  get() { wget -qO "$2" "$1"; }
else
  stop "curl or wget is needed to fetch em"
fi
if command -v sha256sum >/dev/null; then sum='sha256sum'; else sum='shasum -a 256'; fi

mkdir -p "$dir"
new=$(mktemp -d "$dir/.em.XXXXXX")
trap 'rm -rf "$new"' EXIT
get "$from/$file" "$new/em" || stop "could not fetch $from/$file"
get "$from/$file.sha256" "$new/sum" || stop "could not fetch $from/$file.sha256"
[ "$($sum "$new/em" | cut -d' ' -f1)" = "$(cut -d' ' -f1 "$new/sum")" ] || stop "$file did not arrive whole: its checksum is another one"
chmod +x "$new/em"
said=$("$new/em" --version) || stop "$file does not run here"
mv -f "$new/em" "$dir/em"

echo "$said, in $dir/em"
case :$PATH: in
  *:"$dir":*) ;;
  *) echo "$dir is not on the PATH yet: export PATH=\"$dir:\$PATH\"" ;;
esac
command -v ffmpeg >/dev/null || echo "Films need ffmpeg, which is not here yet. Pictures do without."
echo "The language on one page: em card"
