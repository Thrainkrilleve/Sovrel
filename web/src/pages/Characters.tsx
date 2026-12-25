// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { Fragment, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { ChevronRight, Loader2, Lock } from "lucide-react";
import { useMe, type CharacterInfo } from "../lib/me";
import { evePortrait } from "../lib/eveImages";
import { apiSend, errorMessage } from "../lib/api";
import { Disclosure, EveSignIn, useDisclosure, type GrantTarget, type ScopeCategory } from "../components/Disclosure";
import { ShareReminder } from "../components/ShareReminder";

/** Mirrors `Switched` in crates/core-api/src/scopes.rs. */
interface Switched {
  granted_scopes: string[];
  needs_sign_in: boolean;
  /** Categories switched on that still need an EVE sign-in. */
  sign_in_categories: string[];
}

const STATUS_STYLE: Record<string, string> = {
  valid: "bg-ok/15 text-ok",
  missing_scopes: "bg-warn/20 text-warn",
  revoked: "bg-crit/20 text-crit",
  owner_changed: "bg-crit/20 text-crit",
};

const STATUS_LABEL: Record<string, string> = {
  valid: "SYNCED",
  missing_scopes: "MISSING SCOPES",
  revoked: "RE-AUTH NEEDED",
  owner_changed: "OWNER CHANGED",
};

