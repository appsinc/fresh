#!/usr/bin/env bash
# Production smoke check (0049-invite-ready): confirms deployed endpoints
# answer cleanly before sending invites. Non-destructive and credential-free;
# authenticated end-to-end flows run in `just test-live` against local stack.
set -euo pipefail

AUTH_URL="${FRESH_AUTH_URL:-https://auth.freshdesign.ai}"
API_URL="${FRESH_API_URL:-https://api.freshdesign.ai}"
SITE_URL="${FRESH_SITE_URL:-https://freshdesign.ai}"
VIEW_URL="${FRESH_VIEW_URL:-https://view.freshdesign.ai}"

check_code() {
  local label="$1"
  local url="$2"
  local expected="$3"
  local code
  code="$(curl -sS -m 10 -o /dev/null -w "%{http_code}" "$url")"
  if [[ "$code" != "$expected" ]]; then
    echo "FAIL  $label ($url): expected $expected, got $code" >&2
    exit 1
  fi
  echo "OK    $label ($url): $code"
}

check_code "auth health" "${AUTH_URL}/health" "200"
check_code "api health" "${API_URL}/health" "200"
check_code "api protected resource metadata" "${API_URL}/.well-known/oauth-protected-resource" "200"
check_code "api rejects unauth /files" "${API_URL}/files" "401"
check_code "apex redirects to sign-in" "${SITE_URL}/" "302"
check_code "view missing share returns 404" "${VIEW_URL}/f/smoke-check/0000000000000000000000" "404"

echo "smoke-prod=PASS"
