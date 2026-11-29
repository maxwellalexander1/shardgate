export interface CheckResponse {
  key: string;
  allowed: boolean;
  /** Seconds until retry (backend ceil, min 1). Only present when allowed=false. */
  retry_after_secs?: number;
}

export interface BurstResult {
  allowed: boolean;
  retryAfterSecs: number | null;
}
