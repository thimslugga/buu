#!/usr/bin/env bash
set -euo pipefail

# Runs Vale for the prek hooks. The styles are downloaded and not committed, so a fresh
# clone has none, and a pull that adds a package to .vale.ini leaves one missing.
# Install the styles first when any pinned package has no directory in
# .github/styles (this needs the network).
#
# --no-global keeps the run to the project's own styles: it ignores the per-user
# styles directory and ~/.config/vale/.vale.ini, which Vale otherwise searches
# first. The result then does not depend on what is installed on this machine.
#
#   vale-hook.sh docs FILE...    lint Markdown files (pre-commit)
#   vale-hook.sh commit MSGFILE  lint a commit message (commit-msg)

# Each pinned package in .vale.ini is an archive named like its style directory
# (Google.zip unpacks to Google/).
archives=$(grep -o '[A-Za-z0-9_-]*\.zip#sha256' .vale.ini || true)
need_sync=false
while read -r archive; do
  package="${archive%.zip#sha256}"
  if [[ ! -d ".github/styles/${package}" ]]; then
    need_sync=true
  fi
done <<<"${archives}"

if [[ "${need_sync}" == true ]]; then
  vale --no-global sync || exit 2
fi

mode="${1:-}"
shift || true

case "${mode}" in
docs)
  exec vale --no-global "$@"
  ;;
commit)
  msgfile="${1:?usage: vale-hook.sh commit MSGFILE}"
  # Messages that Git writes itself are not ours to judge: merges, reverts, and
  # the fixup!/squash!/amend! prefixes that autosquash reads.
  case "$(sed -n '1p' "${msgfile}")" in
  "Merge "* | "Revert "* | "Reapply "* | "fixup! "* | "squash! "* | "amend! "*) exit 0 ;;
  *) ;;
  esac
  # The text comes in on stdin, so --path names the section that applies.
  exec vale --no-global --config=.vale-commit.ini --path=COMMIT_EDITMSG <"${msgfile}"
  ;;
*)
  echo "usage: vale-hook.sh docs FILE... | commit MSGFILE" >&2
  exit 2
  ;;
esac
