"use client";

import { useEffect, useState } from "react";

type State = { phase: "checking" } | { phase: "online"; service: string } | { phase: "offline"; detail: string };

export default function ServiceStatus() {
  const baseUrl = process.env.NEXT_PUBLIC_QE_API_URL;
  const [state, setState] = useState<State>(
    baseUrl ? { phase: "checking" } : { phase: "offline", detail: "NEXT_PUBLIC_QE_API_URL is not configured" },
  );

  useEffect(() => {
    if (!baseUrl) return;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 4000);
    fetch(`${baseUrl.replace(/\/$/, "")}/health`, { signal: controller.signal, cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        return (await response.json()) as { status?: string; service?: string };
      })
      .then((result) => {
        if (result.status !== "ok" || !result.service) throw new Error("Unexpected health response");
        setState({ phase: "online", service: result.service });
      })
      .catch((error: unknown) => {
        const detail = error instanceof Error ? error.message : "Request failed";
        setState({ phase: "offline", detail });
      })
      .finally(() => clearTimeout(timer));
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [baseUrl]);

  const label = state.phase === "checking" ? "Checking" : state.phase === "online" ? "Operational" : "Unavailable";
  return (
    <section className="status-card" aria-live="polite">
      <div className="card-title"><div><p className="eyebrow">CORE SERVICE</p><h2>Execution API</h2></div><span className={`status-badge ${state.phase}`}><i />{label}</span></div>
      <div className="status-detail">
        {state.phase === "checking" && "Connecting to the configured service endpoint…"}
        {state.phase === "online" && `Health check passed · ${state.service}`}
        {state.phase === "offline" && state.detail}
      </div>
      <div className="endpoint">GET <code>{process.env.NEXT_PUBLIC_QE_API_URL || "API URL not configured"}/health</code></div>
    </section>
  );
}
