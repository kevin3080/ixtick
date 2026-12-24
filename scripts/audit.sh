#!/usr/bin/env bash
# Fails when a Python package of the scripts has a known vulnerability.
set -euo pipefail

ignored=(
  # Pillow: integer division in ImageMath can crash. Arelle imports Pillow only to open
  # images and never uses ImageMath. The audit fails again once a fix is released.
  GHSA-rr9w-vmjp-9cg9
)

uv audit --preview-features audit-command --project "$(dirname "$0")" --locked \
  "${ignored[@]/#/--ignore-until-fixed=}"
