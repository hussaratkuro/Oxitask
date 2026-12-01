#!/usr/bin/env bash
# Builds Oxitask and installs it for this user so it shows up in rofi (and
# every other app launcher). The command name comes from Cargo.toml's `name`.
set -euo pipefail

project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$project_dir"
name="$(sed -n 's/^name *= *"\(.*\)"/\1/p' Cargo.toml | head -1)"
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release
install -Dm755 "target/release/$name" "$HOME/.local/bin/$name"
install -Dm644 oxitask.png "$HOME/.local/share/icons/$name/$name.png"
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/$name.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Oxitask
GenericName=To-do board
Comment=A to-do board with a day log and an end-of-day report
Exec=$HOME/.local/bin/$name
TryExec=$HOME/.local/bin/$name
Icon=$HOME/.local/share/icons/$name/$name.png
Terminal=false
Categories=Office;ProjectManagement;Utility;
Keywords=todo;tasks;board;kanban;trello;log;report;daily;
StartupNotify=true
StartupWMClass=$name
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$HOME/.local/share/applications"
fi

echo "Installed $name in $HOME/.local/bin (rofi lists it as \"Oxitask\")"
echo "A new topic for today from Hyprland, for example in hyprland.conf:"
echo "  bind = SUPER, L, exec, $name log \"\$(rofi -dmenu -p 'Topic')\""
