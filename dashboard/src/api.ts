import type { BurstResult } from "./types";

export const BASE_URL = "http://localhost:8080";

/** POST /check {key}. 200 and 429 are both normal results — only network failure throws. */
export async function check(key: string): Promise<BurstResult> {
  const res = await fetch(`${BASE_URL}/check`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ key }),
  });

  if (res.status === 200 || res.status === 429) {
    const data = await res.json();
    return {
      allowed: data.allowed === true,
      retryAfterSecs:
        typeof data.retry_after_secs === "number"
          ? data.retry_after_secs
          : null,
    };
  }

  // 400 etc = real error (e.g. missing key)
  const text = await res.text();
  throw new Error(`check failed: ${res.status} ${text}`);
}
