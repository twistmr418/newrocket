#!/bin/bash
# Double-click on a Mac to open the RocketCooker browser preview (real physics included).
# Close this Terminal window (or press Ctrl+C in it) to stop the preview.
cd "$(dirname "$0")/.." || exit 1

if ! command -v npm >/dev/null 2>&1; then
  echo "The preview needs Node.js, which isn't installed on this Mac yet."
  echo "Opening nodejs.org: download the LTS installer, run it, then double-click this file again."
  open "https://nodejs.org/en/download"
  read -r -p "Press Return to close this window."
  exit 1
fi

# Get the latest changes to review, if this is a git copy (skipped quietly if not).
if command -v git >/dev/null 2>&1 && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "Getting the latest changes on branch $(git rev-parse --abbrev-ref HEAD)..."
  git pull --ff-only --quiet || echo "(Couldn't update; showing the copy already on this Mac.)"
fi

# Install the front end's packages the first time, and again when they change.
if [ ! -d node_modules ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
  echo "Installing the preview's packages (first time only, about a minute)..."
  npm install --no-audit --no-fund || { read -r -p "Install failed. Press Return to close."; exit 1; }
fi

echo
echo "Starting the browser preview. A browser tab opens on http://localhost:5174 in a few seconds."
echo "Leave this window open while you look. To stop: close this window, or press Ctrl+C."
echo
npm run preview:ui
