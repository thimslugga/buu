#!/usr/bin/env bash
# Live acceptance check: buu fixes a seeded failing test, then resumes the session.
# Needs a provider key in the environment (ANTHROPIC_API_KEY, or AWS credentials
# with BUU_MODEL=bedrock/...). Makes real API calls. Usage: scripts/acceptance.sh [buu-binary]
set -euo pipefail

buu=$(realpath "${1:-target/debug/buu}")
work=$(mktemp -d)
trap 'rm -rf "${work}"' EXIT

# pass <message> <command...>: run the command quietly; print PASS or fail the script.
pass() {
  local msg=$1
  shift
  if "$@" >/dev/null 2>&1; then
    echo "PASS: ${msg}"
  else
    echo "FAIL: ${msg}" >&2
    exit 1
  fi
}
cd "${work}"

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

if cargo test --quiet >/dev/null 2>&1; then
  echo "FAIL: seeded test should fail before the fix" >&2
  exit 1
fi

echo "== 1. fix the seeded failing test"
"${buu}" -p --yolo "The test in src/lib.rs fails. Fix the bug in the code, not the test, and run cargo test to confirm." >/dev/null
pass "tests green after fix" cargo test --quiet

echo "== 2. session was saved and can be continued"
sessions=$("${buu}" --list-sessions)
pass "session listed" test -n "${sessions}"
answer=$("${buu}" -c -p --yolo "In one word: which function did you just fix?")
pass "continued session remembers the fix (got: ${answer})" grep -qi add <<<"${answer}"

echo "== 3. JSON mode ends with a done event"
last=$("${buu}" --json -p --yolo "Reply with the word ok." | tail -1)
pass "json ends with done" grep -q '"type":"done"' <<<"${last}"

echo "ALL PASSED"
