#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
JAR=$(mktemp -t ricochet-perf-XXXXXX.jar)
trap 'rm -f "$JAR"' EXIT
kotlinc core/src/main/kotlin/dev/ricochet/core/*.kt tools/Performance.kt -include-runtime -d "$JAR"
shopt -s nullglob
java -Djava.awt.headless=true -jar "$JAR" app/src/main/assets/*.jpg tools/fixtures/*.png tools/live-fixtures/*.jpg
