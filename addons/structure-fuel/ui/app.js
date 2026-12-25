// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The Structure Fuel page. It runs in Sovrel's sandboxed add-on frame and reaches the add-on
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

  // EVE's structure states.
  const STATE = {
    shield_vulnerable: tr("Normal"),
    armor_reinforce: tr("Reinforced (armor)"),
    hull_reinforce: tr("Reinforced (hull)"),
    armor_vulnerable: tr("Open to attack (armor)"),
    hull_vulnerable: tr("Open to attack (hull)"),
    anchoring: tr("Anchoring"),
    anchor_vulnerable: tr("Anchoring, open to attack"),
    deploy_vulnerable: tr("Deploying, open to attack"),
    onlining_vulnerable: tr("Coming online, open to attack"),
    fitting_invulnerable: tr("Being fitted"),
    unanchored: tr("Unanchored"),
  };
  const HOUR = 3600;
  const view = $("view");
  const time = (t) => new Date(t * 1000).toLocaleString(lang, { timeZone: "UTC", dateStyle: "medium", timeStyle: "short" });
  // "3 d 4 h", "5 h 12 min".
  function left(t) {
    const min = Math.max(0, Math.round(t - Date.now() / 1000) / 60);
    const d = Math.floor(min / 1440), hr = Math.floor((min % 1440) / 60), m = Math.floor(min % 60);
    return d > 0 ? tr("{d} d {h} h", { d, h: hr }) : tr("{h} h {m} min", { h: hr, m });
  }

  let data = null;
  function draw() {
    if (!data.allowed) {
      return view.replaceChildren(h("p", {}, tr("You see the structures of corporations you lead. You don't lead one with structures here.")));
    }
    const corps = [...new Set(data.structures.map((s) => s.corporation).filter(Boolean))].sort();
    const now = Date.now() / 1000;
    $("pick").hidden = corps.length < 2;
    const chosen = $("corp").value;
    $("corp").replaceChildren(h("option", { value: "" }, tr("All")), ...corps.map((c) => h("option", { value: c }, c)));
    $("corp").value = corps.includes(chosen) ? chosen : "";
    const list = data.structures.filter((s) => !$("corp").value || s.corporation === $("corp").value);
    const hours = (s) => (s.fuel_expires && s.fuel_expires > now ? (s.fuel_expires - now) / HOUR : null);
    const low = list.filter((s) => hours(s) !== null && hours(s) <= 72).length;
    const dry = list.filter((s) => hours(s) === null).length;
    const stat = (n, label, cls) => h("div", { class: cls }, h("b", {}, num(n)), label);
    const read = Math.min(...list.map((s) => s.read_at));
    view.replaceChildren(h("div", {},
        h("div", { class: "stats" },
          stat(list.length, tr("structures")),
          stat(low, tr("under 3 days of fuel"), low > 0 && "low"),
          stat(dry, tr("without fuel")),
        ),
        list.length === 0
          ? h("p", {}, tr("No structures yet. They show here once a corporation connects on Sovrel's Structures page."))
          : h("table", {},
              h("thead", {}, h("tr", {}, h("th", {}, tr("Structure")), h("th", {}, tr("Corporation")), h("th", {}, tr("Fuel left")), h("th", {}, tr("State")))),
              h("tbody", {}, list.map((s) => {
                const f = hours(s);
                return h("tr", {},
                  h("td", {}, s.name, h("span", { class: "sub" }, s.type || "")),
                  h("td", {}, s.corporation || ""),
                  f === null
                    ? h("td", { class: "note" }, tr("No fuel"))
                    : h("td", { class: f <= 24 ? "low" : f <= 72 ? "soon" : null }, left(s.fuel_expires), h("span", { class: "sub" }, time(s.fuel_expires))),
                  h("td", {}, STATE[s.state] || s.state,
                    s.state_ends && s.state_ends > now ? h("span", { class: "sub" }, tr("until {time}", { time: time(s.state_ends) })) : null,
                    s.unanchors_at && s.unanchors_at > now ? h("span", { class: "sub" }, tr("unanchors {time}", { time: time(s.unanchors_at) })) : null));
              })),
            ),
        list.length > 0 ? h("p", { class: "note" }, tr("Times are EVE time. Sovrel reads structures about once an hour; last at {time}.", { time: time(read) })) : null,
    ));
  }

  // ---------- alerts (manage) ----------

  async function settings() {
    const box = $("settings");
    if (!box.hidden) return (box.hidden = true);
    let got;
    try {
      got = await api("GET", "/settings");
    } catch (e) {
      box.replaceChildren(h("p", { class: "error" }, e.message));
      return (box.hidden = false);
    }
    const s = got.settings;
    const note = h("p", { class: "note", role: "status" });
    const say = (text, cls) => {
      note.className = cls;
      note.textContent = text;
    };
    const check = (text, on, set) => {
      const input = h("input", { type: "checkbox", checked: on, onchange: () => set(input.checked) });
      return h("label", { class: "check" }, input, h("span", {}, text));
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
    const hours = h("input", { value: s.hours.join(", "), size: 24, inputmode: "numeric" });
    box.replaceChildren(h("div", {},
        check(tr("Post alerts to Discord"), s.alerts, (v) => (s.alerts = v)),
        check(tr("Also when a structure is reinforced or open to attack"), s.timers, (v) => (s.timers = v)),
        h("div", { class: "row" }, h("label", {}, h("span", {}, tr("Hours of fuel left to alert at")), hours)),
        h("p", { class: "note" }, tr("Only for these corporations. Tick none for all:")),
        h("div", { class: "picks" }, got.pages.map((p) =>
          check(p.name, s.pages.includes(p.id), (v) => (s.pages = v ? [...s.pages, p.id] : s.pages.filter((x) => x !== p.id))))),
        h("p", { class: "note" }, tr("An admin sets the Discord channel on this add-on's card, under Admin → Add-ons. Everyone in that channel sees the alerts. They are in English.")),
        got.error ? h("p", { class: "error" }, tr("The last alert wasn't posted: {error}", { error: got.error })) : null,
        h("div", { class: "row" },
          button(tr("Save"), "primary", async () => {
            s.hours = hours.value.split(/[^0-9]+/).filter(Boolean).map(Number);
            const saved = await api("PUT", "/settings", s);
            hours.value = saved.settings.hours.join(", ");
            say(tr("Saved."), "good");
          }),
          button(tr("Send a test"), "", async () => {
            await api("POST", "/test");
            say(tr("Posted."), "good");
          }),
        ),
        note,
    ));
    box.hidden = false;
  }

  try {
    data = await api("GET", "/structures");
    $("corp").addEventListener("change", draw);
    $("open-settings").hidden = !data.manage;
    $("open-settings").addEventListener("click", settings);
    draw();
    setInterval(draw, 60000);
  } catch (e) {
    view.replaceChildren(h("p", { class: "error" }, e.message));
  }
})();
