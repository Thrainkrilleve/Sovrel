// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

/**
 * Admin → Add-ons (docs/design/addons.md): install an add-on from a package file or an address,
 * review what it asks for, then turn it off or on, watch its jobs, read its log, or remove it.
 */

import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, Check, Clock, FileText, Link2, Play, Power, ShieldCheck, ShieldAlert, Trash2, Upload, X } from "lucide-react";
import { ApiError, apiGet, apiSend, errorMessage } from "../lib/api";
import { ListSkeleton } from "../components/Skeleton";
import { ADDONS_CHANGED } from "../lib/addonPages";

/* Mirrors crates/core-api/src/addons/mod.rs */
interface Capability {
  text: string;
  active: boolean;
}
interface Addon {
  id: string;
  slug: string;
  name: string;
  version: string;
  description: string | null;
  author: string | null;
  homepage: string | null;
  status: "enabled" | "disabled" | "uninstalled";
  fingerprint: string | null;
  capabilities: Capability[];
  used_bytes: number;
  quota_bytes: number;
  jobs: Job[];
  discord: boolean;
  discord_set: boolean;
  fleets: boolean;
  fleet_pages: { limited: boolean; pages: string[] } | null;
  usage: Usage;
  installed_at: string;
  updated_at: string;
  uninstalled_at: string | null;
}
/* Mirrors crates/core-api/src/addons/usage.rs: the last 7 days */
interface Usage {
  fleet_reads: number;
  pap_rows: number;
  page_reads: number;
  structure_rows: number;
  audit_entries: number;
}
/* Mirrors crates/core-api/src/addons/fleets.rs */
interface PageChoice {
  id: string;
  kind: "coalition" | "alliance" | "corporation";
  name: string;
  parent_id: string | null;
}
/* Mirrors crates/core-api/src/addons/schedule.rs */
interface Job {
  name: string;
  every_secs: number;
  next_run_at: string;
  last_run_at: string | null;
  last_ok_at: string | null;
  last_error: string | null;
  failures: number;
  paused: boolean;
  running: boolean;
}
interface Review {
  upload_id: string;
  slug: string;
  name: string;
  version: string;
  description: string | null;
  author: string | null;
  homepage: string | null;
  signature: "valid" | "unsigned" | "invalid";
  fingerprint: string | null;
  key: "new" | "same" | "changed" | "unsigned";
  installed_version: string | null;
  ui_files: number;
  capabilities: Capability[];
  added: string[];
  removed: string[];
  problems: { text: string; blocking: boolean }[];
  source: string | null;
}
interface LogLine {
  at: string;
  level: "debug" | "info" | "warn" | "error";
  line: string;
}

/** Its README lists Sovrel's own add-ons and how to install them. */
const OWN_ADDONS = "https://github.com/Thrainkrilleve/Sovrel/tree/main/addons#readme";

const card = "rounded-xl border border-line bg-surface p-5";
const primaryBtn =
  "inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-xs font-semibold text-canvas hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-40";
const ghostBtn =
  "inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-xs text-slate-200 hover:border-slate-600 disabled:opacity-40";
const label = "mb-2 block text-[13px] font-semibold tracking-wide text-slate-400 uppercase";
const when = (s: string) => new Date(s).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
const every = (secs: number) => {
  const [n, unit] = secs % 86400 === 0 ? [secs / 86400, "day"] : secs % 3600 === 0 ? [secs / 3600, "hour"] : [secs / 60, "minute"];
  return n === 1 ? `every ${unit}` : `every ${n} ${unit}s`;
};
const size = (b: number) => (b < 1024 * 1024 ? `${Math.ceil(b / 1024)} KB` : `${(b / 1024 / 1024).toFixed(1)} MB`);

