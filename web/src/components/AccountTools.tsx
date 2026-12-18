// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// Account tools on Admin → Users (crates/core-api/src/account_tools.rs): move a character,
// merge two accounts, delete an account, suspend one, reset its MFA.

import { useEffect, useState } from "react";
import { apiGet } from "../lib/api";

const field = "w-full rounded-lg border border-line bg-canvas px-3 py-1.5 text-sm text-slate-200";

interface Found {
  account_id: string;
  main_name: string | null;
  characters: number;
}

/** Search accounts by any character's name and pick one (not `exclude`). */
export function AccountPicker({ exclude, label, onPick }: { exclude: string; label: string; onPick: (a: Found) => void }) {
  const [q, setQ] = useState("");
  const [found, setFound] = useState<Found[]>([]);
  useEffect(() => {
    const term = q.trim();
    if (term.length < 3) {
      setFound([]);
      return;
    }
    const t = setTimeout(() => {
      apiGet<{ accounts: Found[] }>(`/api/v1/admin/users?q=${encodeURIComponent(term)}`)
        .then((r) => setFound(r.accounts.filter((a) => a.account_id !== exclude).slice(0, 8)))
        .catch(() => setFound([]));
    }, 250);
    return () => clearTimeout(t);
  }, [q, exclude]);
  return (
    <div className="space-y-1">
      <input className={field} value={q} onChange={(e) => setQ(e.target.value)} placeholder={label} aria-label={label} />
      {found.length > 0 && (
        <ul className="divide-y divide-slate-800/60 rounded-lg border border-line">
          {found.map((a) => (
            <li key={a.account_id}>
              <button type="button" className="w-full px-3 py-1.5 text-left text-xs text-slate-200 hover:bg-raised" onClick={() => onPick(a)}>
                {a.main_name ?? "No characters"} <span className="text-slate-400">· {a.characters} character{a.characters === 1 ? "" : "s"}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {q.trim().length >= 3 && found.length === 0 && <p className="text-[13px] text-slate-400">No other account has a character by that name.</p>}
    </div>
  );
}

/** Reads a typed confirmation word. */
export function typed(word: string, what: string): boolean {
  const answer = window.prompt(`${what}\n\nType ${word} to confirm.`);
  return answer?.trim() === word;
}

export const fieldClass = field;
