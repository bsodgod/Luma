# Runs as root in Luma's own small Linux, once. What is loaded is Artex as its makers give it out.
set -eu
printf '[automount]\nenabled=false\nmountFsTab=false\n[interop]\nenabled=false\nappendWindowsPath=false\n[user]\ndefault=root\n' > /etc/wsl.conf
apk add --no-cache -q docker-engine docker-cli docker-cli-compose iptables curl python3
mkdir -p /artex
cd /artex
curl -sS --fail --proto =https --max-time 60 -o new.yml "https://raw.githubusercontent.com/BaaRai/ARTEX/$COMMIT/docker-compose.ghcr.yml"
echo "$COMPOSE  new.yml" | sha256sum -c -s || { echo "Artex's list of parts is not the one that Luma knows." >&2; exit 1; }
mv new.yml docker-compose.yml
cat > luma.yml <<Y
services:
  artex:
    image: ghcr.io/baarai/artex@sha256:$MAIN
  artex-runner:
    image: ghcr.io/baarai/artex-runner@sha256:$RUNNER
Y
some() { head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n'; }
umask 077
[ -f .env ] || cat > .env <<V
POSTGRES_PASSWORD=$(some)
ARTEX_RUNNER_TOKEN=$(some)
ARTEX_WORKER_IMAGE=ghcr.io/baarai/artex-worker@sha256:$WORKER
ARTEX_EGRESS_PROXY_IMAGE=ghcr.io/baarai/artex-egress-proxy@sha256:$PROXY
ARTEX_HOST_WORKSPACE_ROOT=/artex/data/tasks
ARTEX_HOST_AUDIT_ROOT=/artex/data/egress-audit
COMPOSE_FILE=docker-compose.yml:luma.yml
V
