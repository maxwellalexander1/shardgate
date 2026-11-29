# ShardGate dashboard

Single page to pick a key, fire a burst at the rate limiter, watch allowed/denied + retry_after live.

## Run

```bash
# terminal 1 — backend
PORT=8080 cargo run --bin shardgate-server

# terminal 2 — frontend
cd dashboard && npm install && npm run dev
# open http://localhost:5173
```

## Try

1. Key `demo-key`, burst 50, Fire → ~10 allowed (capacity), rest 429 denied, `retry_after 1s`.
2. Change key each burst → mostly allowed (per-key buckets / sharding at work).

## Notes

- `POST /check {key}` → 200 `{allowed:true}` / 429 `{allowed:false, retry_after_secs:N}` (seconds, ceil min 1). `GET /check?key=` still works.
- `GET /stats` → `{allowed, denied}` server totals. UI also tallies per-batch in browser.
- CORS allows `http://localhost:5173` for GET/POST + content-type.
- Not a load test: browsers cap parallel connections, so timing ≠ 647k req/s benchmark.
