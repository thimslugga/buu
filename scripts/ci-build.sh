#!/bin/bash

# ci-build.sh - CI/CD build script compatible with both Docker and Podman

# Detect the available runtime
if command -v podman &>/dev/null; then
  RUNTIME="podman"
  # For Compose, use podman-compose
  COMPOSE_CMD=(podman-compose)
elif command -v docker &>/dev/null; then
  RUNTIME="docker"
  COMPOSE_CMD=(docker compose)
else
  echo "No container runtime found" >&2
  exit 1
fi

echo "Using runtime: ${RUNTIME}"

# Build the application
"${RUNTIME}" build -t "myapp:${CI_COMMIT_SHA:?set CI_COMMIT_SHA to the commit to build}" .

# Run tests using compose
"${COMPOSE_CMD[@]}" -f docker-compose.test.yml up --abort-on-container-exit
TEST_EXIT=$?

# Clean up
"${COMPOSE_CMD[@]}" -f docker-compose.test.yml down -v

exit "${TEST_EXIT}"
