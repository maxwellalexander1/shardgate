-- HOT (auth): single identity -> one bucket/shard, mostly 429 + Retry-After.
-- wrk -t4 -c64 -d30s --latency -s wrk_hot.lua http://localhost:8080
-- Buckets are keyed by identity when auth is on, so ?key= is ignored by design.
wrk.headers["Authorization"] = "Bearer secret1"
function request()
    return wrk.format(nil, "/check")
end
