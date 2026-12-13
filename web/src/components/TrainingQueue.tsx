// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useState } from "react";
import { useT } from "../i18n";

const ROMAN = ["0", "I", "II", "III", "IV", "V"];

export interface QueueRow {
  key: string | number;
  name: string;
  level: number;
  finish: string | null;
  /** 0–100 for the skill that is training now. Null hides the bar. */
  progress: number | null;
}

/** Share of the level already trained, from skill points, else from the clock. */
export function queueProgress(q: {
  level_start_sp?: number | null;
  level_end_sp?: number | null;
  training_start_sp?: number | null;
  start_date?: string | null;
  finish_date?: string | null;
}): number | null {
  const startSp = q.level_start_sp ?? null;
  const endSp = q.level_end_sp ?? null;
  if (startSp != null && endSp != null && q.training_start_sp != null) {
    const span = endSp - startSp;
    if (span > 0) return Math.max(0, Math.min(100, ((q.training_start_sp - startSp) / span) * 100));
  }
  if (q.start_date && q.finish_date) {
    const start = new Date(q.start_date).getTime();
    const end = new Date(q.finish_date).getTime();
    if (end > start) return Math.max(0, Math.min(100, ((Date.now() - start) / (end - start)) * 100));
  }
  return null;
}

function remaining(finish: string | null): string {
  if (!finish) return "—";
  const mins = Math.round((new Date(finish).getTime() - Date.now()) / 60000);
  if (!Number.isFinite(mins)) return "—";
  if (mins <= 0) return "0 min";
  if (mins < 60) return `${mins} min`;
  if (mins < 48 * 60) return `${Math.floor(mins / 60)} h ${mins % 60} min`;
  return `${Math.floor(mins / 1440)} d ${Math.floor((mins % 1440) / 60)} h`;
}

/**
 * Skill name, level and time left in three columns. The bar sits under the skill
 * that is training. On a desktop the list grows with the queue; on a phone it
 * starts short and expands, instead of scrolling inside the card.
 */
export function TrainingQueue({
  rows,
  onPick,
}: {
  rows: QueueRow[];
  onPick?: (key: string | number) => void;
}) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const preview = 8;

  return (
    <div>
      <div className="grid grid-cols-[minmax(0,1fr)_2.75rem_6.75rem] gap-x-3 border-b border-line pb-1 text-[13px] font-semibold tracking-wide text-slate-400 uppercase">
        <span>{t("queue.skill")}</span>
        <span className="text-center">{t("queue.level")}</span>
        <span className="text-right">{t("queue.remaining")}</span>
      </div>
      <ol>
        {rows.map((row, i) => {
          const name = (
            <span className="truncate text-slate-200">{row.name}</span>
          );
          return (
            <li key={row.key} className={`border-b border-line/50 py-1.5 text-sm last:border-b-0 ${i >= preview && !open ? "max-md:hidden" : ""}`}>
              <div className="grid grid-cols-[minmax(0,1fr)_2.75rem_6.75rem] items-baseline gap-x-3">
                {onPick ? (
                  <button type="button" className="min-w-0 truncate text-left text-slate-200 hover:text-slate-50" onClick={() => onPick(row.key)}>
                    {row.name}
                  </button>
                ) : (
                  name
                )}
                <span className="text-center font-mono-tabular text-slate-300">{ROMAN[row.level] ?? row.level}</span>
                <span className="text-right font-mono-tabular text-slate-400">{remaining(row.finish)}</span>
              </div>
              {i === 0 && row.progress != null && (
                <div
                  className="mt-1.5 h-2 overflow-hidden rounded-full bg-canvas"
                  role="progressbar"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={Math.round(row.progress)}
                  aria-label={row.name}
                >
                  <div
                    className="h-full rounded-full"
                    style={{
                      width: `${Math.max(2, Math.min(100, row.progress))}%`,
                      backgroundColor: "var(--nx-accent)",
                    }}
                  />
                </div>
              )}
            </li>
          );
        })}
      </ol>
      {rows.length > preview && (
        <button type="button" className="mt-2 text-sm text-slate-300 underline-offset-2 hover:underline md:hidden" onClick={() => setOpen((v) => !v)}>
          {open ? t("queue.showLess") : t("queue.showAll", { count: rows.length })}
        </button>
      )}
    </div>
  );
}