function Capabilities({ items }: { items: Capability[] }) {
  return (
    <ul className="space-y-1 text-sm text-slate-300">
      {items.map((c) => (
        <li key={c.text} className="flex items-start gap-2">
          <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-400" />
          <span>
            {c.text}
            {!c.active && <span className="ml-2 rounded bg-slate-800 px-1.5 py-0.5 text-[13px] text-slate-400">not active yet</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}

export function AddOns() {
  const [addons, setAddons] = useState<Addon[] | null>(null);
  const [review, setReview] = useState<Review | null>(null);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    apiGet<Addon[]>("/api/v1/admin/addons")
      .then((a) => {
        setAddons(a);
        // The menu's add-on pages follow what was just installed, turned off or removed.
        window.dispatchEvent(new Event(ADDONS_CHANGED));
      })
      .catch((e) => setError(errorMessage(e)));
  }, []);
  useEffect(load, [load]);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const upload = (file: File) =>
    run(async () => {
      const res = await fetch("/api/v1/admin/addons/inspect", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/octet-stream" },
        body: file,
      });
      const text = await res.text();
      if (!res.ok) throw new ApiError(res.status, text || res.statusText);
      setReview(JSON.parse(text) as Review);
    });

  const fromUrl = () =>
    run(async () => {
      const r = await apiSend<Review>("POST", "/api/v1/admin/addons/inspect-url", { url: url.trim() });
      if (r) setReview(r);
    });

  if (review)
    return (
      <ReviewPanel
        review={review}
        onDone={() => {
          setReview(null);
          setUrl("");
          load();
        }}
      />
    );

  const installed = addons?.filter((a) => a.status !== "uninstalled") ?? [];
  const removed = addons?.filter((a) => a.status === "uninstalled") ?? [];

  return (
    <div className="space-y-4">
      <h1 className="text-xl font-semibold text-slate-100">Add-ons</h1>
      <section className={`${card} space-y-3 text-sm text-slate-300`}>
        <p>
          Add-ons add features to Sovrel without rebuilding it. Each runs in a sandbox: it reaches only what it declared and you
          approve, never Sovrel's own data or files, and only the network hosts you approve. Installing shows everything it asks
          for first.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <label className={`${primaryBtn} cursor-pointer ${busy ? "pointer-events-none opacity-40" : ""}`}>
            <Upload className="h-3.5 w-3.5" /> Upload package (.sovrel-addon)
            <input
              type="file"
              accept=".sovrel-addon,application/zip"
              className="hidden"
              disabled={busy}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void upload(f);
                e.target.value = "";
              }}
            />
          </label>
          <span className="text-xs text-slate-400">or</span>
          <input
            className="min-w-64 flex-1 rounded-lg border border-line bg-canvas px-2.5 py-1.5 text-sm text-slate-100"
            placeholder="https://github.com/…"
            aria-label="Link to the add-on"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && url.trim() && void fromUrl()}
          />
          <button className={ghostBtn} disabled={busy || !url.trim()} onClick={() => void fromUrl()}>
            <Link2 className="h-3.5 w-3.5" /> Read from link
          </button>
        </div>
        <p className="text-xs text-slate-400">
          Paste the add-on's GitHub page, one of its releases, or a direct link to its .sovrel-addon file. Sovrel's own add-ons are
          on{" "}
          <a className="text-accent hover:underline" href={OWN_ADDONS} target="_blank" rel="noreferrer noopener">
            GitHub
          </a>
          , each with a link to paste here.
        </p>
        {busy && <p className="text-xs text-slate-400">Checking the package…</p>}
        {error && <p className="text-sm text-crit">{error}</p>}
      </section>

      {addons === null ? (
        <ListSkeleton />
      ) : installed.length === 0 ? (
        <p className="text-sm text-slate-400">No add-ons installed.</p>
      ) : (
        installed.map((a) => <AddonCard key={a.id} addon={a} onChanged={load} />)
      )}

      {removed.length > 0 && (
        <section className={card}>
          <span className={label}>Removed, data kept for 30 days</span>
          <ul className="space-y-2 text-sm text-slate-300">
            {removed.map((a) => (
              <RemovedRow key={a.id} addon={a} onChanged={load} />
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

function AddonCard({ addon: a, onChanged }: { addon: Addon; onChanged: () => void }) {
  const [logs, setLogs] = useState<LogLine[] | null>(null);
  const [removing, setRemoving] = useState(false);
  const [deleteData, setDeleteData] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const on = a.status === "enabled";

  const act = async (f: () => Promise<unknown>) => {
    setError(null);
    try {
      await f();
      onChanged();
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  const toggleLogs = () => {
    if (logs) return setLogs(null);
    apiGet<LogLine[]>(`/api/v1/admin/addons/${encodeURIComponent(a.slug)}/logs`)
      .then(setLogs)
      .catch((e) => setError(errorMessage(e)));
  };

  return (
    <section className={`${card} space-y-3`}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold text-slate-100">
            {a.name} <span className="text-xs font-normal text-slate-400">{a.version}</span>
            {!on && <span className="ml-2 rounded bg-slate-800 px-1.5 py-0.5 text-[13px] text-slate-400">Off</span>}
          </h2>
          <p className="text-xs text-slate-400">
            {a.slug}
            {a.author && <> · {a.author}</>}
            {a.homepage && (
              <>
                {" "}
                ·{" "}
                <a className="text-accent hover:underline" href={a.homepage} target="_blank" rel="noreferrer noopener">
                  homepage
                </a>
              </>
            )}
            {" · "}
            {a.fingerprint ? <>signed by {a.fingerprint}</> : <span className="text-warn">unsigned</span>}
          </p>
          {a.description && <p className="mt-1 text-sm text-slate-300">{a.description}</p>}
        </div>
        <div className="flex flex-wrap gap-2">
          <button className={ghostBtn} onClick={toggleLogs}>
            <FileText className="h-3.5 w-3.5" /> {logs ? "Hide log" : "Log"}
          </button>
          <button
            className={ghostBtn}
            onClick={() => void act(() => apiSend("PUT", `/api/v1/admin/addons/${encodeURIComponent(a.slug)}/status`, { enabled: !on }))}
          >
            <Power className="h-3.5 w-3.5" /> {on ? "Turn off" : "Turn on"}
          </button>
          <button className={ghostBtn} onClick={() => setRemoving(true)}>
            <Trash2 className="h-3.5 w-3.5" /> Remove
          </button>
        </div>
      </div>
      <Capabilities items={a.capabilities} />
      {a.jobs.length > 0 && <Jobs slug={a.slug} jobs={a.jobs} on={on} act={act} />}
      {a.discord && <DiscordChannel slug={a.slug} set={a.discord_set} act={act} />}
      {a.fleets && a.fleet_pages && <FleetPages slug={a.slug} chosen={a.fleet_pages} act={act} />}
      <UsageLine usage={a.usage} />
      <p className="text-xs text-slate-400">
        Storage: {size(a.used_bytes)} of {size(a.quota_bytes)} · installed {when(a.installed_at)} · updated {when(a.updated_at)}
      </p>
      {removing && (
        <div className="space-y-2 rounded-lg border border-crit/40 bg-crit/10 p-3 text-sm text-slate-200">
          <p>
            Remove {a.name}? Its API stops answering and its permissions leave Access Control. Its data is kept for 30 days, so
            installing it again brings it back.
          </p>
          <label className="flex items-center gap-2 text-xs">
            <input type="checkbox" checked={deleteData} onChange={(e) => setDeleteData(e.target.checked)} />
            Delete its data now (can't be undone)
          </label>
          <div className="flex gap-2">
            <button
              className={`${primaryBtn} bg-crit`}
              onClick={() =>
                void act(() =>
                  apiSend("DELETE", `/api/v1/admin/addons/${encodeURIComponent(a.slug)}${deleteData ? "?delete_data=true" : ""}`),
                )
              }
            >
              <Trash2 className="h-3.5 w-3.5" /> Remove
            </button>
            <button className={ghostBtn} onClick={() => setRemoving(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
      {error && <p className="text-sm text-crit">{error}</p>}
      {logs && (
        <div className="max-h-80 overflow-auto rounded-lg border border-line bg-canvas p-2 font-mono text-[13px]">
          {logs.length === 0 ? (
            <p className="text-slate-400">Nothing logged yet.</p>
          ) : (
            logs.map((l, i) => (
              <div key={i} className="flex gap-2 whitespace-pre-wrap">
                <span className="shrink-0 text-slate-400">{when(l.at)}</span>
                <span
                  className={`w-10 shrink-0 ${
                    l.level === "error" ? "text-crit" : l.level === "warn" ? "text-warn" : "text-slate-400"
                  }`}
                >
                  {l.level}
                </span>
                <span className="text-slate-200">{l.line}</span>
              </div>
            ))
          )}
        </div>
      )}
    </section>
  );
}

function Jobs({ slug, jobs, on, act }: { slug: string; jobs: Job[]; on: boolean; act: (f: () => Promise<unknown>) => Promise<void> }) {
  return (
    <div>
      <span className={label}>Jobs</span>
      <ul className="space-y-1.5 text-sm">
        {jobs.map((j) => (
          <li key={j.name} className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <Clock className="h-3.5 w-3.5 shrink-0 text-slate-400" />
            <span className="font-medium text-slate-200">{j.name}</span>
            <span className="text-xs text-slate-400">{every(j.every_secs)}</span>
            {j.paused ? (
              <span className="rounded bg-crit/15 px-1.5 py-0.5 text-[13px] text-crit">Paused after {j.failures} errors</span>
            ) : j.running ? (
              <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[13px] text-slate-300">Running</span>
            ) : j.failures > 0 ? (
              <span className="rounded bg-warn/15 px-1.5 py-0.5 text-[13px] text-warn">
                {j.failures} {j.failures === 1 ? "error" : "errors"} in a row
              </span>
            ) : null}
            <span className="text-xs text-slate-400">
              {j.last_ok_at ? <>last ran fine {when(j.last_ok_at)}</> : j.last_run_at ? <>last ran {when(j.last_run_at)}</> : <>not run yet</>}
              {on && !j.paused && <> · next {when(j.next_run_at)}</>}
            </span>
            <button
              className={`${ghostBtn} py-0.5`}
              disabled={!on || j.running}
              title={on ? undefined : "Turn the add-on on to run its jobs"}
              onClick={() =>
                void act(() => apiSend("POST", `/api/v1/admin/addons/${encodeURIComponent(slug)}/jobs/${encodeURIComponent(j.name)}/run`))
              }
            >
              <Play className="h-3 w-3" /> {j.paused ? "Resume" : "Run now"}
            </button>
            {j.last_error && <p className="w-full pl-5 text-xs text-crit">{j.last_error}</p>}
          </li>
        ))}
      </ul>
    </div>
  );
}

function DiscordChannel({ slug, set, act }: { slug: string; set: boolean; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const [url, setUrl] = useState("");
  const save = (value: string | null) =>
    void act(async () => {
      await apiSend("PUT", `/api/v1/admin/addons/${encodeURIComponent(slug)}/discord`, { url: value });
      setUrl("");
    });
  return (
    <div>
      <span className={label}>Discord channel</span>
      <p className="mb-2 text-xs text-slate-400">
        {set
          ? "Set. It posts there as its own name, with mentions off. Paste a new webhook to move it."
          : "Not set: its posts are refused. Paste a webhook from the channel's Integrations → Webhooks."}
      </p>
      <div className="flex flex-wrap gap-2">
        <input
          className="min-w-64 flex-1 rounded-lg border border-line bg-canvas px-2.5 py-1.5 text-sm text-slate-100"
          placeholder="https://discord.com/api/webhooks/…"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
        />
        <button className={ghostBtn} disabled={!url.trim()} onClick={() => save(url.trim())}>
          Save
        </button>
        {set && (
          <button className={ghostBtn} onClick={() => save(null)}>
            Clear
          </button>
        )}
      </div>
    </div>
  );
}

function FleetPages({
  slug,
  chosen,
  act,
}: {
  slug: string;
  chosen: { limited: boolean; pages: string[] };
  act: (f: () => Promise<unknown>) => Promise<void>;
}) {
  const [editing, setEditing] = useState(false);
  const [pages, setPages] = useState<PageChoice[] | null>(null);
  const [limited, setLimited] = useState(chosen.limited);
  const [picked, setPicked] = useState<Set<string>>(new Set(chosen.pages));
  const [error, setError] = useState<string | null>(null);
  const names = new Map((pages ?? []).map((p) => [p.id, p.name]));
  const open = () => {
    setEditing(true);
    setLimited(chosen.limited);
    setPicked(new Set(chosen.pages));
    apiGet<PageChoice[]>("/api/v1/admin/addons/pages")
      .then(setPages)
      .catch((e: unknown) => setError(errorMessage(e)));
  };
  const toggle = (id: string) =>
    setPicked((old) => {
      const next = new Set(old);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const save = () =>
    void act(async () => {
      await apiSend("PUT", `/api/v1/admin/addons/${encodeURIComponent(slug)}/fleet-pages`, {
        pages: limited ? [...picked] : null,
      });
      setEditing(false);
    });
  return (
    <div>
      <span className={label}>Fleets it reads</span>
      {!editing ? (
        <div className="flex flex-wrap items-center gap-2 text-sm text-slate-300">
          <span>
            {!chosen.limited
              ? "Every page's fleets."
              : chosen.pages.length === 0
                ? "None: the pages chosen for it are gone. Choose again."
                : `Only ${chosen.pages.length === 1 ? "1 page" : `${chosen.pages.length} pages`} and the pages under them.`}
          </span>
          <button className={`${ghostBtn} py-0.5`} onClick={open}>
            Change
          </button>
        </div>
      ) : (
        <div className="space-y-2 text-sm text-slate-200">
          <label className="flex items-center gap-2">
            <input type="radio" checked={!limited} onChange={() => setLimited(false)} />
            Every page's fleets (needs your passkey)
          </label>
          <label className="flex items-center gap-2">
            <input type="radio" checked={limited} onChange={() => setLimited(true)} />
            Only the pages I tick, and the pages under them
          </label>
          {limited && (
            <div className="max-h-56 space-y-1 overflow-auto rounded-lg border border-line bg-canvas p-2">
              {pages === null ? (
                <p className="text-xs text-slate-400">Loading pages…</p>
              ) : pages.length === 0 ? (
                <p className="text-xs text-slate-400">No pages yet.</p>
              ) : (
                pages.map((p) => (
                  <label key={p.id} className="flex items-center gap-2 text-xs">
                    <input type="checkbox" checked={picked.has(p.id)} onChange={() => toggle(p.id)} />
                    <span>{p.name}</span>
                    <span className="text-slate-400">
                      {p.kind}
                      {p.parent_id && names.get(p.parent_id) ? ` in ${names.get(p.parent_id)}` : ""}
                    </span>
                  </label>
                ))
              )}
            </div>
          )}
          {error && <p className="text-xs text-crit">{error}</p>}
          <div className="flex gap-2">
            <button className={ghostBtn} disabled={limited && picked.size === 0} onClick={save}>
              Save
            </button>
            <button className={ghostBtn} onClick={() => setEditing(false)}>
              Cancel
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function UsageLine({ usage: u }: { usage: Usage }) {
  const parts = [
    u.fleet_reads > 0 && `${u.fleet_reads.toLocaleString()} fleet list reads`,
    u.pap_rows > 0 && `${u.pap_rows.toLocaleString()} PAPs read`,
    u.page_reads > 0 && `${u.page_reads.toLocaleString()} page reads`,
    u.structure_rows > 0 && `${u.structure_rows.toLocaleString()} structures read`,
    u.audit_entries > 0 && `${u.audit_entries.toLocaleString()} audit entries written`,
  ].filter(Boolean);
  if (parts.length === 0) return null;
  return <p className="text-xs text-slate-400">Last 7 days: {parts.join(" · ")}</p>;
}

function RemovedRow({ addon: a, onChanged }: { addon: Addon; onChanged: () => void }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <li className="flex flex-wrap items-center justify-between gap-2">
      <span>
        {a.name} <span className="text-xs text-slate-400">({size(a.used_bytes)} of data, removed {a.uninstalled_at && when(a.uninstalled_at)})</span>
      </span>
      <button
        className={ghostBtn}
        onClick={() =>
          apiSend("DELETE", `/api/v1/admin/addons/${encodeURIComponent(a.slug)}?delete_data=true`)
            .then(onChanged)
            .catch((e) => setError(errorMessage(e)))
        }
      >
        <Trash2 className="h-3.5 w-3.5" /> Delete data now
      </button>
      {error && <p className="w-full text-sm text-crit">{error}</p>}
    </li>
  );
}

function ReviewPanel({ review: r, onDone }: { review: Review; onDone: () => void }) {
  const [trustUnsigned, setTrustUnsigned] = useState(false);
  const [acceptKey, setAcceptKey] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const blocked = r.problems.some((p) => p.blocking);
  const ready = !blocked && (r.signature !== "unsigned" || trustUnsigned) && (r.key !== "changed" || acceptKey);
  const update = r.installed_version !== null;

  const install = async () => {
    setBusy(true);
    setError(null);
    try {
      await apiSend("POST", "/api/v1/admin/addons/install", {
        upload_id: r.upload_id,
        trust_unsigned: trustUnsigned,
        accept_new_key: acceptKey,
      });
      onDone();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      <h1 className="text-xl font-semibold text-slate-100">
        {update ? "Update" : "Install"} {r.name}
      </h1>
      <section className={`${card} space-y-4`}>
        <div className="text-sm text-slate-300">
          <p>
            <span className="font-semibold text-slate-100">{r.name}</span> {r.version}
            {update && <span className="text-slate-400"> (installed: {r.installed_version})</span>}
            {r.author && <> by {r.author}</>}
          </p>
          {r.description && <p className="mt-1">{r.description}</p>}
          {r.homepage && (
            <a className="text-xs text-accent hover:underline" href={r.homepage} target="_blank" rel="noreferrer noopener">
              {r.homepage}
            </a>
          )}
          {r.source && <p className="mt-1 text-xs break-all text-slate-400">Read from {r.source}</p>}
        </div>

        <div className="text-sm">
          {r.signature === "valid" ? (
            <p className={`flex flex-wrap items-center gap-2 ${r.key === "changed" ? "text-crit" : "text-ok"}`}>
              {r.key === "changed" ? <ShieldAlert className="h-4 w-4" /> : <ShieldCheck className="h-4 w-4" />}
              <span className="min-w-0 break-all">Signed by {r.fingerprint}</span>
              {r.key === "new" && <span className="text-slate-400">(a key Sovrel hasn't seen; it will be remembered)</span>}
              {r.key === "same" && <span className="text-slate-400">(the same key as before)</span>}
              {r.key === "changed" && <span>(a different key than before)</span>}
            </p>
          ) : r.signature === "unsigned" ? (
            <p className="flex items-center gap-2 text-warn">
              <ShieldAlert className="h-4 w-4" /> Not signed
            </p>
          ) : (
            <p className="flex items-center gap-2 text-crit">
              <ShieldAlert className="h-4 w-4" /> The signature doesn't match
            </p>
          )}
        </div>

        <div>
          <span className={label}>It asks to</span>
          <Capabilities items={r.capabilities} />
          {r.capabilities.some((c) => !c.active) && (
            <p className="mt-2 text-xs text-slate-400">
              "Not active yet" items are approved now and start working when Sovrel supports them.
            </p>
          )}
        </div>

        {update && (r.added.length > 0 || r.removed.length > 0) && (
          <div className="text-sm">
            <span className={label}>Changes from {r.installed_version}</span>
            {r.added.map((c) => (
              <p key={c} className="text-warn">
                + {c}
              </p>
            ))}
            {r.removed.map((c) => (
              <p key={c} className="text-slate-400">
                − {c}
              </p>
            ))}
          </div>
        )}

        {r.problems.length > 0 && (
          <div className="space-y-1">
            {r.problems.map((p) => (
              <p key={p.text} className={`flex items-start gap-2 text-sm ${p.blocking ? "text-crit" : "text-warn"}`}>
                {p.blocking ? <X className="mt-0.5 h-4 w-4 shrink-0" /> : <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />}
                {p.text}
              </p>
            ))}
          </div>
        )}

        {r.signature === "unsigned" && !blocked && (
          <label className="flex items-center gap-2 text-sm text-slate-200">
            <input type="checkbox" checked={trustUnsigned} onChange={(e) => setTrustUnsigned(e.target.checked)} />I trust this package
            without a signature
          </label>
        )}
        {r.key === "changed" && !blocked && (
          <label className="flex items-center gap-2 text-sm text-crit">
            <input type="checkbox" checked={acceptKey} onChange={(e) => setAcceptKey(e.target.checked)} />
            Accept the new signing key {r.fingerprint}
          </label>
        )}

        {error && <p className="text-sm text-crit">{error}</p>}
        <div className="flex gap-2">
          <button className={primaryBtn} disabled={!ready || busy} onClick={() => void install()}>
            <Check className="h-3.5 w-3.5" /> {update ? "Update" : "Install"}
          </button>
          <button className={ghostBtn} onClick={onDone}>
            Cancel
          </button>
        </div>
        <p className="text-xs text-slate-400">Installing asks you to confirm with your passkey.</p>
      </section>
    </div>
  );
}
