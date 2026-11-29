import { useState } from "react";
import { check } from "./api";

const BATCH = 20;

export default function App() {
  const [key, setKey] = useState("demo-key");
  const [burstSize, setBurstSize] = useState(50);
  const [allowed, setAllowed] = useState(0);
  const [denied, setDenied] = useState(0);
  const [lastRetryAfter, setLastRetryAfter] = useState<number | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<string[]>([]);

  async function fire() {
    setRunning(true);
    setError(null);
    setAllowed(0);
    setDenied(0);
    setLastRetryAfter(null);
    setHistory([]);

    let ok = 0;
    let no = 0;
    let lastRetry: number | null = null;
    const lines: string[] = [];

    try {
      for (let i = 0; i < burstSize; i += BATCH) {
        const n = Math.min(BATCH, burstSize - i);
        const results = await Promise.all(
          Array.from({ length: n }, () => check(key))
        );
        for (const r of results) {
          if (r.allowed) ok++;
          else {
            no++;
            lastRetry = r.retryAfterSecs;
          }
        }
        // Update once per batch — cheap renders, visibly ticking counts.
        setAllowed(ok);
        setDenied(no);
        setLastRetryAfter(lastRetry);
        lines.push(`batch ${Math.floor(i / BATCH) + 1}: +${n} (allowed=${ok}, denied=${no})`);
        setHistory([...lines]);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRunning(false);
    }
  }

  return (
    <div style={{ maxWidth: 640, margin: "2rem auto", fontFamily: "system-ui", padding: "0 1rem" }}>
      <h1>ShardGate dashboard</h1>
      <p style={{ color: "#666" }}>
        Same key exhausts the bucket (capacity ~10) → rest denied.
        Different keys per burst mostly show allowed (sharding at work).
        Not a load test — browsers queue parallel connections.
      </p>

      <div style={{ display: "flex", gap: 8, marginBottom: 16 }}>
        <input
          value={key}
          onChange={(e) => setKey(e.target.value)}
          placeholder="key"
          style={{ flex: 2, padding: 8 }}
        />
        <input
          type="number"
          value={burstSize}
          min={1}
          max={1000}
          onChange={(e) => setBurstSize(Number(e.target.value))}
          style={{ flex: 1, padding: 8 }}
        />
        <button onClick={fire} disabled={running || !key} style={{ padding: "8px 16px" }}>
          {running ? "Firing…" : "Fire"}
        </button>
      </div>

      <div style={{ display: "flex", gap: 24, fontSize: 20, marginBottom: 8 }}>
        <div>✅ allowed: <b>{allowed}</b></div>
        <div>⛔ denied: <b>{denied}</b></div>
        <div>⏳ retry_after: <b>{lastRetryAfter === null ? "—" : `${lastRetryAfter}s`}</b></div>
      </div>

      {error && <p style={{ color: "red" }}>Error: {error}</p>}

      {history.length > 0 && (
        <ul style={{ background: "#f6f6f6", padding: "12px 24px", borderRadius: 8 }}>
          {history.map((h, i) => (
            <li key={i} style={{ fontFamily: "monospace", fontSize: 13 }}>{h}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
