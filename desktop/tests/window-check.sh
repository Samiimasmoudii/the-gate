#!/bin/sh
# Opens the window (on whatever display is set), takes a screenshot, and fails if the program has quit.
"$HOME/.local/bin/the-gate" >/tmp/app.log 2>&1 &
app=$!
sleep 15
import -window root /tmp/window.png
kill -0 "$app" 2>/dev/null || { echo "The window closed by itself:"; cat /tmp/app.log; exit 1; }
kill "$app"
echo "window stayed open"
