#!/bin/bash
# Has Finder copy a file, by its own Copy, and reads the clipboard as the app does: what a person's copy leaves there, which
# no test can write itself. On a Mac with someone at it, or a runner, whose shell may press keys in other apps.
set -euo pipefail
folder="$(cd "${RUNNER_TEMP:-$HOME}" && pwd -P)"
file="$folder/copied in Finder.txt"
echo 'Copied' > "$file"
trap 'rm -f "$file"' EXIT
osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSPasteboard.generalPasteboard.clearContents'
osascript - "$file" <<'SCRIPT'
on run {copied}
  tell application "Finder"
    activate
    reveal (POSIX file copied as alias)
  end tell
  delay 3
  tell application "System Events" to keystroke "c" using command down
  delay 1
end run
SCRIPT
osascript -l JavaScript -e 'ObjC.import("AppKit"); "Finder left: " + ObjC.deepUnwrap($.NSPasteboard.generalPasteboard.types).join(", ")'
here="$(cd "$(dirname "$0")" && pwd)"
FINDER_COPIED="$file" python3 "$here/../../../../.github/scripts/ran.py" test_read_what_finder_copied -- \
  python3 "$here/run.py" gpui_platform_macos test_read_what_finder_copied -- --ignored
