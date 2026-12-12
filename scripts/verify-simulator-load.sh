#!/usr/bin/env bash
# Verify .logic files load with the simulator's own classes.
#
# Deserializing a LogicDiagram normally triggers SWT Image creation in
# static initializers (LogicSubpart.createImage), which fails headlessly
# on modern JDKs. This script shadow-stubs that one helper to return null
# (the stub class is placed first on the classpath) so the real simulator
# model classes can deserialize the file and we can read back its
# top-level identity labels. The stub is built from the
# LogicSubpart.java.svn-base source shipped inside the simulator jar,
# with three mechanical fixes: createImage -> null, and the two
# Wire.getValue()/setValue() signature mismatches against the shipped
# classes. If the jar's embedded source changes, the script fails loudly
# instead of silently testing the wrong thing.
#
# Usage:
#   scripts/verify-simulator-load.sh [--jar PATH] file1.logic [file2.logic ...]
#
# Requires: unzip, python3, javac/java (JDK 8-21 tested; 21 verified).
# The simulator jar defaults to simulator/coldvl64Linux.jar (untracked,
# not redistributed by this repo).

set -euo pipefail

JAR=""
FILES=()
while [ $# -gt 0 ]; do
    case "$1" in
        --jar) JAR="$2"; shift 2 ;;
        *) FILES+=("$1"); shift ;;
    esac
done
JAR="${JAR:-simulator/coldvl64Linux.jar}"

if [ "${#FILES[@]}" -eq 0 ]; then
    echo "usage: $0 [--jar PATH] file1.logic [file2.logic ...]" >&2
    exit 2
fi
[ -f "$JAR" ] || { echo "simulator jar not found: $JAR" >&2; exit 2; }

JAVA_BIN="${JAVA_HOME:+$JAVA_HOME/bin/}java"
JAVAC_BIN="${JAVA_HOME:+$JAVA_HOME/bin/}javac"
command -v "${JAVAC_BIN}" >/dev/null || JAVAC_BIN=javac
command -v "${JAVA_BIN}" >/dev/null || JAVA_BIN=java

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/extract" "$WORK/stub-src" "$WORK/stub-classes" "$WORK/check-classes"

unzip -q -o "$JAR" -d "$WORK/extract"
SWT_JAR="$(find "$WORK/extract" -maxdepth 1 -name 'org.eclipse.swt*.jar' | head -1)"
[ -n "$SWT_JAR" ] || { echo "SWT jar not found inside $JAR" >&2; exit 1; }

STUB="$WORK/stub-src/org/eclipse/gef/examples/logicdesigner/model/LogicSubpart.java"
mkdir -p "$(dirname "$STUB")"
unzip -p "$JAR" \
    'org/eclipse/gef/examples/logicdesigner/model/.svn/text-base/LogicSubpart.java.svn-base' \
    > "$STUB"

python3 - "$STUB" <<'PY'
import sys

path = sys.argv[1]
src = open(path).read()
fixes = [
    (
        "protected static Image createImage(Class rsrcClass, String name) {\n"
        "\tInputStream stream = rsrcClass.getResourceAsStream(name);\n"
        "\tImage image = new Image(null, stream);\n"
        "\ttry {\n"
        "\t\tstream.close();\n"
        "\t} catch (IOException ioe) {\n"
        "\t}\n"
        "\treturn image;\n"
        "}",
        "protected static Image createImage(Class rsrcClass, String name) {\n"
        "\treturn null; // headless load-check stub: skip SWT image creation\n"
        "}",
    ),
    (
        "return (w == null) ? false : w.getValue();",
        "return (w == null) ? false : w.getValue() != 0;",
    ),
    ("w.setValue(val);", "w.setValue(val ? 1 : 0);"),
]
for old, new in fixes:
    if old not in src:
        sys.exit(f"stub fix target not found (jar source changed?): {old[:60]!r}")
    src = src.replace(old, new)
open(path, "w").write(src)
print("stub prepared")
PY

CP="$WORK/stub-classes:$WORK/extract:$SWT_JAR"
"$JAVAC_BIN" -cp "$CP" -d "$WORK/stub-classes" "$STUB"
"$JAVAC_BIN" -cp "$CP" -d "$WORK/check-classes" \
    "$(dirname "$0")/load-check/LoadCheck.java"

status=0
for f in "${FILES[@]}"; do
    echo "== $f"
    if timeout 120 "$JAVA_BIN" -cp "$WORK/check-classes:$CP" LoadCheck "$f"; then
        echo "LOAD_VERIFIED $f"
    else
        echo "LOAD_FAILED $f"
        status=1
    fi
done
exit "$status"
