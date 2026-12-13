// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useMemo, useState } from "react";
import { ChevronLeft, ChevronRight, Search } from "lucide-react";
import { useT } from "../i18n";

/** Every list that can grow shows at most this many rows at a time. */
export const PAGE_SIZE = 50;

/** Page sizes the blacklist and audit log accept. Anything else is rejected by the API. */
export const PAGE_SIZES = [25, 50, 100] as const;
export type PageSize = (typeof PAGE_SIZES)[number];

export function isPageSize(n: number): n is PageSize {
  return (PAGE_SIZES as readonly number[]).includes(n);
}

/**
 * Splits `items` into pages of PAGE_SIZE. Goes back to the first page when
 * `resetKey` changes (a new search or filter), and clamps when the list shrinks.
 */
export function usePaged<T>(items: T[], resetKey: unknown = null) {
  const [page, setPage] = useState(0);
  const pages = Math.max(1, Math.ceil(items.length / PAGE_SIZE));

  useEffect(() => setPage(0), [resetKey]);
  const current = Math.min(page, pages - 1);

  const rows = useMemo(() => items.slice(current * PAGE_SIZE, (current + 1) * PAGE_SIZE), [items, current]);
  return {
    rows,
    pager: { page: current, pages, total: items.length, setPage },
  };
}

export function Pager({ page, pages, total, setPage }: { page: number; pages: number; total: number; setPage: (p: number) => void }) {
  if (pages <= 1) return null;
  const from = page * PAGE_SIZE + 1;
  const to = Math.min(total, (page + 1) * PAGE_SIZE);
  const btn = "rounded-lg p-1.5 text-slate-400 hover:bg-raised hover:text-slate-100 disabled:opacity-30 disabled:hover:bg-transparent";
  return (
    <nav className="mt-3 flex items-center justify-end gap-2 text-xs text-slate-400" aria-label="Pages">
      <span className="font-mono-tabular">
        {from}–{to} of {total}
      </span>
      <button className={btn} onClick={() => setPage(page - 1)} disabled={page === 0} aria-label="Previous page">
        <ChevronLeft className="h-4 w-4" />
      </button>
      <span className="font-mono-tabular">
        {page + 1} / {pages}
      </span>
      <button className={btn} onClick={() => setPage(page + 1)} disabled={page >= pages - 1} aria-label="Next page">
        <ChevronRight className="h-4 w-4" />
      </button>
    </nav>
  );
}

/**
 * Server-side pager: total count, page size, previous and next. No infinite scroll.
 * Buttons are real `<button>`s so they take keyboard focus.
 */
export function Pagination({
  offset,
  limit,
  total,
  onOffset,
  onLimit,
  label = "Pages",
}: {
  offset: number;
  limit: number;
  total: number;
  onOffset: (offset: number) => void;
  onLimit: (limit: PageSize) => void;
  label?: string;
}) {
  const { t } = useT();
  const from = total === 0 ? 0 : offset + 1;
  const to = Math.min(total, offset + limit);
  const btn =
    "rounded-lg p-1.5 text-slate-400 hover:bg-raised hover:text-slate-100 disabled:opacity-30 disabled:hover:bg-transparent";
  return (
    <nav className="mt-3 flex flex-wrap items-center justify-end gap-3 text-sm text-slate-400" aria-label={label}>
      <label className="flex items-center gap-1.5">
        {t("table.pageSize")}
        <select
          value={limit}
          onChange={(e) => {
            const n = Number(e.target.value);
            if (isPageSize(n)) onLimit(n);
          }}
          className="rounded-lg border border-line bg-canvas px-2 py-1 text-sm text-slate-200"
        >
          {PAGE_SIZES.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>
      </label>
      <span className="font-mono-tabular">{t("table.range", { from, to, total })}</span>
      <button type="button" className={btn} onClick={() => onOffset(Math.max(0, offset - limit))} disabled={offset === 0} aria-label={t("table.prev")}>
        <ChevronLeft className="h-4 w-4" />
      </button>
      <button
        type="button"
        className={btn}
        onClick={() => onOffset(offset + limit)}
        disabled={offset + limit >= total}
        aria-label={t("table.next")}
      >
        <ChevronRight className="h-4 w-4" />
      </button>
    </nav>
  );
}

/** Clickable column heading. `aria-sort` tells assistive tech which way the column is ordered. */
export function SortHeader({
  label,
  column,
  sort,
  dir,
  onSort,
  align = "left",
}: {
  label: string;
  column: string;
  sort: string;
  dir: "asc" | "desc";
  onSort: (column: string) => void;
  align?: "left" | "right";
}) {
  const { t } = useT();
  const active = sort === column;
  return (
    <th className={`py-2 pr-3 text-[13px] font-semibold tracking-wide text-slate-400 uppercase ${align === "right" ? "text-right" : "text-left"}`} aria-sort={active ? (dir === "asc" ? "ascending" : "descending") : "none"}>
      <button
        type="button"
        className={`inline-flex items-center gap-1 hover:text-slate-100 ${align === "right" ? "ml-auto" : ""}`}
        onClick={() => onSort(column)}
        aria-label={t("table.sort", { column: label })}
      >
        {label}
        {active && <span aria-hidden="true">{dir === "asc" ? "↑" : "↓"}</span>}
      </button>
    </th>
  );
}

/** Small search box used above paged lists. */
export function ListSearch({
  value,
  onChange,
  placeholder,
  className = "w-56",
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder: string;
  className?: string;
}) {
  return (
    <label className="relative block">
      <Search className="pointer-events-none absolute top-2 left-2.5 h-3.5 w-3.5 text-slate-400" />
      <input
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label={placeholder}
        className={`${className} rounded-lg border border-line bg-canvas py-1.5 pr-3 pl-8 text-sm text-slate-200 placeholder:text-slate-400`}
      />
    </label>
  );
}
