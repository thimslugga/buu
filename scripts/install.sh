#!/bin/sh
# shellcheck shell=sh
set -eu

# buu installer
#
#   From a checkout (builds with cargo):  scripts/install.sh
#   From a release (no Rust needed):      curl -fsSL https://raw.githubusercontent.com/thimslugga/buu/main/scripts/install.sh | sh
#
# Options:
#   --source        build with cargo from this checkout (the default inside one)
#   --release       download a prebuilt binary from GitHub releases (the default elsewhere)
#   --version TAG   install this release tag instead of the latest (release mode)
#   --dir DIR       install into DIR (same as INSTALL_DIR=DIR)
#   -h, --help      show this help
#
# Environment:
#   INSTALL_DIR        where to put the binary (default: /usr/local/bin if writable,
#                      otherwise ~/.local/bin)
#   BUU_VERSION        release tag to install (default: the latest release)
#   BUU_REPO           GitHub repository to download from (default: thimslugga/buu)
#   BUU_API_URL        GitHub API endpoint, for mirrors and tests
#   BUU_DOWNLOAD_URL   GitHub download endpoint, for mirrors and tests
#   NO_COLOR           turn off colors
#
# A release must hold one binary per platform, named buu-<linux|macos>-<amd64|arm64>,
# and a SHA256SUMS file. The installer refuses a download that does not match it.

REPO="${BUU_REPO:-thimslugga/buu}"
BINARY="buu"
API_URL="${BUU_API_URL:-https://api.github.com}"
DOWNLOAD_URL="${BUU_DOWNLOAD_URL:-https://github.com}"
INSTALL_DIR="${INSTALL_DIR:-}"
VERSION="${BUU_VERSION:-}"
MODE=""
WORKDIR=""

# Colors (if the terminal supports them)
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
  ESC=$(printf '\033')
  PURPLE="${ESC}[38;2;225;53;255m"
  CYAN="${ESC}[38;2;128;255;234m"
  GREEN="${ESC}[38;2;80;250;123m"
  RED="${ESC}[38;2;255;99;99m"
  YELLOW="${ESC}[38;2;241;250;140m"
  RESET="${ESC}[0m"
else
  PURPLE=''
  CYAN=''
  GREEN=''
  RED=''
  YELLOW=''
  RESET=''
fi

info() { printf '%s::%s %s\n' "${CYAN}" "${RESET}" "$1"; }

ok() { printf '%s::%s %s\n' "${GREEN}" "${RESET}" "$1"; }

warn() { printf '%s::%s %s\n' "${YELLOW}" "${RESET}" "$1"; }

error() {
  printf '%s::%s %s\n' "${RED}" "${RESET}" "$1" >&2
  exit 1
}

cleanup() {
  if [ -n "${WORKDIR}" ]; then
    rm -rf "${WORKDIR}"
  fi
}

usage() {
  cat <<EOF
Usage: install.sh [options]

Installs ${BINARY}. Inside a ${BINARY} checkout it builds with cargo. Anywhere else it
downloads a prebuilt release binary.

Options:
  --source        build with cargo from this checkout (the default inside one)
  --release       download a prebuilt binary from GitHub releases (the default elsewhere)
  --version TAG   install this release tag instead of the latest (release mode)
  --dir DIR       install into DIR (same as INSTALL_DIR=DIR)
  -h, --help      show this help

Environment:
  INSTALL_DIR        where to put the binary (default: /usr/local/bin if writable,
                     otherwise ~/.local/bin)
  BUU_VERSION        release tag to install (default: the latest release)
  BUU_REPO           GitHub repository to download from (default: ${REPO})
  BUU_API_URL        GitHub API endpoint, for mirrors and tests
  BUU_DOWNLOAD_URL   GitHub download endpoint, for mirrors and tests
  NO_COLOR           turn off colors
EOF
}

# Read the options.
parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
    --source) MODE="source" ;;
    --release) MODE="release" ;;
    --version)
      [ $# -ge 2 ] || error "--version needs a release tag"
      VERSION="$2"
      shift
      ;;
    --dir)
      [ $# -ge 2 ] || error "--dir needs a directory"
      INSTALL_DIR="$2"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) error "Unknown option: $1 (try --help)" ;;
    esac
    shift
  done
}

