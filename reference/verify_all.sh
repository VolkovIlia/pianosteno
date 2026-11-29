#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
python3 reference/pianosteno.py --test
python3 reference/robust_profile.py
python3 reference/academic_templates.py
python3 reference/verify_artifacts.py
