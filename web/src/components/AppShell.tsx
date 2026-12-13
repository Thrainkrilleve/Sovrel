// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

import { useEffect, useRef, useState } from "react";
import { matchPath, NavLink, Outlet, useLocation } from "react-router-dom";
import { ChevronDown, ChevronLeft, ChevronRight, Clock, ExternalLink, LogOut, Menu, Search, SlidersHorizontal, X } from "lucide-react";
import { CommandPalette } from "./CommandPalette";
import { useNavSectionState } from "../lib/navSections";
import { useMe } from "../lib/me";
import { useAllianceAccent } from "../lib/palette";
import { SignInShowcase } from "./SignInShowcase";
import { apiSend } from "../lib/api";
import { SourceLink } from "./SourceLink";
import { MfaNag } from "./StepUp";
import { BackupNag } from "./BackupNag";
import { LanguagePicker } from "./LanguagePicker";
import { useT, type MessageKey } from "../i18n";
import { useResumeApply } from "../pages/Recruitment";
import { MenuEditor } from "./MenuEditor";
import { applyLayout, MENU_CHANGED, useAvailableMenu, useMenuLayouts, type MenuSection } from "../lib/menuLayout";
import { ListSkeleton } from "./Skeleton";

export function AppShell() {
  useResumeApply();
  const { t } = useT();
  const { state } = useMe();
  const me = state.status === "ready" ? state.me : null;
  const main = me ? (me.characters.find((c) => c.is_main) ?? me.characters[0]) : undefined;
  useAllianceAccent(main?.alliance_id, main?.corporation_id);

  const [collapsed, setCollapsed] = useState(false);
  const [compact, setCompact] = useState(() => {
    try {
      return localStorage.getItem("sovrel.density") === "compact";
    } catch {
      return false;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem("sovrel.density", compact ? "compact" : "comfortable");
    } catch {
      /* storage blocked */
    }
  }, [compact]);
  const [cmdOpen, setCmdOpen] = useState(false);
  const [drawer, setDrawer] = useState(false);
  const [narrow, setNarrow] = useState(false);
  const asideRef = useRef<HTMLElement>(null);
  const { pathname } = useLocation();
  const navSections = useNavSectionState(me?.account_id);
  const [utcTime, setUtcTime] = useState(() => new Date().toISOString().slice(11, 19));

  useEffect(() => {
    const timer = setInterval(() => setUtcTime(new Date().toISOString().slice(11, 19)), 1000);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCmdOpen((prev) => !prev);
      } else if (e.key === "Escape") {
        setDrawer(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    const mq = window.matchMedia("(max-width: 767px)");
    const apply = () => {
      setNarrow(mq.matches);
      if (!mq.matches) setDrawer(false);
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, []);

  useEffect(() => {
    setDrawer(false);
  }, [pathname]);

  useEffect(() => {
    if (drawer) asideRef.current?.focus();
  }, [drawer]);

  // The pages and apps this pilot may open, arranged by their own layout, else the org's.
  const available = useAvailableMenu();
  const layouts = useMenuLayouts(!!me);
  const menu = applyLayout(available, layouts.mine ?? layouts.default);
  const [editingMenu, setEditingMenu] = useState(false);
  const sections: MenuSection[] = [
    ...(menu.favourites.length > 0
      ? [{ id: "favourites", title: "nav.section.favourites" as MessageKey, entries: menu.favourites }]
      : []),
    ...menu.sections,
  ];

  const iconRail = collapsed && !narrow;

  if (state.status === "signed_out") {
    return <SignInShowcase ssoCancelled={new URLSearchParams(window.location.search).get("sso_error") === "cancelled"} />;
  }

  return (
    <div className={`flex h-screen flex-col overflow-hidden bg-canvas ${compact ? "density-compact" : ""}`}>
      {/* Top 54px Command Bar */}
      <header className="flex h-[54px] shrink-0 items-center justify-between gap-2 border-b border-line bg-rail px-3 sm:px-4">
        <div className="flex min-w-0 items-center gap-2 sm:gap-3">
          {me && (
            <button
              type="button"
              className="grid h-11 w-11 shrink-0 place-items-center rounded-lg text-slate-300 hover:bg-raised hover:text-slate-100 md:hidden"
              aria-expanded={drawer}
              aria-controls="app-sidebar"
              onClick={() => setDrawer((open) => !open)}
              aria-label={drawer ? t("shell.closeMenu") : t("shell.openMenu")}
            >
              {drawer ? <X className="h-5 w-5" /> : <Menu className="h-5 w-5" />}
            </button>
          )}
          <div className="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-accent text-xs font-extrabold text-canvas">
            S
          </div>
          <span className="truncate text-sm font-bold tracking-wider text-slate-100">SOVREL</span>
          <button
            onClick={() => setCollapsed((c) => !c)}
            className="ml-1 hidden rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-100 md:inline-flex"
            title={collapsed ? t("shell.expandSidebar") : t("shell.collapseSidebar")}
            aria-label={collapsed ? t("shell.expandSidebar") : t("shell.collapseSidebar")}
          >
            {collapsed ? <ChevronRight className="h-4 w-4" /> : <ChevronLeft className="h-4 w-4" />}
          </button>
        </div>

        {/* Global Cmd+K Trigger */}
        {me && (
          <button
            onClick={() => setCmdOpen(true)}
            className="hidden w-80 items-center justify-between rounded-lg border border-line bg-surface px-3 py-1.5 text-xs text-slate-400 hover:border-slate-600 hover:text-slate-200 md:flex"
          >
            <span className="flex items-center gap-2">
              <Search className="h-3.5 w-3.5" />
              {t("shell.jump")}
            </span>
            <kbd className="rounded border border-slate-700 bg-slate-800 px-1.5 py-0.5 text-[13px] text-slate-300">
              Ctrl+K
            </kbd>
          </button>
        )}

        {/* Right Telemetry Strip */}
        <div className="flex shrink-0 items-center gap-2 sm:gap-3">
          <button
            onClick={() => setCompact((d) => !d)}
            className="hidden rounded-lg border border-line bg-surface px-2.5 py-1 text-xs font-medium text-slate-300 hover:border-slate-600 md:inline-flex"
            title={t("shell.density.toggle")}
          >
            {compact ? t("shell.density.compact") : t("shell.density.comfortable")}
          </button>

          {me?.local && (
            <span className="rounded-lg border border-warn/30 bg-warn/10 px-2 py-0.5 text-xs text-warn">
              {t("shell.localAdmin", { name: me.username ?? "" })}
            </span>
          )}
          {me && !me.local && (
            <span className="hidden md:contents">
              <TokenHealthPill valid={me.token_health.valid_tokens} total={me.token_health.total_characters} />
            </span>
          )}

          <div className="font-mono-tabular hidden items-center gap-1.5 text-xs whitespace-nowrap text-slate-400 md:flex">
            <Clock className="h-3.5 w-3.5 text-slate-400" />
            {t("shell.utc", { time: utcTime })}
          </div>

          {me && !me.local && (
            <button
              type="button"
              className="hidden rounded-lg px-2 py-1 text-xs whitespace-nowrap text-slate-400 hover:bg-slate-800 hover:text-slate-100 lg:inline"
              title={t("shell.otherDevices.hint")}
              onClick={() => void apiSend("POST", "/api/v1/me/sessions/revoke-others")}
            >
              {t("shell.otherDevices")}
            </button>
          )}
          {me?.local && (
            <button
              type="button"
              className="grid h-11 w-11 place-items-center rounded-lg text-slate-400 hover:bg-slate-800 hover:text-slate-100"
              title={t("shell.signOut")}
              aria-label={t("shell.signOut")}
              onClick={() =>
                void apiSend("POST", "/api/v1/local-admin/logout").finally(() => window.location.assign("/admin-login"))
              }
            >
              <LogOut className="h-4 w-4" />
            </button>
          )}
          {me && !me.local && (
            <form method="post" action="/sso/logout">
              <button
                type="submit"
                className="grid h-11 w-11 place-items-center rounded-lg text-slate-400 hover:bg-slate-800 hover:text-slate-100"
                title={t("shell.signOut")}
                aria-label={t("shell.signOut")}
              >
                <LogOut className="h-4 w-4" />
              </button>
            </form>
          )}
        </div>
      </header>

      <div className="relative flex flex-1 overflow-hidden">
        {me && narrow && drawer && (
          <button
            type="button"
            className="absolute inset-0 z-30 bg-canvas/70 md:hidden"
            aria-label={t("shell.closeMenu")}
            onClick={() => setDrawer(false)}
          />
        )}
        {/* 220px rail; a drawer below the md breakpoint. */}
        {me && (
          <aside
            id="app-sidebar"
            ref={asideRef}
            tabIndex={-1}
            inert={narrow && !drawer ? true : undefined}
            aria-hidden={narrow && !drawer ? true : undefined}
            className={`fixed top-[54px] bottom-0 left-0 z-40 w-[220px] overflow-y-auto border-r border-line bg-rail px-3 py-4 transition-transform duration-150 motion-reduce:transition-none ${
              drawer ? "translate-x-0" : "-translate-x-full"
            } md:static md:z-auto md:translate-x-0 md:transition-none ${
              iconRail ? "md:w-14 md:px-2" : "md:w-[220px]"
            }`}
          >
            {sections.map((section) => {
              // The section holding the current page always stays open, and the icon-only
              // rail shows every item since it has no headings to click.
              const holdsCurrent = section.entries.some((e) => e.to && matchPath({ path: e.to, end: e.to === "/" }, pathname));
              const open = iconRail || holdsCurrent || navSections.isOpen(section.title);
              const listId = `nav-section-${section.id}`;
              return (
              <div key={section.id} className={open ? "mb-5" : "mb-2"}>
                {!iconRail && (
                  <button
                    type="button"
                    aria-expanded={open}
                    aria-controls={listId}
                    aria-disabled={holdsCurrent || undefined}
                    title={holdsCurrent ? t("shell.sectionHoldsCurrent") : undefined}
                    onClick={() => !holdsCurrent && navSections.toggle(section.title)}
                    className={`flex w-full items-center justify-between rounded px-2.5 pb-1.5 text-[13px] font-bold tracking-widest text-slate-400 uppercase focus-visible:ring-1 focus-visible:ring-accent focus-visible:outline-none max-md:min-h-11 ${
                      holdsCurrent ? "cursor-default" : "hover:text-slate-300"
                    }`}
                  >
                    {t(section.title)}
                    <ChevronDown
                      aria-hidden="true"
                      className={`h-3 w-3 shrink-0 transition-transform duration-150 ${open ? "" : "-rotate-90"} ${
                        holdsCurrent ? "opacity-40" : ""
                      }`}
                    />
                  </button>
                )}
                <nav id={listId} hidden={!open} className="space-y-0.5" aria-label={t(section.title)}>
                  {section.entries.map((entry) => {
                    const Icon = entry.icon;
                    const spacing = iconRail ? "justify-center px-0 max-md:px-2.5" : "px-2.5";
                    if (entry.href) {
                      return (
                        <a
                          key={entry.key}
                          href={entry.href}
                          target="_blank"
                          rel="noopener noreferrer"
                          title={iconRail ? entry.label : t("nav.appOpensNewTab")}
                          className={`group flex items-center gap-2.5 rounded-lg py-1.5 text-[13px] text-slate-400 transition-colors hover:bg-raised hover:text-slate-100 max-md:min-h-11 ${spacing}`}
                        >
                          <Icon className="h-4 w-4 shrink-0" />
                          {!iconRail && (
                            <>
                              <span className="truncate">{entry.label}</span>
                              <ExternalLink aria-hidden="true" className="ml-auto h-3 w-3 shrink-0 opacity-0 group-hover:opacity-60" />
                            </>
                          )}
                        </a>
                      );
                    }
                    return (
                      <NavLink
                        key={entry.key}
                        to={entry.to!}
                        end={entry.to === "/"}
                        viewTransition
                        title={iconRail ? entry.label : undefined}
                        aria-label={entry.label}
                        className={({ isActive }) =>
                          `flex items-center gap-2.5 rounded-lg py-1.5 text-[13px] transition-colors max-md:min-h-11 ${spacing} ${
                            isActive
                              ? "is-selected font-semibold text-slate-100"
                              : "text-slate-400 hover:bg-raised hover:text-slate-100"
                          }`
                        }
                      >
                        <Icon className="h-4 w-4 shrink-0" />
                        {!iconRail && <span className="truncate">{entry.label}</span>}
                      </NavLink>
                    );
                  })}
                </nav>
              </div>
              );
            })}
            <button
              type="button"
              onClick={() => setEditingMenu(true)}
              title={iconRail ? t("menu.customize") : undefined}
              aria-label={t("menu.customize")}
              className={`flex w-full items-center gap-2.5 rounded-lg py-1.5 text-[13px] text-slate-400 hover:bg-raised hover:text-slate-200 max-md:min-h-11 ${
                iconRail ? "justify-center px-0 max-md:px-2.5" : "px-2.5"
              }`}
            >
              <SlidersHorizontal className="h-3.5 w-3.5 shrink-0" />
              {!iconRail && <span>{t("menu.customize")}</span>}
            </button>
          </aside>
        )}

        {/* Primary Workspace */}
        <main className="min-w-0 flex-1 overflow-y-auto p-4 md:p-6">
          {me && <MfaNag />}
          {me && <BackupNag />}
          <SessionGate />
        </main>
      </div>

      {me && <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} />}
      {me && editingMenu && (
        <MenuEditor
          title={t("menu.title")}
          intro={t("menu.intro")}
          available={available}
          initial={layouts.mine ?? layouts.default}
          resetLabel={t("menu.reset")}
          onSave={async (layout) => {
            await apiSend("PUT", "/api/v1/me/menu", layout);
            window.dispatchEvent(new Event(MENU_CHANGED));
          }}
          onReset={async () => {
            await apiSend("DELETE", "/api/v1/me/menu");
            window.dispatchEvent(new Event(MENU_CHANGED));
          }}
          onClose={() => setEditingMenu(false)}
        />
      )}

      <footer className="flex shrink-0 items-center justify-between gap-4 border-t border-line bg-rail px-4 py-1 text-[13px] text-slate-400">
        <p className="min-w-0 truncate">
          {t("shell.trademark")}
        </p>
        <div className="flex shrink-0 items-center gap-3">
          <LanguagePicker />
          <SourceLink className="hover:text-slate-300" />
        </div>
      </footer>
    </div>
  );
}

function TokenHealthPill({ valid, total }: { valid: number; total: number }) {
  const { t } = useT();
  const attention = total - valid;
  const healthy = attention === 0;
  return (
    <NavLink
      to="/characters"
      viewTransition
      // Stay on the client router. A document prefetch of this href is sent with no
      // session cookie, and Cloudflare answers that with 503.
      prefetch="none"
      discover="none"
      className={`flex items-center gap-2 rounded-full border px-3 py-1 text-xs font-semibold whitespace-nowrap ${
        healthy
          ? "border-ok/35 bg-ok/10 text-ok"
          : "border-warn/40 bg-warn/15 text-warn"
      }`}
    >
      <span
        className={`h-2 w-2 rounded-full ${
          healthy ? "bg-ok shadow-[0_0_8px_var(--color-ok)]" : "bg-warn shadow-[0_0_8px_var(--color-warn)]"
        }`}
      />
      <span>
        {healthy ? t("shell.tokens.synced", { valid, total }) : t("shell.tokens.reauth", { count: attention })}
      </span>
    </NavLink>
  );
}

/** Renders the routed page only once the session is known. */
function SessionGate() {
  const { t } = useT();
  const { state, reload } = useMe();
  if (state.status === "loading") {
    return <ListSkeleton label={t("shell.loadingSession")} />;
  }
  if (state.status === "error") {
    return (
      <Panel title={t("error.unreachable")}>
        <p className="text-xs text-slate-400">{state.message}</p>
        <button onClick={reload} className="mt-3 rounded-lg border border-line px-3 py-1.5 text-xs text-slate-200 hover:border-slate-600">
          {t("common.retry")}
        </button>
      </Panel>
    );
  }
  return <Outlet />;
}

function Panel({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="mx-auto mt-16 max-w-md rounded-xl border border-line bg-surface p-6">
      <h1 className="mb-2 text-lg font-bold text-slate-100">{title}</h1>
      {children}
    </div>
  );
}
