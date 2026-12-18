// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useCallback, useEffect, useState } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { AlertTriangle, ArrowLeft, Ban, Crown, KeyRound, Loader2, LogOut, Merge, RefreshCw, Shield, Trash2, UserPlus, X } from "lucide-react";
import { apiGet, apiSend, errorMessage } from "../lib/api";
import { ListSkeleton } from "../components/Skeleton";
import { evePortrait } from "../lib/eveImages";
import { ListSearch, PAGE_SIZE, Pager } from "../components/Pager";
import { AuditList, type AuditEntry } from "../components/AuditList";
import { AccountPicker, fieldClass, typed } from "../components/AccountTools";

/** Mirrors crates/core-api/src/users.rs. */
interface Choice {
  id: string;
  name: string;
}
interface DirectoryRow {
  account_id: string;
  created_at: string;
  is_superadmin: boolean;
  is_active: boolean;
  blacklisted: boolean;
  discord_linked: boolean;
  state_name: string | null;
  state_is_default: boolean | null;
  main_id: number | null;
  main_name: string | null;
  corporation_id: number | null;
  alliance_id: number | null;
  characters: number;
  token_problems: number;
  groups: number;
  last_sign_in: string | null;
}
interface Directory {
  accounts: DirectoryRow[];
  total: number;
  page: number;
  states: Choice[];
  groups: Choice[];
  names: Record<string, string>;
  can_manage: boolean;
}

const PROBLEMS: [string, string][] = [
  ["", "Everyone"],
  ["tokens", "Token problems"],
  ["default_state", "Default State"],
  ["discord", "No Discord"],
  ["superadmin", "Superadmins"],
];

function ago(s: string | null): string {
  if (!s) return "never";
  const days = Math.floor((Date.now() - new Date(s).getTime()) / 864e5);
  return days <= 0 ? "today" : days === 1 ? "yesterday" : `${days} d ago`;
}

const select = "rounded-lg border border-line bg-canvas px-3 py-1.5 text-sm text-slate-200";

