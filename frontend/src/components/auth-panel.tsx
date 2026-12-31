"use client";

import type { Session, SupabaseClient } from "@supabase/supabase-js";
import { useEffect, useState, type FormEvent } from "react";
import { getSupabaseClient } from "@/lib/supabase";

export default function AuthPanel() {
  const [supabase, setSupabase] = useState<SupabaseClient | null>(null);
  const [session, setSession] = useState<Session | null>(null);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [mode, setMode] = useState<"sign-in" | "sign-up">("sign-in");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const client = getSupabaseClient();
    setSupabase(client);
    if (!client) return;

    void client.auth.getSession().then(({ data, error }) => {
      if (error) setNotice(error.message);
      setSession(data.session);
    });
    const { data: { subscription } } = client.auth.onAuthStateChange((_event, nextSession) => {
      setSession(nextSession);
    });
    return () => subscription.unsubscribe();
  }, []);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!supabase) return;
    setBusy(true);
    setNotice("");
    const result = mode === "sign-in"
      ? await supabase.auth.signInWithPassword({ email, password })
      : await supabase.auth.signUp({ email, password });
    setBusy(false);
    if (result.error) {
      setNotice(result.error.message);
    } else if (mode === "sign-up" && !result.data.session) {
      setNotice("Check your email to confirm your account, then sign in.");
    } else {
      setPassword("");
      setNotice(mode === "sign-in" ? "Signed in. Your Supabase session is ready for authenticated API access." : "Account created.");
    }
  }

  async function signOut() {
    if (!supabase) return;
    const { error } = await supabase.auth.signOut();
    setNotice(error ? error.message : "Signed out.");
  }

  return (
    <section className="auth-card" aria-live="polite">
      <div className="card-title">
        <div><p className="eyebrow">SUPABASE AUTH</p><h2>Account access</h2></div>
        {session && <span className="status-badge online"><i />Signed in</span>}
      </div>
      {!supabase ? (
        <p className="auth-notice">Configure NEXT_PUBLIC_SUPABASE_URL and NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY to enable sign-in.</p>
      ) : session ? (
        <div className="auth-session">
          <span>{session.user.email}</span>
          <button className="auth-button secondary" onClick={() => void signOut()}>Sign out</button>
        </div>
      ) : (
        <form className="auth-form" onSubmit={(event) => void submit(event)}>
          <label>
            Email
            <input autoComplete="email" type="email" value={email} onChange={(event) => setEmail(event.target.value)} required />
          </label>
          <label>
            Password
            <input autoComplete={mode === "sign-in" ? "current-password" : "new-password"} type="password" value={password} onChange={(event) => setPassword(event.target.value)} minLength={8} required />
          </label>
          <div className="auth-actions">
            <button className="auth-button" disabled={busy} type="submit">
              {busy ? "Working…" : mode === "sign-in" ? "Sign in" : "Create account"}
            </button>
            <button className="auth-button secondary" disabled={busy} onClick={() => {
              setMode(mode === "sign-in" ? "sign-up" : "sign-in");
              setNotice("");
            }} type="button">
              {mode === "sign-in" ? "Create account" : "Use existing account"}
            </button>
          </div>
        </form>
      )}
      {notice && <p className="auth-notice" role="status">{notice}</p>}
    </section>
  );
}
