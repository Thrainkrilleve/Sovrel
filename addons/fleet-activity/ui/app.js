// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The Fleet Activity page. It runs in Sovrel's sandboxed add-on frame and reaches the add-on
// only through window.Sovrel (the bridge from /addon-ui/sovrel-addon.js).
(async function () {
  "use strict";
  const $ = (id) => document.getElementById(id);

  // h("p", { class: "note" }, "text", child, ...): a DOM element; strings become text, never HTML.
  function h(tag, attrs, ...kids) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v === undefined || v === null || v === false) continue;
      if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
      else if (k === "class") el.className = v;
      else if (k === "value" || k === "checked") el[k] = v;
      else el.setAttribute(k, v === true ? "" : String(v));
    }
    el.append(...kids.flat(3).filter((k) => k !== null && k !== undefined && k !== false));
    return el;
  }

  // Texts are keyed by their English form (lang/*.js); one that is missing shows in English.
  // A value may be plural forms ({ one, few, many, other }), picked by vars.n.
  const LANG = window.ADDON_LANG || {};
  const who = await Sovrel.me().catch(() => ({ permissions: [] }));
  const want = String(who.locale || navigator.language || "en");
  const lang = LANG[want] ? want : LANG[want.split("-")[0]] ? want.split("-")[0] : want.toLowerCase().startsWith("zh") ? "zh-Hans" : "en";
  document.documentElement.lang = lang;
  function tr(text, vars) {
    let value = (LANG[lang] || {})[text] ?? text;
    if (typeof value === "object") value = value[new Intl.PluralRules(lang).select(Number(vars.n))] ?? value.other;
    return value.replace(/\{(\w+)\}/g, (whole, k) => (vars && k in vars ? String(vars[k]) : whole));
  }
  for (const el of document.querySelectorAll("[data-tr]")) el.textContent = tr(el.textContent.trim().replace(/\s+/g, " "));

  const theme = await Sovrel.theme().catch(() => ({}));
  if (theme.accent) document.documentElement.style.setProperty("--accent", theme.accent);
  document.documentElement.classList.toggle("light", theme.mode === "light");

  const num = (n) => Number(n || 0).toLocaleString(lang);

  async function api(method, path, body) {
    try {
      const r = await Sovrel.call(method, path, body);
      if (r.status >= 200 && r.status < 300) return r.body;
      throw new Error((r.body && r.body.error) || "Something went wrong. Try again in a minute.");
    } catch (e) {
      throw new Error(tr(e.message || "Something went wrong. Try again in a minute."));
    }
  }

  const KIND = {
    cta: tr("CTA"),
    stratop: tr("Strategic op"),
    roam: tr("Roam"),
    home_defense: tr("Home defence"),
    mining: tr("Mining"),
    training: tr("Training"),
    other: tr("Other"),
  };
  const day = (t) => new Date(t * 1000).toLocaleDateString(lang, { timeZone: "UTC", day: "numeric", month: "short", year: "numeric" });
  const time = (t) => new Date(t * 1000).toLocaleString(lang, { timeZone: "UTC", dateStyle: "medium", timeStyle: "short" });
  const view = $("view");
  const fail = (e) => view.replaceChildren(h("p", { class: "error" }, e.message));

  let asked = 0;
  async function load() {
    const mine = ++asked;
    // An admin who is on no page can still open the settings.
    if (!$("page").value) {
      return view.replaceChildren(h("p", { class: "note" }, tr("You don't belong to a corporation, alliance or coalition page in Sovrel yet.")));
    }
    try {
      const b = await api("GET", `/board?page=${encodeURIComponent($("page").value)}&period=${$("period").value}`);
      // An answer to an older choice is dropped.
      if (mine === asked) draw(b);
    } catch (e) {
      if (mine === asked) fail(e);
    }
  }

  function draw(b) {
    const stat = (value, label, cls) => h("div", { class: cls }, h("b", {}, value), label);
    const corps = b.corporations.filter((c) => c.seats > 0);
    const kinds = Object.entries(b.kinds).sort((x, y) => y[1] - x[1]);
    view.replaceChildren(h("div", {},
      h("p", { class: "note" }, tr("{from} to {to}, EVE time.", { from: day(b.from), to: day(b.to) }), " ",
        b.updated ? tr("Updated {time}.", { time: time(b.updated) }) : tr("The first count is still running; it takes a few minutes.")),
      h("div", { class: "stats" },
        stat(num(b.fleets), tr("fleets")),
        stat(num(b.active), tr("pilots flew")),
        stat(b.me ? num(b.me.fleets) : "0", tr("fleets you flew"), "mine"),
        b.me && stat(`#${num(b.me.place)}`, tr("your place"), "mine"),
      ),
      kinds.length > 0 && h("p", { class: "note" }, kinds.map(([k, n]) => `${KIND[k] || k}: ${num(n)}`).join(" · ")),
      b.fleets === 0 && h("p", {}, tr("No fleets were posted here in this period.")),
      b.names && b.pilots.length > 0 && [
        h("h2", {}, tr("Pilots")),
        h("table", {},
          h("thead", {}, h("tr", {}, h("th", { class: "num" }, "#"), h("th", {}, tr("Pilot")), h("th", {}, tr("Corporation")), h("th", { class: "num" }, tr("Fleets")))),
          h("tbody", {}, b.pilots.map((p) =>
            h("tr", { class: p.character_id === who.character_id && "me" },
              h("td", { class: "num" }, num(p.place)), h("td", {}, p.name), h("td", {}, p.corporation || ""), h("td", { class: "num" }, num(p.fleets))))),
        ),
        b.active > b.pilots.length && h("p", { class: "note" }, tr("The first {n} are shown.", { n: num(b.pilots.length) })),
      ],
      !b.names && b.fleets > 0 && h("p", { class: "note" }, tr("Only this page's leaders see every pilot. You see your own place.")),
      corps.length > 1 && [
        h("h2", {}, tr("Corporations")),
        h("table", {},
          h("thead", {}, h("tr", {}, h("th", {}, tr("Corporation")), h("th", { class: "num" }, tr("Members who flew")), h("th", { class: "num" }, tr("Fleets per member")))),
          h("tbody", {}, corps.map((c) =>
            h("tr", {}, h("td", {}, c.name || `#${c.id}`),
              h("td", { class: "num" }, tr("{active} of {members}", { active: num(c.active), members: num(c.members) })),
              h("td", { class: "num" }, (c.seats / c.members).toLocaleString(lang, { maximumFractionDigits: 1 }))))),
        ),
      ],
    ));
  }

  // ---------- settings (manage) ----------

  async function settings() {
    const box = $("settings");
    if (!box.hidden) return (box.hidden = true);
    const note = h("p", { class: "note", role: "status" });
    const say = (text, cls) => {
      note.className = cls;
      note.textContent = text;
    };
    let data;
    try {
      data = await api("GET", "/settings");
    } catch (e) {
      box.replaceChildren(h("p", { class: "error" }, e.message));
      return (box.hidden = false);
    }
    const s = data.settings;
    const check = (key, text) => {
      const input = h("input", { type: "checkbox", checked: s[key], onchange: () => (s[key] = input.checked) });
      return h("label", { class: "check" }, input, h("span", {}, text));
    };
    const select = (text, value, options, onchange) => {
      const el = h("select", { onchange: () => onchange(el.value) }, options.map(([v, l]) => h("option", { value: v }, l)));
      el.value = value;
      return h("label", {}, h("span", {}, text), el);
    };
    // 2024-01-01 was a Monday.
    const weekdays = [0, 1, 2, 3, 4, 5, 6].map((d) => [String(d), new Date(Date.UTC(2024, 0, 1 + d)).toLocaleDateString(lang, { weekday: "long", timeZone: "UTC" })]);
    const hours = Array.from({ length: 24 }, (_, i) => [String(i), `${String(i).padStart(2, "0")}:00`]);
    const save = async () => {
      data = await api("PUT", "/settings", s);
      say(tr("Saved."), "good");
      void load();
    };
    const button = (text, cls, run) => {
      const b = h("button", { type: "button", class: cls, onclick: async () => {
        b.disabled = true;
        try {
          await run();
        } catch (e) {
          say(e.message, "error");
        }
        b.disabled = false;
      } }, text);
      return b;
    };
    box.replaceChildren(h("div", {},
      check("names_for_members", tr("Members see every pilot's fleets, not only the leaders do")),
      check("digest", tr("Post a weekly summary to Discord")),
      check("digest_names", tr("Name the top 10 pilots in the summary")),
      h("div", { class: "row" },
        select(tr("About"), s.page || "", [["", tr("The top page")], ...data.pages.map((p) => [p.id, p.name])], (v) => (s.page = v || null)),
        select(tr("Day"), String(s.weekday), weekdays, (v) => (s.weekday = Number(v))),
        select(tr("Time (EVE)"), String(s.hour), hours, (v) => (s.hour = Number(v))),
      ),
      h("p", { class: "note" }, tr("An admin sets the Discord channel on this add-on's card, under Admin → Add-ons. The summary is in English.")),
      data.pages.length === 0 && h("p", { class: "note" }, tr("There's no corporation, alliance or coalition page to sum up yet. An admin sets them up under Admin → Organisation.")),
      data.digest_error && h("p", { class: "error" }, tr("The last summary wasn't posted: {error}", { error: tr(data.digest_error) })),
      h("div", { class: "row" },
        button(tr("Save"), "primary", save),
        button(tr("Save and post it now"), "", async () => {
          await save();
          await api("POST", "/digest");
          say(tr("Posted."), "good");
        }),
      ),
      note,
    ));
    box.hidden = false;
  }

  try {
    const p = await api("GET", "/pages");
    $("page").replaceChildren(...p.pages.map((x) => h("option", { value: x.id }, x.name)));
    if (p.own && p.pages.some((x) => x.id === p.own)) $("page").value = p.own;
    $("page").addEventListener("change", load);
    $("period").addEventListener("change", load);
    $("open-settings").hidden = !p.manage;
    $("open-settings").addEventListener("click", settings);
    await load();
  } catch (e) {
    fail(e);
  }
})();
