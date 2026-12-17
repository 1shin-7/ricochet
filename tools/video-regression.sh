#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
JAR=$(mktemp -t ricochet-video-XXXXXX.jar)
trap 'rm -f "$JAR"' EXIT
kotlinc core/src/main/kotlin/dev/ricochet/core/*.kt tools/VideoRegression.kt -include-runtime -d "$JAR"
java -Djava.awt.headless=true -jar "$JAR" "${1:-tools/video-fixtures}"
