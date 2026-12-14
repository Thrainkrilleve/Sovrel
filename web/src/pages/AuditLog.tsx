// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { Fragment, useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { ChevronRight, X } from "lucide-react";
import { apiGet, errorMessage } from "../lib/api";
import { actionText, type AuditEntry } from "../components/AuditList";
import { ListSkeleton } from "../components/Skeleton";
import { ListSearch, Pagination, SortHeader, isPageSize, type PageSize } from "../components/Pager";
import { useT } from "../i18n";

interface AuditPage {
  entries: AuditEntry[];
  page: number;
  offset: number;
  limit: number;
  total: number;
  has_more: boolean;
  actions: string[];
}

const SORTS = ["when", "actor", "action", "target"] as const;

function when(s: string) {
  const d = new Date(s);
  return `${d.toLocaleDateString()} ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
}

/** Admin → Audit log. Filters live in the address, so a filtered view can be shared. */
export function AuditLog() {
  const { t } = useT();
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const [data, setData] = useState<AuditPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [q, setQ] = useState(params.get("q") ?? "");
  const [actorQ, setActorQ] = useState(params.get("actor_q") ?? "");
  const [open, setOpen] = useState<number | null>(null);

  const sort = SORTS.includes((params.get("sort") ?? "when") as (typeof SORTS)[number]) ? (params.get("sort") ?? "when") : "when";
  const dir = params.get("dir") === "asc" ? "asc" : "desc";
  const limit: PageSize = isPageSize(Number(params.get("limit"))) ? (Number(params.get("limit")) as PageSize) : 50;

  const set = (patch: Record<string, string | null>) => {
    const next = new URLSearchParams(params);
    for (const [k, v] of Object.entries(patch)) {
      if (v) next.set(k, v);
      else next.delete(k);
    }
    if (!("offset" in patch)) next.delete("offset");
    next.delete("page");
    setParams(next, { replace: true });
  };

  useEffect(() => {
    const handle = setTimeout(() => {
      const next = new URLSearchParams(params);
      let changed = false;
      const apply = (key: string, value: string) => {
        if ((params.get(key) ?? "") === value) return;
        changed = true;
        if (value) next.set(key, value);
        else next.delete(key);
      };
      apply("q", q.trim());
      apply("actor_q", actorQ.trim());
      if (!changed) return;
      next.delete("offset");
      next.delete("page");
      setParams(next, { replace: true });
    }, 350);
    return () => clearTimeout(handle);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q, actorQ]);

  const query = params.toString();
  useEffect(() => {
    setData(null);
    setError(null);
    const sent = new URLSearchParams(params);
    if (!sent.get("limit")) sent.set("limit", String(limit));
    if (!sent.get("sort")) sent.set("sort", sort);
    if (!sent.get("dir")) sent.set("dir", dir);
    if (sent.get("page") && !sent.get("offset")) {
      const page = Number(sent.get("page"));
      if (Number.isFinite(page) && page > 0) sent.set("offset", String(page * limit));
      sent.delete("page");
    }
    apiGet<AuditPage>(`/api/v1/admin/audit?${sent}`)
      .then(setData)
      .catch((e) => setError(errorMessage(e)));
    // query is the address; limit/sort/dir are derived from it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query]);

  const prefixes = [...new Set((data?.actions ?? []).map((a) => a.split(".")[0] + "."))];
  const account = params.get("account");
  const actor = params.get("actor");
  const onSort = (column: string) => set({ sort: column, dir: sort === column && dir === "desc" ? "asc" : "desc" });

  return (
    <div className="page-wide space-y-4">
      <header>
        <h1 className="text-xl font-bold text-slate-100">Audit log</h1>
        <p className="text-sm text-slate-400">Everything Sovrel and its admins changed, and every leader view of a pilot's data. Entries can't be edited or deleted.</p>
      </header>

      <section className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-surface p-3">
        <ListSearch value={q} onChange={setQ} placeholder={t("audit.search")} />
        <label className="flex items-center gap-1.5 text-sm text-slate-400">
          {t("audit.actor")}
          <input
            value={actorQ}
            onChange={(e) => setActorQ(e.target.value)}
            placeholder={t("audit.actorPlaceholder")}
            aria-label={t("audit.actor")}
            className="w-44 rounded-lg border border-line bg-canvas px-2.5 py-1.5 text-sm text-slate-200"
          />
        </label>
        <select
          value={params.get("action") ?? ""}
          onChange={(e) => set({ action: e.target.value || null })}
          className="rounded-lg border border-line bg-canvas px-3 py-1.5 text-sm text-slate-200"
          aria-label={t("audit.action")}
        >
          <option value="">{t("audit.everyAction")}</option>
          {prefixes.map((p) => (
            <option key={p} value={p}>
              All {p.slice(0, -1)} actions
            </option>
          ))}
          {(data?.actions ?? []).map((a) => (
            <option key={a} value={a}>
              {actionText(a)}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1.5 text-sm text-slate-400">
          {t("audit.from")}
          <input
            type="date"
            value={params.get("since")?.slice(0, 10) ?? ""}
            onChange={(e) => set({ since: e.target.value ? `${e.target.value}T00:00:00Z` : null })}
            className="rounded-lg border border-line bg-canvas px-2 py-1 text-sm text-slate-200"
          />
        </label>
        <label className="flex items-center gap-1.5 text-sm text-slate-400">
          {t("audit.until")}
          <input
            type="date"
            value={params.get("until") ? new Date(new Date(params.get("until")!).getTime() - 864e5).toISOString().slice(0, 10) : ""}
            onChange={(e) => set({ until: e.target.value ? new Date(new Date(`${e.target.value}T00:00:00Z`).getTime() + 864e5).toISOString() : null })}
            className="rounded-lg border border-line bg-canvas px-2 py-1 text-sm text-slate-200"
          />
        </label>
        {(account || actor) && (
          <span className="chip-on inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-sm">
            {account ? t("audit.aboutAccount") : t("audit.byAccount")}
            <button type="button" onClick={() => (account ? set({ account: null }) : set({ actor: null }))} aria-label={t("audit.clearAccount")}>
              <X className="h-3.5 w-3.5" />
            </button>
          </span>
        )}
      </section>

      {error && <p className="rounded-lg border border-crit/30 bg-crit/10 px-3 py-2 text-sm text-crit">{error}</p>}
      {!data && !error && <ListSkeleton />}
      {data && (
        <>
          <div className="w-full min-w-0 overflow-x-auto rounded-xl border border-line bg-surface">
            <table className="w-full min-w-[44rem] text-left text-sm">
              <thead>
                <tr className="border-b border-line">
                  <SortHeader label={t("audit.col.when")} column="when" sort={sort} dir={dir} onSort={onSort} />
                  <SortHeader label={t("audit.col.actor")} column="actor" sort={sort} dir={dir} onSort={onSort} />
                  <SortHeader label={t("audit.col.action")} column="action" sort={sort} dir={dir} onSort={onSort} />
                  <SortHeader label={t("audit.col.target")} column="target" sort={sort} dir={dir} onSort={onSort} />
                  <th className="px-3 py-2 text-left text-[13px] font-semibold tracking-wide text-slate-400 uppercase">{t("audit.col.details")}</th>
                </tr>
              </thead>
              <tbody>
                {data.entries.length === 0 && (
                  <tr>
                    <td colSpan={5} className="px-3 py-6 text-center text-slate-400">{t("audit.empty")}</td>
                  </tr>
                )}
                {data.entries.map((e) => {
                  const target = e.target_label ?? `${e.target_type} ${e.target_id.length > 12 ? `${e.target_id.slice(0, 8)}…` : e.target_id}`;
                  const expanded = open === e.id;
                  return (
                    <Fragment key={e.id}>
                      <tr className="border-b border-line/50 align-top hover:bg-raised/40">
                        <td className="px-3 py-2 whitespace-nowrap text-slate-400 tabular-nums">{when(e.created_at)}</td>
                        <td className="px-3 py-2 text-slate-200">
                          {e.actor_account_id ? (
                            <button type="button" className="hover:underline" onClick={() => navigate(`/admin/users/${e.actor_account_id}`)}>
                              {e.actor_name ?? (e.metadata?.via === "cli" ? "the server command line" : "an account")}
                            </button>
                          ) : (
                            <span className="text-slate-400">Sovrel</span>
                          )}
                        </td>
                        <td className="px-3 py-2 font-semibold text-slate-100">{actionText(e.action)}</td>
                        <td className="px-3 py-2 break-words text-slate-300">
                          {e.target_type === "account" ? (
                            <button type="button" className="hover:underline" onClick={() => navigate(`/admin/users/${e.target_id}`)}>
                              {target}
                            </button>
                          ) : (
                            target
                          )}
                        </td>
                        <td className="px-3 py-2">
                          <button
                            type="button"
                            className="inline-flex items-center gap-1 text-slate-400 hover:text-slate-100"
                            aria-expanded={expanded}
                            onClick={() => setOpen(expanded ? null : e.id)}
                          >
                            <ChevronRight className={`h-3.5 w-3.5 transition ${expanded ? "rotate-90" : ""}`} />
                            {expanded ? t("audit.hideDetails") : t("audit.showDetails")}
                          </button>
                        </td>
                      </tr>
                      {expanded && (
                        <tr className="border-b border-line/50">
                          <td colSpan={5} className="px-3 py-2">
                            <pre className="overflow-x-auto rounded-lg bg-canvas p-2 text-[13px] text-slate-300">
                              {JSON.stringify(e.metadata, null, 2)}
                              {e.client_ip && `\nIP ${e.client_ip}`}
                              {`\n${e.action} · ${e.target_type} ${e.target_id}`}
                            </pre>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
          <Pagination
            offset={data.offset ?? 0}
            limit={isPageSize(data.limit) ? data.limit : limit}
            total={data.total ?? data.entries.length}
            onOffset={(next) => set({ offset: next ? String(next) : null })}
            onLimit={(next) => set({ limit: String(next) })}
          />
        </>
      )}
    </div>
  );
}
