# Security policy

## Supported versions

Only the latest release gets security fixes.

## Report a vulnerability

Report it privately. Do not open a public issue.

1. Open [Report a vulnerability](https://github.com/thimslugga/buu/security/advisories/new)
   on the Security tab of this repository.
2. Describe the problem, the buu version, and the steps that trigger it.

You get a reply within a week. A fix goes out in a new release, and the advisory credits you
unless you ask not to be named.

## What counts

buu runs commands and edits files for a model, so these are in scope:

- A way past the approval prompt, `protect` paths or the shell sandbox.
- A leak of an API key or other secret in a log, a session file, or the UI.
- A flaw in `scripts/install.sh` or in the release checksums.

The `protect` check on `shell` is best-effort, and the sandbox leaves the network open
unless `sandbox_offline` is on. [docs/SECURITY.md](../docs/SECURITY.md) documents both. Those documented
limits are not vulnerabilities on their own.
