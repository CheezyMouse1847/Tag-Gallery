#!/usr/bin/env bash
# Optymalizacja Ollamy pod laptopa (13 GB RAM, 12 wątków CPU, bez GPU):
#  - max 1 załadowany model naraz (koniec thrashingu RAM/swapa przy dwóch modelach)
#  - limit wątków CPU 8/12 (generowanie nie zjada 100% CPU, system pozostaje responsywny)
#  - 1 równoległe żądanie, keep-alive 5 min (model wyładowywany, gdy nieużywany)
#  - KV cache q8_0 (połowa RAM na kontekst 4096)
#  - offload na zintegrowane GPU AMD (Vulkan/RADV) + OLLAMA_IGPU_ENABLE=1
# Użycie: ./scripts/optimize-ollama.sh   (wymaga sudo — pisze drop-in usługi ollama)
set -euo pipefail

CONF=/etc/systemd/system/ollama.service.d/override.conf
sudo mkdir -p "$(dirname "$CONF")"
sudo tee "$CONF" >/dev/null <<'EOF'
[Service]
Environment="OLLAMA_MAX_LOADED_MODELS=1"
Environment="OLLAMA_NUM_PARALLEL=1"
Environment="OLLAMA_NUM_THREADS=8"
Environment="OLLAMA_KEEP_ALIVE=5m"
Environment="OLLAMA_KV_CACHE_TYPE=q8_0"
Environment="OLLAMA_FLASH_ATTENTION=1"
Environment="OLLAMA_VULKAN=1"
Environment="OLLAMA_IGPU_ENABLE=1"
EOF
sudo systemctl daemon-reload
sudo systemctl restart ollama
sleep 2
echo "Ollama po optymalizacji:"
systemctl is-active ollama && ollama ps || true
echo "Gotowe. Cofnięcie: sudo rm $CONF && sudo systemctl daemon-reload && sudo systemctl restart ollama"
