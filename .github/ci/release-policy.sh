#!/usr/bin/env bash
# Copyright 2026 Ryan Duguid
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
umask 077

# The pinned upstream helper verifies the 0.7.0 archive and native executable.
digest=e801c6ed8a899fa9d51360a70bb8d073ea429277a080c9bfbb1292b88667eaef
cache_dir=${RUNNER_TEMP:-${XDG_CACHE_HOME:-${HOME:?}/.cache}}/release-policy-bootstrap
mkdir -p -- "$cache_dir"
cached=$cache_dir/$digest.sh
staged=$(mktemp "$cache_dir/gates.XXXXXXXX")
trap 'rm -f -- "$staged"' EXIT

verified() {
  local sum
  if command -v sha256sum >/dev/null 2>&1; then
    sum=$(sha256sum < "$staged") || return 1
  else
    sum=$(shasum -a 256 < "$staged") || return 1
  fi
  [[ ${sum%% *} == "$digest" ]]
}

downloaded=false
if ! { [[ -f $cached ]] && cp -- "$cached" "$staged" && verified; }; then
  curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location --retry 3 \
    --output "$staged" https://raw.githubusercontent.com/ryanduguid/release-policy/c9ee03f52ee2d03359152a12369b7660d1c32fd6/scripts/gates.sh
  verified || { echo 'release-policy bootstrap checksum mismatch' >&2; exit 1; }
  downloaded=true
fi
unset RELEASE_POLICY_BIN
# shellcheck source=/dev/null
source "$staged"
if [[ $downloaded == true ]]; then
  mv -f -- "$staged" "$cached"
fi
binary=$(release_policy_bin)
if command -v cygpath >/dev/null 2>&1; then
  cygpath -am "$binary"
else
  printf '%s\n' "$binary"
fi
