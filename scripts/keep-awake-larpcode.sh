#!/usr/bin/env bash
# Blokuje uspienie laptopa i blokade ekranu (inhibiory idle:sleep), dopoki
# dziala proces larpcode. Instaluje usluge uzytkownika systemd (bez sudo).
# Uzycie: ./scripts/keep-awake-larpcode.sh
# Wylaczenie: systemctl --user disable --now keep-awake-larpcode.service
set -euo pipefail

UNIT="$HOME/.config/systemd/user/keep-awake-larpcode.service"
mkdir -p "$(dirname "$UNIT")"
cat > "$UNIT" <<'EOF'
[Unit]
Description=Keep awake (no sleep/lock) while LarpCode is running
After=default.target

[Service]
ExecStart=/bin/bash -c 'while true; do if pgrep -x larpcode >/dev/null; then /usr/bin/systemd-inhibit --what=idle:sleep --who=keep-awake-larpcode --why="LarpCode jest uruchomiony" /bin/bash -c "while pgrep -x larpcode >/dev/null; do sleep 5; done"; fi; sleep 10; done'
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
EOF

systemctl --user daemon-reload
systemctl --user enable --now keep-awake-larpcode.service
sleep 2
echo "Usługa: $(systemctl --user is-active keep-awake-larpcode.service)"
systemd-inhibit --list | grep keep-awake-larpcode || echo "Inhibitor pojawi się, gdy wykryje działający larpcode"