# Find the buu checkout this script belongs to, if any: the parent of scripts/, then
# the current directory.
find_checkout() {
  CHECKOUT=""
  candidate=""
  case "$0" in
  */install.sh) candidate=$(cd "$(dirname "$0")/.." 2>/dev/null && pwd) || candidate="" ;;
  *) ;;
  esac
  for dir in "${candidate}" "$(pwd)"; do
    if [ -n "${dir}" ] && [ -f "${dir}/Cargo.toml" ] && grep -q '^name = "buu-cli"$' "${dir}/crates/buu-cli/Cargo.toml" 2>/dev/null; then
      CHECKOUT="${dir}"
      return
    fi
  done
}

# Pick source or release.
choose_mode() {
  find_checkout
  if [ -z "${MODE}" ]; then
    if [ -n "${CHECKOUT}" ]; then
      MODE="source"
    else
      MODE="release"
    fi
  fi
  if [ "${MODE}" = "source" ] && [ -z "${CHECKOUT}" ]; then
    error "--source needs a buu checkout. Run scripts/install.sh from one, or use --release."
  fi
}

# Detect platform (release mode)
detect_platform() {
  OS=$(uname -s)
  ARCH=$(uname -m)

  case "${OS}" in
  Linux | linux) PLATFORM="linux" ;;
  Darwin | darwin) PLATFORM="macos" ;;
  *) error "Unsupported OS: ${OS} (build from a checkout with scripts/install.sh --source)" ;;
  esac

  case "${ARCH}" in
  x86_64 | amd64) ARCH_SUFFIX="amd64" ;;
  aarch64 | arm64) ARCH_SUFFIX="arm64" ;;
  *) error "Unsupported architecture: ${ARCH}" ;;
  esac

  # macOS releases are Apple silicon only
  if [ "${PLATFORM}" = "macos" ] && [ "${ARCH_SUFFIX}" = "amd64" ]; then
    error "macOS x86_64 builds are not available. Build from a checkout with scripts/install.sh --source."
  fi

  ASSET="${BINARY}-${PLATFORM}-${ARCH_SUFFIX}"
}

# Get latest version (release mode)
get_latest_version() {
  if [ -n "${VERSION}" ]; then
    return
  fi
  curl -fsSL -o "${WORKDIR}/latest.json" "${API_URL}/repos/${REPO}/releases/latest" ||
    error "Failed to fetch the latest release from ${API_URL}/repos/${REPO}"
  VERSION=$(sed -n '/"tag_name"/{s/.*"tag_name": *"\([^"]*\)".*/\1/p;q;}' "${WORKDIR}/latest.json")
  if [ -z "${VERSION}" ]; then
    error "Failed to read the latest version from GitHub"
  fi
}

# Choose install directory
choose_install_dir() {
  if [ -n "${INSTALL_DIR}" ]; then
    # User specified
    mkdir -p "${INSTALL_DIR}" 2>/dev/null || true
  elif [ -w /usr/local/bin ]; then
    INSTALL_DIR="/usr/local/bin"
  else
    INSTALL_DIR="${HOME}/.local/bin"
    mkdir -p "${INSTALL_DIR}"
  fi
  if [ ! -w "${INSTALL_DIR}" ]; then
    error "${INSTALL_DIR} is not writable. Choose another directory with --dir, or run as a user that can write to it."
  fi
}

# Check that the SHA256SUMS file lists the asset and the download matches it.
check_checksum() {
  if command -v sha256sum >/dev/null 2>&1; then
    sum_command="sha256sum -c"
  elif command -v shasum >/dev/null 2>&1; then
    sum_command="shasum -a 256 -c"
  else
    error "Neither sha256sum nor shasum is available, so the download cannot be verified"
  fi
  grep " ${ASSET}\$" "${WORKDIR}/SHA256SUMS" >"${WORKDIR}/asset.sha256" ||
    error "SHA256SUMS has no entry for ${ASSET}"
  # The word splitting is intended: sum_command is a command plus its options.
  # shellcheck disable=SC2086
  (cd "${WORKDIR}" && ${sum_command} asset.sha256 >/dev/null 2>&1) ||
    error "Checksum mismatch for ${ASSET}. The download was not installed."
}

# Download a release binary and verify it (release mode)
fetch_release() {
  base="${DOWNLOAD_URL}/${REPO}/releases/download/${VERSION}"
  info "Downloading ${ASSET} ${VERSION}..."
  curl -fsSL -o "${WORKDIR}/${ASSET}" "${base}/${ASSET}" ||
    error "Download failed. Check ${DOWNLOAD_URL}/${REPO}/releases for available assets."
  curl -fsSL -o "${WORKDIR}/SHA256SUMS" "${base}/SHA256SUMS" ||
    error "Could not download SHA256SUMS, so the binary cannot be verified."
  check_checksum
  ok "Checksum verified"
  BUILT="${WORKDIR}/${ASSET}"
}

