// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Lock, LogIn, ShieldCheck, X } from "lucide-react";
import { apiGet, errorMessage } from "../lib/api";
import { useMe } from "../lib/me";

/** Mirrors `CategoryView` / `Disclosure` in crates/core-api/src/scopes.rs. */
export interface ScopeCategory {
  key: string;
  label: string;
  description: string;
  who: string;
  sensitive: boolean;
  required: boolean;
  scopes: string[];
}
export interface AvailableCategory extends ScopeCategory {
  level: "optional" | "requested";
}

export interface DisclosureInfo {
  org_name: string | null;
  /** SITE_OPERATOR and SITE_CONTACT, set at install. */
  site_operator: string | null;
  site_contact: string | null;
  policy_version: string;
  /** What this request asks EVE for. */
  categories: ScopeCategory[];
  /** Every category the organisation hasn't turned off: what a pilot may share later. */
  available: AvailableCategory[];
  vetting: { label: string; description: string; who: string };
  report_retention_days: number;
}

/** `category`: a grant's categories, comma-separated (`skills,wallet`). `skip`: the caller already has it. */
export function useDisclosure(hrApply = false, category?: string, skip = false) {
  const [info, setInfo] = useState<DisclosureInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (skip) return;
    const query = hrApply ? "?flow=hr" : category ? `?category=${encodeURIComponent(category)}` : "";
    apiGet<DisclosureInfo>(`/api/v1/sign-in/disclosure${query}`)
      .then(setInfo)
      .catch((e) => setError(errorMessage(e)));
  }, [hrApply, category, skip]);
  return { info, error };
}

/** Sharing categories for one character with one EVE sign-in (docs/design/scope-model.md). */
export interface GrantTarget {
  characterId: number;
  characterName: string;
  categories: string[];
}

/** A button that goes straight to EVE's sign-in: nothing new to read first. */
export function EveSignIn({
  policyVersion,
  fields,
  className,
  children,
}: {
  policyVersion: string | undefined;
  fields: Record<string, string | number>;
  className: string;
  children: ReactNode;
}) {
  return (
    <form method="post" action="/sso/start" className="inline">
      {policyVersion && <input type="hidden" name="policy_version" value={policyVersion} />}
      {Object.entries(fields).map(([name, value]) => (
        <input key={name} type="hidden" name={name} value={value} />
      ))}
      <button type="submit" disabled={!policyVersion} className={className}>
        {children}
      </button>
    </form>
  );
}

/**
 * The screen pilots see before sharing something for the first time: what Sovrel will read and who
 * can see it. "Continue" posts a real form to /sso/start, which checks the Origin and the policy
 * version. A grant adds the chosen categories for one character; adding a character offers what the
 * organisation asks for and what the pilot's other characters share, in the same EVE sign-in; an HR
 * application asks for every category. Pilots switch categories off on Characters.
 */
