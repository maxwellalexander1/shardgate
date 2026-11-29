#!/bin/bash
# ShardGate EC2 user-data: Docker + run limiter. Local-state demo, destroy after.
set -eux
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y docker.io git curl
systemctl enable --now docker

IMAGE="${docker_image}"
# Try GHCR (exists after Step 6); fallback to building from source.
if ! docker pull "$IMAGE"; then
  git clone https://github.com/maxwellalexander1/shardgate.git /opt/shardgate
  docker build -t "$IMAGE" /opt/shardgate
fi

# Dev demo tokens only. Real secrets belong in AWS Secrets Manager, not user-data.
docker rm -f shardgate || true
docker run -d --name shardgate --restart unless-stopped \
  -p 8080:8080 \
  -e SHARDGATE_CAPACITY=10 \
  -e SHARDGATE_REFILL_RATE=1.0 \
  -e SHARDGATE_SHARDS=16 \
  -e SHARDGATE_TOKENS="alice:secret1,bob:secret2" \
  -e SHARDGATE_LOG=warn \
  "$IMAGE"

# Wait for health (boot logs for debugging).
for i in $(seq 1 30); do
  curl -sf http://localhost:8080/healthz && break
  sleep 2
done
curl -s http://localhost:8080/healthz || true