# Build from the checkout with cargo (source mode)
build_from_source() {
  command -v cargo >/dev/null 2>&1 ||
    error "cargo not found. Install Rust from https://rustup.rs, or use --release."

  # Cargo.toml names the oldest Rust that builds buu.
  wanted=$(sed -n 's/^rust-version = "\([0-9]*\.[0-9]*\).*/\1/p' "${CHECKOUT}/Cargo.toml")
  rustc_output=$(rustc --version)
  have=${rustc_output#rustc }
  have=${have%% *}
  have_major=${have%%.*}
  have_minor=${have#*.}
  have_minor=${have_minor%%.*}
  if [ -n "${wanted}" ]; then
    want_major=${wanted%%.*}
    want_minor=${wanted#*.}
    if [ "${have_major}" -lt "${want_major}" ] || { [ "${have_major}" -eq "${want_major}" ] && [ "${have_minor}" -lt "${want_minor}" ]; }; then
      error "Rust ${wanted} or newer is required, found ${have}. Run: rustup update"
    fi
  fi

  info "Building ${BINARY} from ${CHECKOUT} (this takes a few minutes the first time)..."
  cargo install --path "${CHECKOUT}/crates/buu-cli" --locked --root "${WORKDIR}/root" \
    --target-dir "${CARGO_TARGET_DIR:-${CHECKOUT}/target}" >"${WORKDIR}/cargo.log" 2>&1 ||
    {
      tail -n 20 "${WORKDIR}/cargo.log" >&2
      error "The build failed. The last lines of cargo's output are above."
    }
  BUILT="${WORKDIR}/root/bin/${BINARY}"
}

# Install the binary. Copy beside the target, then rename, so that replacing a
# running buu works.
install_binary() {
  info "Installing to ${INSTALL_DIR}/${BINARY}..."
  cp "${BUILT}" "${INSTALL_DIR}/.${BINARY}.new"
  chmod 755 "${INSTALL_DIR}/.${BINARY}.new"
  mv -f "${INSTALL_DIR}/.${BINARY}.new" "${INSTALL_DIR}/${BINARY}"
}

# Verify installation
verify() {
  installed="${INSTALL_DIR}/${BINARY}"
  if ! INSTALLED_VERSION=$("${installed}" --version 2>/dev/null); then
    error "Installed ${installed} but it does not run. Is it built for this platform?"
  fi
  ok "Installed ${INSTALLED_VERSION}"

  found=$(command -v "${BINARY}" 2>/dev/null || true)
  if [ -z "${found}" ]; then
    warn "Installed to ${installed} but it's not in your PATH"
    warn "Add this to your shell profile:"
    # The $PATH is literal on purpose: the user pastes this line into a shell profile.
    # shellcheck disable=SC2016
    printf '  export PATH="%s:$PATH"\n' "${INSTALL_DIR}"
  elif [ "${found}" != "${installed}" ]; then
    warn "Another ${BINARY} comes first in your PATH: ${found}"
  fi

  if ! command -v bwrap >/dev/null 2>&1; then
    info "bubblewrap (bwrap) is not installed. ${BINARY} --sandbox needs it."
  fi
}

# Main
main() {
  parse_args "$@"
  printf '\n%s buu installer%s\n\n' "${PURPLE}" "${RESET}"

  WORKDIR=$(mktemp -d)
  trap cleanup EXIT INT TERM

  choose_mode
  if [ "${MODE}" = "release" ]; then
    command -v curl >/dev/null 2>&1 || error "curl is required"
    detect_platform
    get_latest_version
  fi
  choose_install_dir
  if [ "${MODE}" = "release" ]; then
    fetch_release
  else
    build_from_source
  fi
  install_binary
  verify

  printf '\n%s Get started:%s\n' "${CYAN}" "${RESET}"
  printf '  export ANTHROPIC_API_KEY=...         # or use AWS credentials for Bedrock\n'
  printf '  buu                                  # interactive UI\n'
  printf '  buu -p "summarise this repo" --yolo  # print the answer and exit\n'
  printf '  buu --help                           # every option\n\n'
}

main "$@"