export function Characters() {
  const { state, reload } = useMe();
  const { info } = useDisclosure();
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busyMain, setBusyMain] = useState<number | null>(null);
  const [grant, setGrant] = useState<GrantTarget | null>(null);
  const [params, setParams] = useSearchParams();
  if (state.status !== "ready") return null;
  const { me } = state;
  const categories = info?.available ?? [];
  const nameOf = (id: string | null) => me.characters.find((c) => String(c.character_id) === id)?.character_name ?? "that character";
  /** "Skills & clones, Wallet" for `skills,wallet`. */
  const labelOf = (keys: string | null) =>
    (keys ?? "")
      .split(",")
      .filter(Boolean)
      .map((k) => categories.find((c) => c.key === k)?.label ?? k)
      .join(", ") || "it";
  const lost = params.get("lost") ? me.characters.find((c) => String(c.character_id) === params.get("character")) : undefined;
  const result =
    params.get("granted") && !params.get("grant_error")
    ? { ok: true, text: `${nameOf(params.get("character"))} now shares ${labelOf(params.get("granted"))}.` }
    : params.get("grant_error") === "wrong_character"
      ? { ok: false, text: `EVE signed in a different character. Nothing changed. Try again and pick ${nameOf(params.get("character"))} on EVE's page.` }
      : params.get("grant_error") === "not_granted"
        ? {
            ok: false,
            text: `${params.get("granted") ? `${nameOf(params.get("character"))} now shares ${labelOf(params.get("granted"))}. ` : ""}EVE didn't grant everything ${labelOf(params.get("category"))} needs. Try again and leave every box ticked.`,
          }
        : null;

  return (
    <div className="page-wide space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-xl font-bold text-slate-100">Characters &amp; Token Compliance</h1>
          <p className="text-xs text-slate-400">
            {me.token_health.valid_tokens}/{me.token_health.total_characters} characters fully synced
          </p>
        </div>
        <button onClick={() => setAdding(true)} className="rounded-lg bg-accent px-3.5 py-2 text-xs font-semibold text-canvas hover:brightness-110">
          + Link Alt Character
        </button>
      </div>

      {error && <p className="text-xs text-crit">{error}</p>}
      {result && (
        <p className={`flex items-center justify-between gap-3 rounded-xl border p-3 text-xs ${result.ok ? "border-ok/30 bg-ok/10 text-ok" : "border-warn/40 bg-warn/10 text-warn"}`}>
          {result.text}
          <button onClick={() => setParams({}, { replace: true })} className="text-slate-400 hover:text-slate-100" aria-label="Dismiss">
            ×
          </button>
        </p>
      )}

      {lost && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-warn/40 bg-warn/10 p-3 text-xs text-warn">
          <span>
            EVE had ended Sovrel&apos;s access to {lost.character_name}, so it no longer shares {labelOf(params.get("lost"))}. One EVE sign-in brings that
            back.
          </span>
          <EveSignIn
            policyVersion={info?.policy_version}
            fields={{ grant: params.get("lost") ?? "", character: lost.character_id }}
            className="rounded-lg bg-accent px-3 py-1 font-semibold text-canvas hover:brightness-110"
          >
            Share again
          </EveSignIn>
        </div>
      )}
      <ShareReminder info={info} />

      <div className="rounded-xl border border-line bg-surface p-4">
        <table className="w-full text-left text-sm">
          <thead>
            <tr className="border-b border-line text-[13px] uppercase text-slate-400">
              <th className="py-2 pr-3">Character</th>
              <th className="py-2 pr-3">Corporation / Alliance</th>
              <th className="py-2 pr-3">Token</th>
              <th className="py-2 pr-3">What Sovrel can read</th>
              <th className="py-2 text-right" />
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-800/60">
            {me.characters.map((c) => {
              const status = c.token_status ?? "revoked";
              const expanded = open === c.character_id;
              return (
                <Fragment key={c.character_id}>
                <tr>
                  <td className="py-2.5 pr-3">
                    {/* Same view-transition-name as the home filmstrip, so the portrait morphs between pages. */}
                    <img
                      src={evePortrait("characters", c.character_id, 64)}
                      alt=""
                      style={{ viewTransitionName: `pilot-${c.character_id}` }}
                      className="mr-2.5 inline-block h-8 w-8 rounded-lg align-middle"
                    />
                    <Link to={`/pilot/${c.character_id}`} className="font-bold text-slate-100 hover:text-accent">
                      {c.character_name}
                    </Link>
                    {c.is_main && <span className="ml-2 rounded bg-accent/15 px-1.5 py-0.5 text-[13px] font-bold text-accent">MAIN</span>}
                  </td>
                  <td className="py-2.5 pr-3 text-slate-300">
                    {c.corporation_id === 0 ? (
                      <span className="text-slate-400">syncing…</span>
                    ) : (
                      <>
                        <div>{c.corporation_name ?? <span className="font-mono-tabular text-slate-400">#{c.corporation_id}</span>}</div>
                        {c.alliance_id !== null && (
                          <div className="text-xs text-slate-400">
                            {c.alliance_name ?? <span className="font-mono-tabular">#{c.alliance_id}</span>}
                          </div>
                        )}
                        {c.faction_id !== null && (
                          <div className="text-xs text-warn/80">
                            {c.faction_name ?? <span className="font-mono-tabular">#{c.faction_id}</span>}
                          </div>
                        )}
                      </>
                    )}
                  </td>
                  <td className="py-2.5 pr-3">
                    <span className={`rounded-full px-2 py-0.5 text-[13px] font-bold ${STATUS_STYLE[status]}`}>
                      {STATUS_LABEL[status]}
                    </span>
                  </td>
                  <td className="py-2.5 pr-3 text-xs text-slate-400">
                    <button onClick={() => setOpen(expanded ? null : c.character_id)} className="inline-flex items-center gap-1 hover:text-slate-100">
                      <ChevronRight className={`h-3.5 w-3.5 transition ${expanded ? "rotate-90" : ""}`} />
                      {summary(c, categories)}
                    </button>
                    {c.missing_scopes.length > 0 && (
                      <div className="mt-0.5 text-warn/90">
                        {c.missing_scopes.length} sign-in scope{c.missing_scopes.length === 1 ? " is" : "s are"} missing. Sign in with this character again.
                      </div>
                    )}
                  </td>
                  <td className="space-x-3 py-2.5 text-right whitespace-nowrap">
                    {!c.is_main && (
                      <button
                        onClick={async () => {
                          if (!window.confirm(`Make ${c.character_name} your main? Your State, groups and home pages follow your main.`)) return;
                          setBusyMain(c.character_id);
                          try {
                            await apiSend("PUT", `/api/v1/characters/${c.character_id}/main`);
                            reload();
                          } catch (e) {
                            setError(errorMessage(e));
                          } finally {
                            setBusyMain(null);
                          }
                        }}
                        disabled={busyMain !== null}
                        className="text-xs text-slate-400 hover:text-slate-100 disabled:opacity-50"
                      >
                        {busyMain === c.character_id ? <Loader2 className="inline h-3.5 w-3.5 animate-spin" /> : "Make main"}
                      </button>
                    )}
                    {!c.is_main && (
                      <button
                        onClick={async () => {
                          if (
                            !window.confirm(
                              `Remove ${c.character_name} from your account? Sovrel asks CCP to end its access and deletes what it stored for it. You can add it again later by signing in with it.`,
                            )
                          )
                            return;
                          setBusyMain(c.character_id);
                          try {
                            await apiSend("DELETE", `/api/v1/characters/${c.character_id}`);
                            reload();
                          } catch (e) {
                            setError(errorMessage(e));
                          } finally {
                            setBusyMain(null);
                          }
                        }}
                        disabled={busyMain !== null}
                        className="text-xs text-slate-400 hover:text-crit disabled:opacity-50"
                      >
                        Remove
                      </button>
                    )}
                    {status !== "valid" && (
                      <EveSignIn
                        policyVersion={info?.policy_version}
                        fields={reconnect(c, categories)}
                        className="text-xs font-semibold text-accent hover:brightness-125"
                      >
                        Re-auth
                      </EveSignIn>
                    )}
                  </td>
                </tr>
                {expanded && (
                  <tr>
                    <td colSpan={5} className="pb-4">
                      <Switches
                        character={c}
                        categories={categories}
                        onChanged={reload}
                        onError={setError}
                        onShare={(keys) => setGrant({ characterId: c.character_id, characterName: c.character_name, categories: keys })}
                      />
                    </td>
                  </tr>
                )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>

      <p className="text-xs text-slate-400">
        Signing in shares only your identity and corporation roles. Share anything else per character, here or from the page that needs it. It stays
        shared, also with the apps and add-ons your admins connect, until you turn it off; Connected Services turns off one app or add-on. Turning a
        category off stops new collection for that character. Sovrel deletes the data it stored for that category, and leaders can no longer see it. Findings
        already made are kept for the background-check retention (7 to 365 days, 180 unless an administrator changed it), then deleted. It stays off when you
        sign in again. To remove Sovrel from your EVE account entirely, use CCP's third-party applications page.
      </p>

      {adding && <Disclosure link onClose={() => setAdding(false)} />}
      {grant && <Disclosure link={false} grant={grant} onClose={() => setGrant(null)} />}
    </div>
  );
}

/**
 * Signing in again with a character asks EVE for everything it shared before, so nothing has to be
 * shared twice. Not after it changed owner: that is a new pilot's choice.
 */
function reconnect(c: CharacterInfo, categories: ScopeCategory[]): Record<string, string | number> {
  const shared = categories.filter((cat) => !cat.required && switchState(c, cat) === "on").map((cat) => cat.key);
  if (c.token_status === "owner_changed" || shared.length === 0) return { link: 1 };
  return { grant: shared.join(","), character: c.character_id };
}

type SwitchState = "on" | "off" | "missing";

function switchState(c: CharacterInfo, cat: ScopeCategory): SwitchState {
  if (c.restricted_categories.includes(cat.key)) return "off";
  return cat.scopes.every((s) => c.granted_scopes.includes(s)) ? "on" : "missing";
}

/** "6 of 8 on", for the collapsed row. */
function summary(c: CharacterInfo, categories: ScopeCategory[]): string {
  if (categories.length === 0) return "Details";
  const on = categories.filter((cat) => switchState(c, cat) === "on").length;
  return `${on} of ${categories.length} on`;
}

function Switches({
  character,
  categories,
  onChanged,
  onError,
  onShare,
}: {
  character: CharacterInfo;
  categories: ScopeCategory[];
  onChanged: () => void;
  onError: (e: string | null) => void;
  /** Opens the screen that shares these categories for this character, in one EVE sign-in. */
  onShare: (keys: string[]) => void;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  /** Categories not shared yet that the pilot ticked: all go to EVE in one sign-in. */
  const [picked, setPicked] = useState<string[]>([]);
  const optional = categories.filter((cat) => !cat.required);
  const states = new Map(optional.map((cat) => [cat.key, switchState(character, cat)]));
  const missing = optional.filter((cat) => states.get(cat.key) === "missing").map((cat) => cat.key);
  /** In catalogue order, the order the server uses too. */
  const pickedInOrder = optional.map((cat) => cat.key).filter((k) => picked.includes(k));
  const allOn = optional.every((cat) => states.get(cat.key) === "on" || picked.includes(cat.key));
  const allOff = optional.every((cat) => states.get(cat.key) === "off");

  const togglePick = (key: string) => setPicked((prev) => (prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]));

  const set = async (cat: ScopeCategory, enabled: boolean) => {
    if (!enabled && !window.confirm(`Switch off ${cat.label} for ${character.character_name}? Sovrel stops collecting it and deletes what it stored. Leaders can no longer see it. Findings already made are kept for 7 to 365 days, then deleted.`)) return;
    setBusy(cat.key);
    onError(null);
    try {
      const res = await apiSend<Switched>("POST", `/api/v1/characters/${character.character_id}/categories/${cat.key}`, { enabled });
      onChanged();
      if (res?.needs_sign_in) setPicked((prev) => (prev.includes(cat.key) ? prev : [...prev, cat.key]));
    } catch (e) {
      onError(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  /** Every switch at once. Turning all on ends in one EVE sign-in for whatever isn't shared yet. */
  const setAll = async (enabled: boolean) => {
    if (
      !enabled &&
      !window.confirm(`Switch off everything for ${character.character_name} except identity and roles? Sovrel stops collecting it and deletes what it stored. Leaders can no longer see it. Findings already made are kept for 7 to 365 days, then deleted.`)
    )
      return;
    setBusy("all");
    onError(null);
    try {
      const res = await apiSend<Switched>("POST", `/api/v1/characters/${character.character_id}/categories`, { enabled });
      onChanged();
      if (!enabled) {
        setPicked([]);
        return;
      }
      const toShare = [...new Set([...(res?.sign_in_categories ?? []), ...missing])];
      if (toShare.length > 0) {
        setPicked(toShare);
        onShare(optional.map((cat) => cat.key).filter((k) => toShare.includes(k)));
      }
    } catch (e) {
      onError(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-2 rounded-xl border border-line bg-canvas/50 p-3">
      {optional.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-1">
          <button
            onClick={() => void setAll(true)}
            disabled={busy !== null || allOn}
            className="text-xs font-semibold text-accent hover:brightness-125 disabled:opacity-40"
          >
            Turn all on
          </button>
          <button onClick={() => void setAll(false)} disabled={busy !== null || allOff} className="text-xs text-slate-400 hover:text-slate-100 disabled:opacity-40">
            Turn all off
          </button>
          {busy === "all" && <Loader2 className="h-3.5 w-3.5 animate-spin text-slate-400" />}
          <span className="flex-1" />
          {pickedInOrder.length > 0 ? (
            <>
              <button onClick={() => setPicked([])} className="text-xs text-slate-400 hover:text-slate-100">
                Clear
              </button>
              <button
                onClick={() => onShare(pickedInOrder)}
                className="rounded-lg bg-accent px-3 py-1 text-xs font-semibold text-canvas hover:brightness-110"
              >
                Share {pickedInOrder.length} with one EVE sign-in
              </button>
            </>
          ) : (
            missing.length > 0 && <span className="text-[13px] text-slate-400">Tick what you want to share, then sign in to EVE once.</span>
          )}
        </div>
      )}
      <div className="grid gap-2 sm:grid-cols-2">
        {categories.map((cat) => {
          const st = switchState(character, cat);
          const isPicked = st === "missing" && picked.includes(cat.key);
          const on = st === "on" || isPicked;
          return (
            <div key={cat.key} className="flex items-start gap-3 rounded-lg border border-line bg-surface px-3 py-2">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2 text-sm font-semibold text-slate-100">
                  {cat.label}
                  {cat.sensitive && <span className="rounded-full bg-warn/15 px-1.5 py-0.5 text-[13px] font-semibold text-warn">Private</span>}
                </div>
                <p className="text-xs text-slate-400">{cat.description}</p>
                <p className="text-[13px] text-slate-400">Who sees it: {cat.who}</p>
                {st === "missing" && (
                  <p className={`mt-1 text-xs ${isPicked ? "text-accent" : "text-slate-400"}`}>
                    {isPicked ? "Chosen: shared at the next EVE sign-in." : "Not shared yet."}
                  </p>
                )}
              </div>
              {cat.required ? (
                <span className="flex items-center gap-1 pt-0.5 text-[13px] text-slate-400">
                  <Lock className="h-3 w-3" /> Always on
                </span>
              ) : (
                <button
                  role="switch"
                  aria-checked={on}
                  aria-label={`${cat.label} for ${character.character_name}`}
                  disabled={busy !== null}
                  onClick={() => (st === "missing" ? togglePick(cat.key) : void set(cat, st === "off"))}
                  className={`relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition ${on ? "bg-accent" : "bg-slate-700"} ${isPicked ? "opacity-70 ring-2 ring-accent/40" : ""} disabled:opacity-50`}
                >
                  {busy === cat.key ? (
                    <Loader2 className="absolute top-0.5 left-2.5 h-4 w-4 animate-spin text-white" />
                  ) : (
                    <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-white transition-all ${on ? "left-4.5" : "left-0.5"}`} />
                  )}
                </button>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
