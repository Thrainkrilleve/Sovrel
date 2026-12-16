// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { apiGet, apiSend, errorMessage } from "../lib/api";
import { evePortrait } from "../lib/eveImages";
import { hasPermission, useMe } from "../lib/me";
import { useT } from "../i18n";
import { ListSkeleton } from "../components/Skeleton";

interface Entry {
  id: string;
  character_id: number;
  character_name: string;
  corporation_id: number;
  corporation_name: string;
  portrait_url: string;
  passed_on: string;
  note: string;
  registered: boolean;
}

interface Page {
  entries: Entry[];
  can_manage: boolean;
}

interface Draft {
  mode: "mark" | "edit";
  id?: string;
  characterId: string;
  /** Shown instead of the ID when known. */
  name?: string;
  passedOn: string;
  note: string;
}

/** GET /api/v1/memorials/search */
interface Hit {
  character_id: number;
  character_name: string;
  corporation_name: string;
  registered: boolean;
  ascended: boolean;
}

const field = "w-full rounded-lg border border-line bg-canvas px-3 py-2 text-sm text-slate-100";
const quiet = "rounded-lg border border-line px-3 py-1.5 text-xs text-slate-300 hover:text-slate-100";
const primary =
  "rounded-lg bg-accent px-3 py-1.5 text-xs font-semibold text-canvas hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-40";

function today(): string {
  const d = new Date();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${m}-${day}`;
}

function formatPassed(iso: string, locale: string): string {
  const [y, m, d] = iso.slice(0, 10).split("-").map(Number);
  if (!y || !m || !d) return iso;
  return new Intl.DateTimeFormat(locale, { dateStyle: "long", timeZone: "UTC" }).format(
    new Date(Date.UTC(y, m - 1, d)),
  );
}

export function Ascended() {
  const { t, locale } = useT();
  const { state } = useMe();
  const [params, setParams] = useSearchParams();
  const [page, setPage] = useState<Page | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirm, setConfirm] = useState<Entry | null>(null);

  const ready = state.status === "ready";
  const can = ready && hasPermission(state.me, "members.memorial");

  const load = () => {
    apiGet<Page>("/api/v1/memorials")
      .then((p) => {
        setPage(p);
        setError(null);
      })
      .catch((e) => setError(errorMessage(e)));
  };

  useEffect(load, []);

  useEffect(() => {
    if (!ready) return;
    const id = params.get("mark");
    if (!id) return;
    if (can) {
      setDraft({ mode: "mark", characterId: id, name: params.get("name") ?? undefined, passedOn: today(), note: "" });
    }
    setParams({}, { replace: true });
  }, [ready, can, params, setParams]);

  if (error && !page) {
    return <div className="page rounded-xl border border-line bg-surface p-6 text-sm text-slate-300">{error}</div>;
  }
  if (!page) return <ListSkeleton />;

  return (
    <div className="page space-y-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end">
        <div className="min-w-0 flex-1">
          <h1 className="text-xl font-bold text-slate-100">{t("nav.ascended.title")}</h1>
          <p className="mt-1 max-w-xl text-xs text-slate-400">{t("ascended.intro")}</p>
        </div>
        {page.can_manage && (
          <button
            type="button"
            className={primary}
            onClick={() => setDraft({ mode: "mark", characterId: "", passedOn: today(), note: "" })}
          >
            {t("ascended.mark")}
          </button>
        )}
      </header>

      {page.entries.length === 0 ? (
        <section className="rounded-xl border border-line bg-surface px-4 py-10 text-center">
          <h2 className="text-sm font-semibold text-slate-200">{t("ascended.emptyTitle")}</h2>
          <p className="mx-auto mt-2 max-w-sm text-xs text-slate-400">{t("ascended.emptyBody")}</p>
        </section>
      ) : (
        <ul className="grid gap-3 sm:grid-cols-2">
          {page.entries.map((e) => (
            <li key={e.id}>
              <article className="flex h-full flex-col rounded-xl border border-line bg-surface p-4">
                <div className="flex gap-3">
                  <img
                    src={e.portrait_url || evePortrait("characters", e.character_id, 128)}
                    alt=""
                    className="h-14 w-14 shrink-0 rounded-full bg-canvas"
                  />
                  <div className="min-w-0">
                    <h2 className="truncate text-base font-semibold text-slate-100">{e.character_name}</h2>
                    <p className="truncate text-xs text-slate-400">
                      {e.corporation_name || `#${e.corporation_id}`}
                    </p>
                    <p className="mt-1 text-xs text-slate-300">{formatPassed(e.passed_on, locale)}</p>
                  </div>
                </div>
                {e.note && <p className="mt-3 text-sm whitespace-pre-wrap text-slate-300">{e.note}</p>}
                {page.can_manage && (
                  <div className="mt-3 flex flex-wrap gap-2">
                    <button
                      type="button"
                      className={quiet}
                      onClick={() =>
                        setDraft({
                          mode: "edit",
                          id: e.id,
                          characterId: String(e.character_id),
                          name: e.character_name,
                          passedOn: e.passed_on.slice(0, 10),
                          note: e.note,
                        })
                      }
                    >
                      {t("ascended.edit")}
                    </button>
                    <button type="button" className={quiet} onClick={() => setConfirm(e)}>
                      {t("ascended.undo")}
                    </button>
                  </div>
                )}
              </article>
            </li>
          ))}
        </ul>
      )}

      {draft && (
        <Editor
          draft={draft}
          onClose={() => setDraft(null)}
          onSaved={() => {
            setDraft(null);
            load();
          }}
        />
      )}
      {confirm && (
        <Confirm
          entry={confirm}
          onClose={() => setConfirm(null)}
          onDone={() => {
            setConfirm(null);
            load();
          }}
        />
      )}
    </div>
  );
}

