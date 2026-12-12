#!/bin/bash
# Opens the CORTEX window on the development record (.dev-home, demo data — never the real record).
# Starts what the window needs when it is not already running: the dev service (port 7798, via
# scripts/dev-daemon.sh) and the interface dev server (Vite, port 5178). Used by the desktop launcher.
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.local/node/bin:$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin:$PATH"
mkdir -p .dev-home
listening() { /usr/sbin/lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1; }

if ! listening 7798; then
  nohup scripts/dev-daemon.sh >.dev-home/daemon.log 2>&1 &
fi
if ! listening 5178; then
  (cd app && nohup ./node_modules/.bin/vite >../.dev-home/vite.log 2>&1 &)
fi
for _ in $(seq 1 60); do
  listening 7798 && listening 5178 && break
  sleep 0.5
done

if pgrep -f "target/debug/cortex-app" >/dev/null; then
  # already open: bring the window to the front
  osascript -e 'tell application "System Events" to set frontmost of (first process whose unix id is '"$(pgrep -f target/debug/cortex-app | head -1)"') to true' >/dev/null 2>&1
  exit 0
fi
CORTEX_HOME="$PWD/.dev-home" nohup target/debug/cortex-app >.dev-home/app.log 2>&1 &
