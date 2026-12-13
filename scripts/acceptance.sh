#!/usr/bin/env bash
set -euo pipefail

# Usage: scripts/acceptance.sh [buu-binary]
#
# Live acceptance check: buu fixes a seeded failing test, then resumes the session.
# Needs a provider key in the environment (ANTHROPIC_API_KEY, or AWS credentials
# with BUU_HARNESS_MODEL=bedrock/...). Makes real API calls.

buu_bin=$(realpath "${1:-target/debug/buu}")
_work=$(mktemp -d)
trap 'rm -rf "${_work}"' EXIT

# run_cmd <message> <command...>: run the command quietly; print PASS or fail the script.
run_cmd() {
  local msg=$1
  shift
  if "$@" >/dev/null 2>&1; then
    echo "PASS: ${msg}"
  else
    echo "FAIL: ${msg}" >&2
    exit 1
  fi
}
cd "${_work}"

cargo new --lib seeded --quiet
cd seeded
cat >src/lib.rs <<'RS'
pub fn add(a: i32, b: i32) -> i32 {
    a - b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds() {
        assert_eq!(add(2, 3), 5);
    }
}
RS

# Seed the test failure
if cargo test --quiet >/dev/null 2>&1; then
  echo "FAIL: seeded test should fail before the fix" >&2
  exit 1
fi

# Fix the test failure and verify it passes
echo "== Step #1: Fix the seeded failing test"
"${buu_bin}" -p --yolo "The test in src/lib.rs fails. Fix the bug in the code, not the test, and run cargo test to confirm." >/dev/null
run_cmd "tests green after fix" cargo test --quiet

# Verify the session was saved and can be continued
echo "== Step #2: Session was saved and can be continued"
sessions=$("${buu_bin}" --list-sessions)
run_cmd "session listed" test -n "${sessions}"
answer=$("${buu_bin}" -c -p --yolo "In one word: which function did you just fix?")
run_cmd "continued session remembers the fix (got: ${answer})" grep -qi add <<<"${answer}"

# Verify JSON mode ends with a done event
echo "== Step #3: JSON mode ends with a done event"
last=$("${buu_bin}" --json -p --yolo "Reply with the word ok." | tail -1)
run_cmd "json ends with done" grep -q '"type":"done"' <<<"${last}"

echo "ALL STEPS PASSED"