/** Admin → Users: every account, searchable by any of its characters. */
export function Users() {
  const [params, setParams] = useSearchParams();
  const [data, setData] = useState<Directory | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [q, setQ] = useState(params.get("q") ?? "");

  const set = useCallback(
    (key: string, value: string | null) => {
      setParams(
        (prev) => {
          if ((prev.get(key) ?? null) === value) return prev;
          const next = new URLSearchParams(prev);
          if (value) next.set(key, value);
          else next.delete(key);
          if (key !== "page") next.delete("page");
          return next;
        },
        { replace: true },
      );
    },
    [setParams],
  );

  useEffect(() => {
    const t = setTimeout(() => set("q", q.trim() || null), 300);
    return () => clearTimeout(t);
  }, [q, set]);

  const query = params.toString();
  useEffect(() => {
    setError(null);
    apiGet<Directory>(`/api/v1/admin/users?${query}`)
      .then(setData)
      .catch((e) => setError(errorMessage(e)));
  }, [query]);

  const page = Number(params.get("page") ?? 0);
  const pages = data ? Math.max(1, Math.ceil(data.total / PAGE_SIZE)) : 1;
  const name = (id: number | null) => (id == null ? "" : (data?.names[id] ?? `#${id}`));

  return (
    <div className="page-wide space-y-4">
      <header>
        <h1 className="text-xl font-bold text-slate-100">Users</h1>
        <p className="text-xs text-slate-400">Every account on Sovrel. Search finds alts too. Open an account to see everything about it and to act on it.</p>
      </header>

      <section className="rounded-xl border border-line bg-surface p-4">
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <ListSearch value={q} onChange={setQ} placeholder="Find any character" />
          <select className={select} value={params.get("state") ?? ""} onChange={(e) => set("state", e.target.value || null)} aria-label="State">
            <option value="">Any State</option>
            {data?.states.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
            <option value="none">No State</option>
          </select>
          <select className={select} value={params.get("group") ?? ""} onChange={(e) => set("group", e.target.value || null)} aria-label="Group">
            <option value="">Any group</option>
            {data?.groups.map((g) => (
              <option key={g.id} value={g.id}>
                {g.name}
              </option>
            ))}
          </select>
          {PROBLEMS.map(([k, label]) => (
            <button
              key={k}
              onClick={() => set("problem", k || null)}
              className={`rounded-full px-2.5 py-1 text-xs ${(params.get("problem") ?? "") === k ? "bg-accent/15 text-accent" : "text-slate-400 hover:text-slate-200"}`}
            >
              {label}
            </button>
          ))}
          {data && <span className="ml-auto font-mono-tabular text-xs text-slate-400">{data.total} accounts</span>}
        </div>

        {error && <p className="mb-2 text-xs text-crit">{error}</p>}
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-left text-[13px] tracking-wide text-slate-400 uppercase">
              <tr>
                <th className="py-2 pr-3">Main</th>
                <th className="py-2 pr-3">Corporation</th>
                <th className="py-2 pr-3">State</th>
                <th className="py-2 pr-3 text-right">Characters</th>
                <th className="py-2 pr-3 text-right">Groups</th>
                <th className="py-2 pr-3">Last sign-in</th>
                <th className="py-2">Flags</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-800/60">
              {!data && (
                <tr>
                  <td colSpan={7} className="py-4">
                    <ListSkeleton rows={5} />
                  </td>
                </tr>
              )}
              {data?.accounts.map((a) => (
                <tr key={a.account_id}>
                  <td className="py-2 pr-3">
                    <Link to={`/admin/users/${a.account_id}`} className="flex items-center gap-2 font-semibold text-slate-100 hover:text-accent">
                      {a.main_id && <img src={evePortrait("characters", a.main_id, 32)} alt="" className="h-6 w-6 rounded-full" />}
                      {a.main_name ?? "No characters"}
                      {a.is_superadmin && <Crown className="h-3.5 w-3.5 text-accent" aria-label="Superadmin" />}
                    </Link>
                  </td>
                  <td className="py-2 pr-3 text-xs text-slate-300">
                    {name(a.corporation_id)}
                    {a.alliance_id && <div className="text-slate-400">{name(a.alliance_id)}</div>}
                  </td>
                  <td className="py-2 pr-3 text-xs text-slate-300">{a.state_name ?? "—"}</td>
                  <td className="py-2 pr-3 text-right font-mono-tabular text-xs text-slate-300">{a.characters}</td>
                  <td className="py-2 pr-3 text-right font-mono-tabular text-xs text-slate-300">{a.groups}</td>
                  <td className="py-2 pr-3 text-xs text-slate-400">{ago(a.last_sign_in)}</td>
                  <td className="py-2">
                    <div className="flex flex-wrap gap-1 text-[13px]">
                      {a.token_problems > 0 && (
                        <span className="rounded-full bg-crit/15 px-2 py-0.5 text-crit">
                          {a.token_problems} token{a.token_problems === 1 ? "" : "s"}
                        </span>
                      )}
                      {!a.discord_linked && <span className="rounded-full bg-warn/15 px-2 py-0.5 text-warn">No Discord</span>}
                      {!a.is_active && <span className="rounded-full bg-crit/15 px-2 py-0.5 text-crit">Disabled</span>}
                      {a.blacklisted && <span className="rounded-full bg-crit/20 px-2 py-0.5 text-crit">Blacklisted</span>}
                    </div>
                  </td>
                </tr>
              ))}
              {data && data.accounts.length === 0 && (
                <tr>
                  <td colSpan={7} className="py-6 text-center text-xs text-slate-400">
                    No accounts match.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
        {data && <Pager page={page} pages={pages} total={data.total} setPage={(p) => set("page", p > 0 ? String(p) : null)} />}
      </section>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Account panel: /admin/users/:id
// ---------------------------------------------------------------------------

interface CharacterInfo {
  character_id: number;
  character_name: string;
  is_main: boolean;
  corporation_id: number;
  alliance_id: number | null;
  security_status: number | null;
  created_at: string;
  last_synced_at: string | null;
  token_status: string | null;
  token_error: string | null;
  token_refreshed_at: string | null;
  scopes_granted: number;
  missing_scopes: string[];
  restricted: string[];
}
interface Detail {
  account: {
    id: string;
    created_at: string;
    is_superadmin: boolean;
    is_active: boolean;
    blacklisted: boolean;
    discord_id: string | null;
    discord_username: string | null;
    discord_in_guild: boolean | null;
    discord_synced_at: string | null;
    discord_sync_error: string | null;
    state_id: string | null;
    state_name: string | null;
    state_is_default: boolean | null;
    state_override_id: string | null;
    state_override_name: string | null;
    state_override_reason: string | null;
    state_override_by_name: string | null;
    state_override_at: string | null;
    state_override_until: string | null;
    state_override_active: boolean;
    suspended_at: string | null;
    suspended_until: string | null;
    suspended_reason: string | null;
    suspended_by_name: string | null;
  };
  characters: CharacterInfo[];
  matched_rules: { entity_type: string; entity_id: number | null; min_standing: number | null }[];
  groups: { id: string; name: string; is_manager: boolean; joined_at: string; source: "automatic" | "manual"; added_by_name: string | null }[];
  joinable: Choice[];
  requests: { group_id: string; group_name: string; created_at: string; note: string | null }[];
  sessions: { active: number; last_sign_in: string | null };
  history: AuditEntry[];
  history_more: boolean;
  names: Record<string, string>;
  can_manage: boolean;
  can_override_state: boolean;
  can_set_superadmin: boolean;
  is_self: boolean;
  mfa: { keys: number; totp: boolean };
  can_use_tools: boolean;
  can_reset_mfa: boolean;
  states: { id: string; name: string }[];
}

const TOKEN_TEXT: Record<string, [string, string]> = {
  valid: ["Token OK", "text-ok"],
  missing_scopes: ["Missing scopes", "text-warn"],
  revoked: ["Token lost", "text-crit"],
  owner_changed: ["Character sold", "text-crit"],
};

function Card({ title, children, action }: { title: string; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <section className="rounded-xl border border-line bg-surface p-4">
      <div className="mb-2 flex items-center justify-between">
        <h2 className="text-xs font-semibold tracking-wider text-slate-400 uppercase">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

const btn = "inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-xs text-slate-300 hover:bg-raised hover:text-slate-100 disabled:opacity-50";

export function UserDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const [d, setD] = useState<Detail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [addGroup, setAddGroup] = useState("");
  const [overrideState, setOverrideState] = useState("");
  const [overrideReason, setOverrideReason] = useState("");
  const [overrideUntil, setOverrideUntil] = useState("");
  const [moving, setMoving] = useState<number | null>(null);
  const [merging, setMerging] = useState(false);
  const [suspendReason, setSuspendReason] = useState("");
  const [suspendUntil, setSuspendUntil] = useState("");

  const load = useCallback(() => {
    apiGet<Detail>(`/api/v1/admin/users/${id}`)
      .then(setD)
      .catch((e) => setError(errorMessage(e)));
  }, [id]);
  useEffect(load, [load]);

  const act = async (key: string, fn: () => Promise<unknown>, done?: string) => {
    setBusy(key);
    setError(null);
    setNotice(null);
    try {
      await fn();
      if (done) setNotice(done);
      load();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  if (!d) {
    return error ? (
      <div className="page rounded-xl border border-line bg-surface p-6 text-sm text-slate-300">{error}</div>
    ) : (
      <ListSkeleton />
    );
  }

  const base = `/api/v1/admin/users/${d.account.id}`;
  const main = d.characters.find((c) => c.is_main) ?? d.characters[0];
  const name = (i: number | null) => (i == null ? "" : (d.names[i] ?? `#${i}`));
  const ruleText = (r: Detail["matched_rules"][number]) =>
    r.entity_type === "standing_min"
      ? `standing ${r.min_standing} or better on ${name(r.entity_id)}'s contacts`
      : `${r.entity_type} ${name(r.entity_id)}`;

  return (
    <div className="page-wide space-y-4">
      <button onClick={() => navigate(-1)} className="inline-flex items-center gap-1 text-xs text-slate-400 hover:text-slate-100">
        <ArrowLeft className="h-3.5 w-3.5" /> Users
      </button>

      <header className="flex flex-wrap items-center gap-4">
        {main && <img src={evePortrait("characters", main.character_id, 128)} alt="" className="h-16 w-16 rounded-xl" />}
        <div className="flex-1">
          <h1 className="flex items-center gap-2 text-xl font-bold text-slate-100">
            {main?.character_name ?? "No characters"}
            {d.account.is_superadmin && <Crown className="h-4 w-4 text-accent" aria-label="Superadmin" />}
            {d.account.blacklisted && <span className="rounded-full bg-crit/20 px-2 py-0.5 text-[13px] font-semibold text-crit">Blacklisted</span>}
            {!d.account.is_active && (
              <span className="rounded-full bg-warn/20 px-2 py-0.5 text-[13px] font-semibold text-warn">{d.account.suspended_at ? "Suspended" : "Disabled"}</span>
            )}
          </h1>
          <p className="text-xs text-slate-400">
            {main && `${name(main.corporation_id)}${main.alliance_id ? ` · ${name(main.alliance_id)}` : ""} · `}
            Registered {new Date(d.account.created_at).toLocaleDateString()} · last sign-in {ago(d.sessions.last_sign_in)}
          </p>
        </div>
        {main && (
          <Link to={`/pilot/${main.character_id}`} className={btn}>
            Character page
          </Link>
        )}
        <Link to={`/admin/audit?account=${d.account.id}`} className={btn}>
          Full history
        </Link>
      </header>

      {error && <p className="rounded-lg border border-crit/30 bg-crit/10 px-3 py-2 text-xs text-crit">{error}</p>}
      {notice && <p className="rounded-lg border border-ok/30 bg-ok/10 px-3 py-2 text-xs text-ok">{notice}</p>}

      <div className="grid gap-4 lg:grid-cols-[1fr_340px]">
        <div className="space-y-4">
          <Card title={`Characters (${d.characters.length})`}>
            <div className="overflow-x-auto">
              <table className="w-full text-sm">
                <tbody className="divide-y divide-slate-800/60">
                  {d.characters.map((c) => {
                    const [label, color] = TOKEN_TEXT[c.token_status ?? ""] ?? ["No token", "text-crit"];
                    return (
                      <tr key={c.character_id} className="align-top">
                        <td className="py-2 pr-3">
                          <Link to={`/pilot/${c.character_id}`} className="flex items-center gap-2 text-slate-100 hover:text-accent">
                            <img src={evePortrait("characters", c.character_id, 32)} alt="" className="h-6 w-6 rounded-full" />
                            {c.character_name}
                            {c.is_main && <span className="text-[13px] font-bold text-accent">MAIN</span>}
                          </Link>
                          <div className="pl-8 text-[13px] text-slate-400">Linked {new Date(c.created_at).toLocaleDateString()}</div>
                        </td>
                        <td className="py-2 pr-3 text-xs text-slate-300">
                          {name(c.corporation_id)}
                          {c.alliance_id && <div className="text-slate-400">{name(c.alliance_id)}</div>}
                        </td>
                        <td className="py-2 pr-3 text-xs">
                          <span className={color} title={c.token_error ?? undefined}>
                            {label}
                          </span>
                          <div className="text-[13px] text-slate-400">{c.scopes_granted} scopes</div>
                          {c.missing_scopes.length > 0 && (
                            <div className="text-[13px] text-warn" title={c.missing_scopes.join("\n")}>
                              Missing {c.missing_scopes.length}
                            </div>
                          )}
                          {c.restricted.length > 0 && <div className="text-[13px] text-slate-400">Off: {c.restricted.join(", ")}</div>}
                        </td>
                        <td className="space-y-1 py-2 text-right">
                          {d.can_manage && !c.is_main && (
                            <button
                              className="block w-full text-right text-xs text-slate-400 hover:text-slate-100 disabled:opacity-50"
                              disabled={busy !== null}
                              onClick={() => {
                                if (window.confirm(`Make ${c.character_name} this pilot's main? Their State, groups and home pages follow the main.`))
                                  void act(`main-${c.character_id}`, () => apiSend("PUT", `${base}/main`, { character_id: c.character_id }), "Main changed and State re-checked.");
                              }}
                            >
                              Make main
                            </button>
                          )}
                          {d.can_use_tools && d.characters.length > 1 && (
                            <button
                              className="block w-full text-right text-xs text-slate-400 hover:text-slate-100 disabled:opacity-50"
                              disabled={busy !== null}
                              onClick={() => setMoving(moving === c.character_id ? null : c.character_id)}
                            >
                              Move…
                            </button>
                          )}
                          {d.can_use_tools && !c.is_main && (
                            <button
                              className="block w-full text-right text-xs text-crit/80 hover:text-crit disabled:opacity-50"
                              disabled={busy !== null}
                              onClick={() => {
                                if (
                                  window.confirm(
                                    `Remove ${c.character_name} from this account? CCP is told to end its ESI access, and what Sovrel stored for it is deleted. Background-check findings are kept for their retention period. The pilot can add it again by signing in with it.`,
                                  )
                                )
                                  void act(`rm-char-${c.character_id}`, () => apiSend("DELETE", `${base}/characters/${c.character_id}`), `${c.character_name} removed.`);
                              }}
                            >
                              Remove
                            </button>
                          )}
                          {moving === c.character_id && (
                            <div className="w-64 pt-1 text-left">
                              <AccountPicker
                                exclude={d.account.id}
                                label="Move to the account of…"
                                onPick={(a) => {
                                  if (window.confirm(`Move ${c.character_name} to ${a.main_name ?? "that account"}'s account? It keeps its token and data.`))
                                    void act(
                                      `move-${c.character_id}`,
                                      () => apiSend("POST", `${base}/characters/${c.character_id}/move`, { to: a.account_id }).then(() => setMoving(null)),
                                      `${c.character_name} moved.`,
                                    );
                                }}
                              />
                            </div>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </Card>

          <Card title="History">
            <AuditList entries={d.history} onAccount={(a) => navigate(`/admin/users/${a}`)} />
            {d.history_more && (
              <Link to={`/admin/audit?account=${d.account.id}`} className="mt-2 inline-block text-xs text-accent">
                Older entries in the audit log →
              </Link>
            )}
          </Card>
        </div>

        <aside className="space-y-4">
          <Card
            title="State"
            action={
              d.can_manage && (
                <button
                  className={btn}
                  disabled={busy !== null}
                  onClick={() =>
                    act("recheck", async () => {
                      const r = await apiSend<{ changed: boolean }>("POST", `${base}/recheck`);
                      setNotice(r?.changed ? "State changed." : "State checked: no change.");
                    })
                  }
                >
                  {busy === "recheck" ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />} Re-check
                </button>
              )
            }
          >
            <p className="text-sm font-semibold text-slate-100">{d.account.state_name ?? "No State"}</p>
            <p className="mt-1 text-xs text-slate-400">
              {d.account.state_override_active
                ? `Manual override${d.account.state_override_by_name ? ` by ${d.account.state_override_by_name}` : ""}${
                    d.account.state_override_at ? ` · ${new Date(d.account.state_override_at).toLocaleString()}` : ""
                  }${d.account.state_override_until ? ` · until ${new Date(d.account.state_override_until).toLocaleString()}` : ""}${
                    d.account.state_override_reason ? ` · ${d.account.state_override_reason}` : ""
                  }. Affiliation re-check keeps this until it is cleared or it expires. If they leave the organisation, a non-member override ends early; an override that forces a member State stays and is flagged.`
                : d.matched_rules.length > 0
                  ? `Automatic, because the main matches ${d.matched_rules.map(ruleText).join("; ")}.`
                  : d.account.state_is_default
                    ? "Automatic. No State's rules match the main, so this is the default State."
                    : "No rule matches the main any more. A re-check will move it."}
            </p>
            {d.can_override_state && (
              <form
                className="mt-3 space-y-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (!overrideState) return;
                  void act("override", () =>
                    apiSend("PUT", `${base}/state-override`, {
                      state_id: overrideState,
                      reason: overrideReason.trim() || null,
                      until: overrideUntil ? new Date(overrideUntil).toISOString() : null,
                    }).then(() => {
                      setOverrideReason("");
                      setOverrideUntil("");
                    }),
                  );
                }}
              >
                <select className={`${select} w-full`} value={overrideState} onChange={(e) => setOverrideState(e.target.value)} aria-label="State to force">
                  <option value="">Force a State…</option>
                  {d.states.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
                <input className={`${select} w-full`} value={overrideReason} onChange={(e) => setOverrideReason(e.target.value)} maxLength={500} placeholder="Reason (optional)" />
                <input className={`${select} w-full`} type="datetime-local" value={overrideUntil} onChange={(e) => setOverrideUntil(e.target.value)} aria-label="Override expiry" />
                <div className="flex gap-2">
                  <button className={btn} type="submit" disabled={!overrideState || busy !== null}>
                    Force State
                  </button>
                  {d.account.state_override_active && (
                    <button
                      className={btn}
                      type="button"
                      disabled={busy !== null}
                      onClick={() =>
                        act("clear-override", () => apiSend("DELETE", `${base}/state-override`), "Override cleared. State follows affiliation again.")
                      }
                    >
                      Clear override
                    </button>
                  )}
                </div>
              </form>
            )}
          </Card>

          <Card title={`Groups (${d.groups.length})`}>
            <ul className="space-y-1">
              {d.groups.map((g) => (
                <li key={g.id} className="flex items-center gap-2 text-sm text-slate-200">
                  <span className="flex-1 truncate">
                    {g.name}
                    {g.is_manager && <Shield className="ml-1 inline h-3 w-3 text-accent" aria-label="Manager" />}
                    <span className="ml-1 text-[13px] text-slate-400">
                      {g.source === "manual" ? `manual${g.added_by_name ? ` by ${g.added_by_name}` : ""}` : "automatic"}
                    </span>
                  </span>
                  <span className="text-[13px] text-slate-400">{ago(g.joined_at)}</span>
                  {d.can_manage && (
                    <button
                      className="rounded p-1 text-slate-400 hover:bg-crit/10 hover:text-crit"
                      aria-label={`Remove from ${g.name}`}
                      disabled={busy !== null}
                      onClick={() => {
                        if (window.confirm(`Remove from ${g.name}?`)) void act(`rm-${g.id}`, () => apiSend("DELETE", `${base}/groups/${g.id}`));
                      }}
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  )}
                </li>
              ))}
              {d.groups.length === 0 && <li className="text-xs text-slate-400">In no groups.</li>}
            </ul>
            {d.requests.length > 0 && (
              <p className="mt-2 text-xs text-warn">Waiting to join: {d.requests.map((r) => r.group_name).join(", ")}</p>
            )}
            {d.can_manage && d.joinable.length > 0 && (
              <div className="mt-3 flex gap-2">
                <select className={`${select} flex-1`} value={addGroup} onChange={(e) => setAddGroup(e.target.value)} aria-label="Group to add">
                  <option value="">Add to a group…</option>
                  {d.joinable.map((g) => (
                    <option key={g.id} value={g.id}>
                      {g.name}
                    </option>
                  ))}
                </select>
                <button
                  className={btn}
                  disabled={!addGroup || busy !== null}
                  onClick={() => act("add", () => apiSend("POST", `${base}/groups`, { group_id: addGroup }).then(() => setAddGroup("")))}
                >
                  <UserPlus className="h-3.5 w-3.5" /> Add
                </button>
              </div>
            )}
          </Card>

          <Card
            title="Discord"
            action={
              d.can_manage &&
              d.account.discord_id && (
                <button
                  className={btn}
                  disabled={busy !== null}
                  onClick={() => act("discord", () => apiSend("POST", `${base}/discord-sync`), "Discord sync queued.")}
                >
                  <RefreshCw className="h-3.5 w-3.5" /> Sync
                </button>
              )
            }
          >
            {d.account.discord_id ? (
              <div className="text-xs text-slate-300">
                <p className="text-sm text-slate-100">{d.account.discord_username ?? d.account.discord_id}</p>
                <p className="text-slate-400">
                  {d.account.discord_in_guild === false ? "Not on the server" : d.account.discord_in_guild ? "On the server" : "Not synced yet"} · synced{" "}
                  {ago(d.account.discord_synced_at)}
                </p>
                {d.account.discord_sync_error && (
                  <p className="mt-1 flex gap-1 text-warn">
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" /> {d.account.discord_sync_error}
                  </p>
                )}
              </div>
            ) : (
              <p className="text-xs text-slate-400">Not linked.</p>
            )}
          </Card>

          <Card title="Sign-in">
            <p className="text-xs text-slate-300">
              {d.sessions.active} active session{d.sessions.active === 1 ? "" : "s"} · last sign-in {ago(d.sessions.last_sign_in)}
            </p>
            {d.can_manage && d.sessions.active > 0 && (
              <button
                className={`${btn} mt-2`}
                disabled={busy !== null}
                onClick={() => {
                  if (window.confirm(d.is_self ? "Sign yourself out everywhere, including here?" : "Sign this pilot out on every device?"))
                    void act("signout", async () => {
                      const r = await apiSend<{ sessions: number }>("POST", `${base}/sign-out`);
                      setNotice(`Ended ${r?.sessions ?? 0} session(s).`);
                    });
                }}
              >
                <LogOut className="h-3.5 w-3.5" /> Sign out everywhere
              </button>
            )}
          </Card>

          {d.can_set_superadmin && !(d.is_self && d.account.is_superadmin) && (
            <Card title="Superadmin">
              <p className="mb-2 text-xs text-slate-400">Superadmins can do everything, including making other superadmins.</p>
              <button
                className={btn}
                disabled={busy !== null}
                onClick={() => {
                  const on = !d.account.is_superadmin;
                  if (window.confirm(on ? "Make this pilot a superadmin? They will be able to do everything." : "Remove superadmin from this pilot?"))
                    void act("super", () => apiSend("PUT", `${base}/superadmin`, { is_superadmin: on }));
                }}
              >
                <Crown className="h-3.5 w-3.5" /> {d.account.is_superadmin ? "Remove superadmin" : "Make superadmin"}
              </button>
            </Card>
          )}
          {d.can_reset_mfa && (
            <Card title="Two-step sign-in">
              <p className="mb-2 text-xs text-slate-300">
                {d.mfa.keys} passkey{d.mfa.keys === 1 ? "" : "s"} · {d.mfa.totp ? "authenticator app" : "no authenticator app"}
              </p>
              {(d.mfa.keys > 0 || d.mfa.totp) && (
                <button
                  className={btn}
                  disabled={busy !== null}
                  onClick={() => {
                    if (window.confirm("Remove every passkey and authenticator app of this pilot? Use this when they lost theirs. They add a new one after their next EVE sign-in."))
                      void act("mfa", async () => {
                        const r = await apiSend<{ keys: number; totp: number }>("POST", `${base}/mfa-reset`);
                        setNotice(`Removed ${r?.keys ?? 0} passkey(s) and ${r?.totp ?? 0} authenticator app(s).`);
                      });
                  }}
                >
                  <KeyRound className="h-3.5 w-3.5" /> Reset two-step sign-in
                </button>
              )}
            </Card>
          )}

          {d.can_use_tools && !d.is_self && (
            <Card title="Suspension">
              {d.account.suspended_at ? (
                <>
                  <p className="text-xs text-slate-300">
                    Suspended {new Date(d.account.suspended_at).toLocaleString()}
                    {d.account.suspended_by_name ? ` by ${d.account.suspended_by_name}` : ""}
                    {d.account.suspended_until ? `, until ${new Date(d.account.suspended_until).toLocaleString()}` : ", until lifted"}.
                  </p>
                  {d.account.suspended_reason && <p className="mt-1 text-xs text-slate-400">{d.account.suspended_reason}</p>}
                  <button
                    className={`${btn} mt-2`}
                    disabled={busy !== null}
                    onClick={() => act("lift", () => apiSend("DELETE", `${base}/suspension`), "Suspension lifted. They can sign in again.")}
                  >
                    Lift suspension
                  </button>
                </>
              ) : (
                <form
                  className="space-y-2"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (!suspendReason.trim()) return;
                    if (!window.confirm("Suspend this pilot? They are signed out, can't sign in, and lose their Discord roles. Their characters, groups and data stay.")) return;
                    void act(
                      "suspend",
                      () =>
                        apiSend("PUT", `${base}/suspension`, {
                          reason: suspendReason.trim(),
                          until: suspendUntil ? new Date(suspendUntil).toISOString() : null,
                        }).then(() => {
                          setSuspendReason("");
                          setSuspendUntil("");
                        }),
                      "Suspended.",
                    );
                  }}
                >
                  <p className="text-xs text-slate-400">Blocks sign-in and Discord roles for a while. Nothing is deleted, and lifting it restores everything.</p>
                  <input className={fieldClass} value={suspendReason} onChange={(e) => setSuspendReason(e.target.value)} maxLength={2000} placeholder="Reason" />
                  <input className={fieldClass} type="datetime-local" value={suspendUntil} onChange={(e) => setSuspendUntil(e.target.value)} aria-label="Suspended until (empty: until lifted)" />
                  <button className={btn} type="submit" disabled={!suspendReason.trim() || busy !== null}>
                    <Ban className="h-3.5 w-3.5" /> Suspend
                  </button>
                </form>
              )}
            </Card>
          )}

          {d.can_use_tools && !d.is_self && (
            <Card title="Merge or delete">
              <p className="mb-2 text-xs text-slate-400">
                Merge when one person ended up with two accounts: this account's characters, groups, applications and the rest move to the other one, and this one is deleted. The audit log keeps its entries under this account's ID.
              </p>
              {!d.account.is_superadmin &&
                (merging ? (
                  <AccountPicker
                    exclude={d.account.id}
                    label="Merge into the account of…"
                    onPick={(a) => {
                      if (!typed("MERGE", `Merge this account into ${a.main_name ?? "that account"}'s? This account is deleted afterwards.`)) return;
                      void act("merge", async () => {
                        await apiSend("POST", `${base}/merge`, { into: a.account_id, confirm: "MERGE" });
                        navigate(`/admin/users/${a.account_id}`);
                      });
                    }}
                  />
                ) : (
                  <button className={btn} disabled={busy !== null} onClick={() => setMerging(true)}>
                    <Merge className="h-3.5 w-3.5" /> Merge into another account…
                  </button>
                ))}
              <button
                className={`${btn} mt-3 border-crit/40 text-crit hover:bg-crit/10`}
                disabled={busy !== null}
                onClick={() => {
                  if (
                    !typed(
                      "DELETE",
                      "Delete this account? CCP is told to end every character's ESI access, Discord roles are taken away, and everything Sovrel stored for it is deleted. The audit log keeps its entries without names. This can't be undone.",
                    )
                  )
                    return;
                  void act("delete", async () => {
                    await apiSend("POST", `${base}/delete`, { confirm: "DELETE" });
                    navigate("/admin/users");
                  });
                }}
              >
                <Trash2 className="h-3.5 w-3.5" /> Delete account
              </button>
            </Card>
          )}
        </aside>
      </div>
    </div>
  );
}
