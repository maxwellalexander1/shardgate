-- SPREAD (auth): rotate 8 identities -> 8 buckets, spread across shards.
-- wrk -t4 -c64 -d30s --latency -s wrk_spread.lua http://localhost:8080
-- Needs compose SHARDGATE_TOKENS with 8 users (alice..heidi). ?key= ignored when authed.
counter = 0
tokens = {"secret1","secret2","secret3","secret4","secret5","secret6","secret7","secret8"}
function request()
    counter = counter + 1
    local t = tokens[(counter % 8) + 1]
    return wrk.format(nil, "/check", {Authorization = "Bearer " .. t})
end
