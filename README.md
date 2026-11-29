# ShardGate

![CI](https://github.com/maxwellalexander1/shardgate/workflows/CI/badge.svg)

Token-bucket rate limiter in Rust, exposed as an HTTP service. Sharded locks let different keys check limits in parallel.

```rust
limiter.check("user_42") // Allowed | Denied { retry_after }
```

## How it works

```
GET /check -> auth (Bearer) -> hash(identity) % 16 -> lock 1 shard
  -> lazy refill (tokens += elapsed * rate) -> take 1 or 429 + Retry-After
GET /healthz -> 200 ok (no auth, for load balancers)
GET /metrics -> Prometheus exposition (needs auth)
Sweeper: every 60s drops buckets idle > 300s
```

16 shards by default. Same identity always hits the same shard, so counts stay correct. Different identities usually hit different shards, so they don't block each other.

## Run it

```bash
cargo run --bin shardgate-server
curl localhost:8080/healthz  # ok
```

With auth (buckets are per identity, demo secrets only — never commit real ones):

```bash
SHARDGATE_TOKENS="alice:secret1,bob:secret2" cargo run --bin shardgate-server
curl -H "Authorization: Bearer secret1" localhost:8080/check
# 200 {"key":"alice","allowed":true} or 429 + Retry-After
curl -H "Authorization: Bearer secret1" localhost:8080/metrics
```

Env: `SHARDGATE_CAPACITY=10` `SHARDGATE_REFILL_RATE=1.0` `SHARDGATE_SHARDS=16` `PORT=8080` `SHARDGATE_LOG=info`.

Or with observability:

```bash
docker compose up --build
# ShardGate :8080, Prometheus :9090, Grafana :3000/d/shardgate
```

## What I measured

`wrk -t4 -c64 -d30s`, same machine (conservative), release build, auth + JSON logs on:

| pattern | req/s | p50 http | p99 http | decision p99 | result |
|---------|-------|----------|----------|--------------|--------|
| 1 identity | 188k | 281us | 0.99ms | sub-10us | 40 allowed, rest 429 |
| 8 identities | 191k | 277us | 0.96ms | sub-10us | 8 buckets, mostly 429 |

HOT and SPREAD are nearly identical (188k vs 191k) — HTTP handling dominates and the limiter is not the bottleneck. The limiter itself is sub-10us (lowest histogram bucket is 10us, see `shardgate_decision_seconds`), about 100x faster than the ~1ms request path. Pre-auth builds did ~640k req/s — auth + per-request logging costs throughput, which is expected.

![Grafana during load](docs/screenshot-grafana.png)

Library benchmark: sharded is ~4.6x faster than a single lock at 8 threads when keys spread. Details in git history.

## Deploy

Demo only. Tokens and Grafana password in this repo are placeholders.

```bash
cd terraform && terraform apply -var="my_ip_cidr=$(curl -s ifconfig.me)/32"  # t3.micro, only :8080 public
# curl the printed URL, screenshot it, then immediately:
terraform destroy
```
git tag v0.1.0 && git push origin v0.1.0  # publishes ghcr.io/maxwellalexander1/shardgate
```