function Editor({ draft, onClose, onSaved }: { draft: Draft; onClose: () => void; onSaved: () => void }) {
  const { t } = useT();
  const [picked, setPicked] = useState<Hit | null>(
    draft.characterId
      ? {
          character_id: Number(draft.characterId),
          character_name: draft.name || `#${draft.characterId}`,
          corporation_name: "",
          registered: true,
          ascended: false,
        }
      : null,
  );
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<Hit[] | null>(null);
  const [searching, setSearching] = useState(false);
  const searchGen = useRef(0);
  const [passedOn, setPassedOn] = useState(draft.passedOn);
  const [note, setNote] = useState(draft.note);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Registered pilots match any part of the name; EVE's API matches an unregistered pilot's
  // whole name only. A number is taken as a character ID, as before.
  useEffect(() => {
    if (draft.mode !== "mark" || picked) return;
    const q = query.trim();
    const gen = ++searchGen.current;
    if (/^\d+$/.test(q)) {
      setHits([{ character_id: Number(q), character_name: `#${q}`, corporation_name: "", registered: false, ascended: false }]);
      return;
    }
    if (q.length < 3) {
      setHits(null);
      return;
    }
    const timer = setTimeout(() => {
      setSearching(true);
      apiGet<Hit[]>(`/api/v1/memorials/search?q=${encodeURIComponent(q)}`)
        .then((rows) => {
          if (searchGen.current !== gen) return;
          setHits(rows);
          setError(null);
        })
        .catch((e) => {
          if (searchGen.current === gen) setError(errorMessage(e));
        })
        .finally(() => {
          if (searchGen.current === gen) setSearching(false);
        });
    }, 350);
    return () => clearTimeout(timer);
  }, [query, picked, draft.mode]);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      if (draft.mode === "mark") {
        const id = picked?.character_id ?? 0;
        if (!Number.isInteger(id) || id <= 0) {
          setError(t("ascended.pickPilot"));
          setBusy(false);
          return;
        }
        await apiSend("POST", "/api/v1/memorials", { character_id: id, passed_on: passedOn, note });
      } else {
        await apiSend("PUT", `/api/v1/memorials/${draft.id}`, { passed_on: passedOn, note });
      }
      onSaved();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 grid place-items-center overflow-y-auto bg-slate-950/80 p-4" role="dialog" aria-modal="true" aria-labelledby="ascended-editor-title">
      <form
        className="w-full max-w-md space-y-3 rounded-xl border border-line bg-surface p-4"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <h2 id="ascended-editor-title" className="text-base font-semibold text-slate-100">
          {draft.mode === "mark" ? t("ascended.dialogTitle") : t("ascended.editTitle")}
        </h2>
        {draft.mode === "mark" && !picked ? (
          <div className="text-xs text-slate-400">
            <label className="block">
              {t("ascended.pilot")}
              <input
                className={`${field} mt-1`}
                autoComplete="off"
                autoFocus
                value={query}
                placeholder={t("ascended.searchPlaceholder")}
                onChange={(e) => setQuery(e.target.value)}
                style={{ colorScheme: "dark" }}
              />
            </label>
            <span className="mt-1 block">{t("ascended.searchHint")}</span>
            {searching && <p className="mt-2 text-slate-400">{t("ascended.searching")}</p>}
            {!searching && hits && hits.length === 0 && <p className="mt-2 text-slate-300">{t("ascended.noMatch")}</p>}
            {hits && hits.length > 0 && (
              <ul className="mt-2 max-h-56 space-y-1 overflow-y-auto">
                {hits.map((h) => (
                  <li key={h.character_id}>
                    <button
                      type="button"
                      disabled={h.ascended}
                      onClick={() => {
                        setPicked(h);
                        setError(null);
                      }}
                      className="flex w-full items-center gap-2 rounded-lg border border-line px-2 py-1.5 text-left hover:border-slate-600 disabled:cursor-not-allowed disabled:opacity-50"
                    >
                      <img src={evePortrait("characters", h.character_id, 32)} alt="" className="h-6 w-6 rounded-full" />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm text-slate-100">{h.character_name}</span>
                        <span className="block truncate text-[11px] text-slate-400">
                          {h.ascended
                            ? t("ascended.alreadyListed")
                            : [h.corporation_name, h.registered ? "" : t("ascended.notRegistered")].filter(Boolean).join(" · ")}
                        </span>
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : (
          <div className="flex items-center gap-2">
            <img
              src={evePortrait("characters", picked?.character_id ?? Number(draft.characterId), 32)}
              alt=""
              className="h-8 w-8 rounded-full"
            />
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm text-slate-100">{picked?.character_name ?? draft.name ?? draft.characterId}</p>
              {draft.mode === "mark" && <p className="text-[11px] text-slate-400">{t("ascended.characterHint")}</p>}
            </div>
            {draft.mode === "mark" && (
              <button
                type="button"
                className={quiet}
                onClick={() => {
                  setPicked(null);
                  setHits(null);
                }}
              >
                {t("ascended.change")}
              </button>
            )}
          </div>
        )}
        <label className="block text-xs text-slate-400">
          {t("ascended.date")}
          <input
            type="date"
            className={`${field} mt-1`}
            value={passedOn}
            onChange={(e) => setPassedOn(e.target.value)}
            required
            style={{ colorScheme: "dark" }}
          />
        </label>
        <label className="block text-xs text-slate-400">
          {t("ascended.note")}
          <textarea
            className={`${field} mt-1`}
            rows={3}
            maxLength={500}
            value={note}
            placeholder={t("ascended.notePlaceholder")}
            onChange={(e) => setNote(e.target.value)}
          />
        </label>
        <p className="text-xs text-slate-400">{t("ascended.discord")}</p>
        {error && <p className="text-xs text-crit">{error}</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={quiet} onClick={onClose}>
            {t("ascended.cancel")}
          </button>
          <button type="submit" className={primary} disabled={busy || (draft.mode === "mark" && !picked)}>
            {busy ? t("ascended.saving") : t("ascended.save")}
          </button>
        </div>
      </form>
    </div>
  );
}

function Confirm({ entry, onClose, onDone }: { entry: Entry; onClose: () => void; onDone: () => void }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 grid place-items-center overflow-y-auto bg-slate-950/80 p-4" role="dialog" aria-modal="true" aria-labelledby="ascended-undo-title">
      <div className="w-full max-w-md space-y-3 rounded-xl border border-line bg-surface p-4">
        <h2 id="ascended-undo-title" className="text-base font-semibold text-slate-100">
          {t("ascended.undoTitle")}
        </h2>
        <p className="text-sm text-slate-200">{entry.character_name}</p>
        <p className="text-xs text-slate-400">{t("ascended.undoBody")}</p>
        {error && <p className="text-xs text-crit">{error}</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={quiet} onClick={onClose}>
            {t("ascended.cancel")}
          </button>
          <button
            type="button"
            className={primary}
            disabled={busy}
            onClick={() => {
              setBusy(true);
              setError(null);
              apiSend("DELETE", `/api/v1/memorials/${entry.id}`)
                .then(onDone)
                .catch((e) => {
                  setError(errorMessage(e));
                  setBusy(false);
                });
            }}
          >
            {t("ascended.undo")}
          </button>
        </div>
      </div>
    </div>
  );
}