export function Disclosure({
  link,
  onClose,
  hrApply = false,
  grant,
}: {
  link: boolean;
  onClose: () => void;
  /** HR application: the disclosure lists every category, and the form sends hr=1. */
  hrApply?: boolean;
  /** Share one or more categories for one of the account's characters, in one EVE sign-in. */
  grant?: GrantTarget;
}) {
  const grantKeys = grant?.categories.join(",");
  const { info, error } = useDisclosure(hrApply, grantKeys);
  const grantLabel = grant
    ? info && info.categories.length > 1
      ? `${info.categories.length} categories`
      : (info?.categories[0]?.label ?? "this")
    : null;
  const { state } = useMe();
  const mine = link && state.status === "ready" ? state.me.characters : [];
  /** Offered with a new character. */
  const offered = link
    ? (info?.available ?? []).filter(
        (c) => !c.required && (c.level === "requested" || mine.some((m) => c.scopes.every((s) => m.granted_scopes.includes(s)))),
      )
    : [];
  const submit =
    "inline-flex items-center gap-2 rounded-lg bg-white px-5 py-2 text-sm font-bold text-black hover:brightness-95 disabled:opacity-40";

  // Drawn on <body>: opened from inside an animated card (the rise animation's transform), a
  // fixed overlay would otherwise be laid out inside that card instead of the window.
  return createPortal(
    <div className="fixed inset-0 z-50 grid place-items-center overflow-y-auto bg-slate-950/80 p-4 backdrop-blur-sm" role="dialog" aria-modal="true" aria-labelledby="disclosure-title">
      <form method="post" action="/sso/start" className="nx-rise my-8 w-full max-w-xl rounded-xl border border-line bg-surface text-left">
        <header className="flex items-start gap-3 border-b border-line px-6 py-5">
          <span className="grid h-10 w-10 shrink-0 place-items-center rounded-xl bg-accent/12 text-accent">
            <ShieldCheck className="h-5 w-5" />
          </span>
          <div className="flex-1">
            <h2 id="disclosure-title" className="text-base font-bold text-slate-100">
              {grant
                ? `Share ${grantLabel} for ${grant.characterName}`
                : link
                  ? "Add a character"
                  : "Before you sign in"}
            </h2>
            <p className="mt-0.5 text-xs text-slate-400">
              {grant ? (
                <>
                  EVE will ask you to confirm. On EVE&apos;s page, pick <strong className="text-slate-200">{grant.characterName}</strong>; Sovrel ignores any
                  other character. What {grant.characterName} already shares stays as it is.
                  {grant.categories.length > 1 && " One EVE sign-in asks for everything listed below."}
                </>
              ) : (
                <>
                  {info?.org_name ? `${info.org_name} uses Sovrel` : "Sovrel"} to check membership and run its pages. Signing in lets it read the following for
                  the character you pick on EVE&apos;s page.
                </>
              )}
            </p>
          </div>
          <button type="button" onClick={onClose} className="rounded-lg p-1 text-slate-400 hover:text-slate-200" aria-label="Close">
            <X className="h-4 w-4" />
          </button>
        </header>

        <div className="max-h-[55vh] space-y-2 overflow-y-auto px-6 py-4">
          {error && <p className="text-xs text-crit">{error}</p>}
          {!info && !error && <p className="text-xs text-slate-400">Loading…</p>}
          {[...(info?.categories ?? []), ...offered].map((c) => (
            <div key={c.key} className="rounded-xl border border-line px-3.5 py-2.5">
              <div className="flex items-center gap-2">
                <span className="text-sm font-semibold text-slate-100">{c.label}</span>
                {c.sensitive && <span className="rounded-full bg-warn/15 px-2 py-0.5 text-[13px] font-semibold text-warn">Private</span>}
                {c.required && (
                  <span className="flex items-center gap-1 text-[13px] text-slate-400">
                    <Lock className="h-3 w-3" /> always on
                  </span>
                )}
              </div>
              <p className="text-xs text-slate-300">{c.description}</p>
              <p className="mt-0.5 text-[13px] text-slate-400">Who sees it: {c.who}</p>
            </div>
          ))}
          {info?.vetting && (
            <div className="rounded-xl border border-warn/30 bg-warn/5 px-3.5 py-2.5">
              <span className="text-sm font-semibold text-slate-100">{info.vetting.label}</span>
              <p className="text-xs text-slate-300">{info.vetting.description}</p>
              <p className="mt-0.5 text-[13px] text-slate-400">Who sees it: {info.vetting.who}</p>
            </div>
          )}
        </div>

        <footer className="space-y-3 border-t border-line px-6 py-4">
          <p className="text-xs text-slate-400">
            By continuing, you agree to the{" "}
            <a href="/privacy" target="_blank" rel="noopener" className="text-accent hover:underline">
              privacy policy (version {info?.policy_version ?? "…"})
            </a>
            . Your agreement is recorded with the time and your IP address. What you share stays shared, also with the apps and add-ons your
            admins connect, until you switch it off on <strong className="text-slate-200">Characters</strong>.
          </p>
          {info && <input type="hidden" name="policy_version" value={info.policy_version} />}
          {link && <input type="hidden" name="link" value="1" />}
          {hrApply && <input type="hidden" name="hr" value="1" />}
          {grant && (
            <>
              <input type="hidden" name="grant" value={grantKeys} />
              <input type="hidden" name="character" value={grant.characterId} />
            </>
          )}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={onClose} className="rounded-lg px-3 py-2 text-xs text-slate-300 hover:text-slate-100">
              Cancel
            </button>
            {offered.length > 0 && (
              <button type="submit" name="share" value="" className="rounded-lg border border-line px-3 py-2 text-xs text-slate-200 hover:border-slate-600">
                Just add
              </button>
            )}
            {offered.length > 0 ? (
              <button type="submit" name="share" value={offered.map((c) => c.key).join(",")} className={submit}>
                <LogIn className="h-4 w-4" /> Add and share
              </button>
            ) : (
              <button type="submit" disabled={!info} className={submit}>
                <LogIn className="h-4 w-4" /> I agree, continue to EVE Online
              </button>
            )}
          </div>
        </footer>
      </form>
    </div>,
    document.body,
  );
}
