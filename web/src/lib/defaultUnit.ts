// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

/** Last corporation page the pilot opened, per screen. The server picks the main corp. */
const key = (page: string) => `sovrel.unit.${page}`;

export function rememberedUnit(page: string): string | null {
  try {
    return localStorage.getItem(key(page));
  } catch {
    return null;
  }
}

export function rememberUnit(page: string, id: string) {
  try {
    localStorage.setItem(key(page), id);
  } catch {
    // Private mode: the choice lasts for this visit only.
  }
}

/**
 * Which page to open. A unit in the address wins, then the last choice on this screen,
 * then the organisation's main corporation, then the first page they lead.
 */
export function preferredUnit(
  leads: { id: string }[],
  page: string,
  mainId: string | null,
  urlUnit: string | null,
): string | null {
  if (urlUnit && leads.some((u) => u.id === urlUnit)) return urlUnit;
  const saved = rememberedUnit(page);
  if (saved && leads.some((u) => u.id === saved)) return saved;
  if (mainId && leads.some((u) => u.id === mainId)) return mainId;
  return leads[0]?.id ?? null;
}
