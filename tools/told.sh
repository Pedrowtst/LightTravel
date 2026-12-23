#!/usr/bin/env bash
# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
# Runs a command on GitHub's machine. When it fails, the end of what it said becomes a note on the run, which anybody can
# read without signing in:
#   curl -s https://api.github.com/repos/Pedrowtst/lightsuit/commits/COMMIT/check-runs          its jobs, with their ids
#   curl -s https://api.github.com/repos/Pedrowtst/lightsuit/check-runs/ID/annotations          the notes of one job
set -o pipefail
title="$1"
shift
"$@" 2>&1 | tee said.txt && exit 0
text=$(grep -vE '^ *(Compiling|Downloading|Downloaded|Running|Doc-tests|Finished) |[.]{3} ok$|^running [0-9]+ tests?$|^$|^test result: ok' said.txt | tail -c 12000)
text="${text//'%'/'%25'}"
text="${text//$'\r'/}"
echo "::error title=$title::${text//$'\n'/'%0A'}"
exit 1
