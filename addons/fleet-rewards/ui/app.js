// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The R3V-Coin store front. It runs in Sovrel's sandboxed add-on frame and reaches the add-on
// only through window.Sovrel (the bridge from /addon-ui/sovrel-addon.js). Everything a pilot or
// an officer typed is put on the page as text, never as HTML.
(async function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const view = $("view");

  // In this page, append() and replaceChildren() skip null, undefined and false, so optional
  // parts can be written inline (`cond ? h(...) : null`) instead of showing up as "null".
  for (const m of ["append", "replaceChildren"]) {
    const orig = Element.prototype[m];
    Element.prototype[m] = function (...kids) {
      return orig.apply(this, kids.flat().filter((k) => k !== null && k !== undefined && k !== false));
    };
  }

  // ---------- small helpers ----------

  // h("p", { class: "note" }, "text", child, ...): a DOM element; strings become text.
  function h(tag, attrs, ...kids) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v === undefined || v === null || v === false) continue;
      if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
      else if (k === "class") el.className = v;
      else if (k === "value") el.value = v;
      else if (v === true) el.setAttribute(k, "");
      else el.setAttribute(k, String(v));
    }
    for (const kid of kids.flat()) {
      if (kid === null || kid === undefined || kid === false) continue;
      el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
    }
    return el;
  }

  const coins = (n) => `${Number(n || 0).toLocaleString()} R3V`;
  const isk = (v) => {
    for (const [n, u] of [[1e12, "T"], [1e9, "B"], [1e6, "M"], [1e3, "K"]]) {
      if (v >= n) return (v / n).toFixed(v / n >= 100 ? 0 : 1) + u;
    }
    return Math.round(v).toString();
  };
  const when = (t) => (t ? new Date(t * 1000).toISOString().slice(0, 16).replace("T", " ") + " UTC" : "");
  const picture = (typeId, size) =>
    typeId ? `https://images.evetech.net/types/${typeId}/render?size=${size || 256}` : null;

  // A picture that falls back to the item icon (non-ships have no render), then to a placeholder.
  function pic(typeId, size, alt) {
    if (!typeId) return h("span", { class: "ph", "aria-hidden": "true" }, "◆");
    const img = h("img", { src: picture(typeId, size), alt: alt || "", loading: "lazy" });
    img.addEventListener("error", function once() {
      img.removeEventListener("error", once);
      img.src = `https://images.evetech.net/types/${typeId}/icon?size=64`;
    });
    return img;
  }

  async function api(method, path, body) {
    try {
      const r = await Sovrel.call(method, path, body);
      return r;
    } catch (e) {
      return { status: 0, body: { error: e.message || "Sovrel didn't answer" } };
    }
  }

  function errorOf(r) {
    return (r.body && r.body.error) || `Something went wrong (${r.status})`;
  }

  // Copies text; in the sandbox the clipboard may be refused, so the text is also selected.
  async function copy(text, input) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      if (input) {
        input.focus();
        input.select();
      }
      return false;
    }
  }

  function copyField(text) {
    const input = h("input", { value: text, readonly: true, class: "code", size: Math.max(12, text.length) });
    const note = h("span", { class: "note" });
    const btn = h("button", {
      type: "button",
      class: "small",
      onclick: async () => {
        note.textContent = (await copy(text, input)) ? " Copied." : " Selected: press Ctrl+C or ⌘C.";
      },
    }, "Copy");
    return h("span", {}, input, " ", btn, note);
  }

  // A dialog instead of confirm(), which the sandbox doesn't allow.
  function dialog(title, body, actions) {
    return new Promise((resolve) => {
      $("modal-title").textContent = title;
      $("modal-body").replaceChildren(body);
      const done = (v) => {
        $("modal").hidden = true;
        resolve(v);
      };
      $("modal-actions").replaceChildren(
        ...actions.map((a) => h("button", { type: "button", class: a.class, onclick: () => done(a.value) }, a.label)),
      );
      $("modal").hidden = false;
    });
  }

  // ---------- state ----------

  const theme = await Sovrel.theme().catch(() => ({ mode: "dark" }));
  if (theme.accent) document.documentElement.style.setProperty("--accent", theme.accent);
  if (theme.mode === "light") document.documentElement.classList.add("light");

  let me = null; // GET /me
  let current = null; // the chosen program from me.programs
  const filters = { q: "", category: "", afford: false, stock: false, sort: "featured" };

  async function loadMe() {
    const r = await api("GET", "/me");
    if (r.status !== 200) {
      view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
      return false;
    }
    me = r.body;
    const keep = current && me.programs.find((p) => p.page === current.page);
    current = keep || me.programs.find((p) => !p.frozen) || me.programs[0] || null;
    return true;
  }

  function header() {
    $("top").hidden = !current;
    if (!current) return;
    const select = $("program");
    select.replaceChildren(
      ...me.programs.map((p) => h("option", { value: p.page, selected: p.page === current.page }, `${p.name} (${p.kind})`)),
    );
    select.disabled = me.programs.length < 2;
    $("badge").replaceChildren(
      h("span", {}, coins(current.balance)),
      current.held ? h("small", {}, `${coins(current.held)} held`) : null,
    );
    $("frozen").hidden = !current.frozen;
    const r = current.rights;
    const tabs = [
      ["store", "Store"],
      ["orders", "My orders"],
      ["wallet", "Wallet"],
    ];
    const officer = [];
    if (r.manage) officer.push(["items", "Items"]);
    if (r.fulfil) officer.push(["queue", "Order queue"]);
    if (r.transfers) officer.push(["transfers", "Transfers"]);
    if (r.manage) officer.push(["settings", "Settings"]);
    const at = (location.hash.slice(1) || "store").split("/")[0];
    $("tabs").replaceChildren(
      ...tabs.map(([k, label]) => h("a", { href: `#${k}`, class: at === k ? "on" : "" }, label)),
      officer.length ? h("span", { class: "gap" }) : null,
      ...officer.map(([k, label]) => h("a", { href: `#${k}`, class: at === k ? "on" : "" }, label)),
    );
  }

  $("program").addEventListener("change", (e) => {
    current = me.programs.find((p) => p.page === e.target.value) || current;
    location.hash = "#store";
    render();
  });

  async function refreshBalance() {
    if (await loadMe()) header();
  }

  const base = () => `/p/${current.page}`;

  // ---------- no program ----------

  function none() {
    const kids = [
      h("h2", {}, "R3V-Coin"),
      h("p", {}, "Pilots earn R3V-Coin for the fleets they fly, and spend it on ships and items in the store."),
    ];
    if (!me.can_start.length) {
      kids.push(h("p", { class: "note" }, "None of your corporation, alliance or coalition runs a program yet. Ask your leadership."));
    } else {
      kids.push(h("h3", {}, "Start a program"));
      kids.push(h("p", { class: "note" }, "A program pays its page's members for fleets posted there or on a page under it. It pays back 90 days of fleets when you start it."));
      for (const page of me.can_start) {
        const msg = h("span", { class: "note" });
        kids.push(
          h("p", {},
            h("button", {
              type: "button",
              class: "primary",
              onclick: async () => {
                const r = await api("PUT", `/p/${page.page}`, {});
                if (r.status !== 200) return (msg.textContent = " " + errorOf(r));
                await loadMe();
                current = me.programs.find((p) => p.page === page.page) || current;
                location.hash = "#settings";
                render();
              },
            }, `Start one for ${page.name}`),
            ` (${page.kind}) `,
            msg,
          ),
        );
      }
    }
    view.replaceChildren(...kids);
  }

  // ---------- store ----------

  async function store() {
    const r = await api("GET", `${base()}/store`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const { items, program, balance, frozen } = r.body;
    if (!items.length) {
      return view.replaceChildren(h("p", { class: "note" }, "The store is empty for now. Officers add items under Items."));
    }
    const cats = program.categories.filter((c) => items.some((i) => i.category === c));
    const grid = h("div", { class: "grid" });
    const featured = h("section", { class: "featured" });

    const card = (i) => {
      const short = Math.max(0, i.price - balance);
      const out = i.left !== null && i.left < 1;
      return h("article", {
        class: "card" + (short > 0 || out || frozen ? " dim" : ""),
        tabindex: "0",
        onclick: () => (location.hash = `#item/${i.id}`),
        onkeydown: (e) => e.key === "Enter" && (location.hash = `#item/${i.id}`),
      },
        h("div", { class: "pic" }, pic(i.type_id, 256, "")),
        h("div", { class: "body" },
          h("span", { class: "name" }, i.name),
          h("span", { class: "price" }, coins(i.price)),
          h("span", { class: "meta" },
            out ? "Out of stock" : i.left !== null ? `${i.left} left` : "In stock",
            i.limit ? ` · ${i.limit} per pilot` : "",
          ),
          short > 0 && !out ? h("span", { class: "meta" }, `${coins(short)} short`) : null,
        ),
      );
    };

    const draw = () => {
      let list = items.filter(
        (i) =>
          (!filters.q || i.name.toLowerCase().includes(filters.q.toLowerCase())) &&
          (!filters.category || i.category === filters.category) &&
          (!filters.afford || i.price <= balance) &&
          (!filters.stock || i.left === null || i.left > 0),
      );
      const sorts = {
        featured: (a, b) => (b.featured - a.featured) || a.name.localeCompare(b.name),
        price: (a, b) => a.price - b.price,
        "price-desc": (a, b) => b.price - a.price,
        name: (a, b) => a.name.localeCompare(b.name),
        new: (a, b) => b.created_at - a.created_at,
      };
      list = list.slice().sort(Object.hasOwn(sorts, filters.sort) ? sorts[filters.sort] : sorts.featured);
      grid.replaceChildren(...list.map(card));
      if (!list.length) grid.replaceChildren(h("p", { class: "note" }, "Nothing matches."));
      const top = items.filter((i) => i.featured);
      featured.hidden = !top.length || !!(filters.q || filters.category || filters.afford || filters.stock);
      featured.replaceChildren(h("h3", {}, "Featured"), h("div", { class: "grid" }, ...top.map(card)));
    };

    const chips = h("span", {},
      ...["", ...cats].map((c) =>
        h("button", {
          type: "button",
          class: "chip" + (filters.category === c ? " on" : ""),
          onclick: (e) => {
            filters.category = c;
            chips.querySelectorAll(".chip").forEach((x) => x.classList.toggle("on", x === e.target));
            draw();
          },
        }, c || "All"),
      ),
    );
    const bar = h("div", { class: "filters" },
      h("input", { type: "search", placeholder: "Search the store", value: filters.q, "aria-label": "Search", oninput: (e) => ((filters.q = e.target.value), draw()) }),
      h("select", { "aria-label": "Sort", onchange: (e) => ((filters.sort = e.target.value), draw()) },
        ...[["featured", "Featured first"], ["price", "Price, low to high"], ["price-desc", "Price, high to low"], ["name", "Name"], ["new", "Newest"]].map(
          ([v, l]) => h("option", { value: v, selected: filters.sort === v }, l),
        ),
      ),
      h("label", { class: "check" }, h("input", { type: "checkbox", checked: filters.afford, onchange: (e) => ((filters.afford = e.target.checked), draw()) }), h("span", {}, "I can afford it")),
      h("label", { class: "check" }, h("input", { type: "checkbox", checked: filters.stock, onchange: (e) => ((filters.stock = e.target.checked), draw()) }), h("span", {}, "In stock")),
    );
    view.replaceChildren(bar, cats.length ? h("div", { class: "filters" }, chips) : "", featured, grid);
    draw();
  }

  // ---------- item ----------

  async function item(id) {
    const r = await api("GET", `${base()}/store`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const i = r.body.items.find((x) => x.id === id);
    if (!i) return view.replaceChildren(h("p", {}, "That item isn't in the store any more. ", h("a", { href: "#store" }, "Back to the store")));
    const { balance, frozen } = r.body;
    const out = i.left !== null && i.left < 1;
    const msg = h("p", {});
    const buy = h("button", {
      type: "button",
      class: "primary",
      disabled: frozen || out || i.price > balance,
      onclick: async () => {
        const body = h("div", {},
          h("p", {}, `Order one ${i.name} for ${coins(i.price)}?`),
          h("p", { class: "note" }, `Your balance after the order: ${coins(balance - i.price)}. An officer hands it over in game; you can cancel until they claim it.`),
        );
        const go = await dialog("Place the order", body, [
          { label: "Cancel", value: false },
          { label: "Order", value: true, class: "primary" },
        ]);
        if (!go) return;
        buy.disabled = true;
        const o = await api("POST", `${base()}/orders`, { item: i.id });
        if (o.status !== 200) {
          buy.disabled = false;
          msg.replaceChildren(h("span", { class: "error" }, errorOf(o)));
          return;
        }
        msg.replaceChildren(
          h("span", { class: "good" }, "Ordered. "),
          "Your order code is ", copyField(o.body.order.code),
          h("br"),
          h("span", { class: "note" }, "The officer puts this code in the contract's description. See it under "),
          h("a", { href: "#orders" }, "My orders"),
          ".",
        );
        refreshBalance();
      },
    }, frozen ? "Frozen" : out ? "Out of stock" : i.price > balance ? `${coins(i.price - balance)} short` : "Order");

    view.replaceChildren(
      h("p", {}, h("a", { href: "#store" }, "← Store")),
      h("div", { class: "item" },
        h("div", {}, i.type_id ? pic(i.type_id, 512, i.name) : h("div", { class: "card" }, h("div", { class: "pic" }, pic(null)))),
        h("div", {},
          h("h2", {}, i.name),
          i.category ? h("p", { class: "note" }, i.category) : null,
          h("p", { class: "price" }, coins(i.price)),
          h("p", {}, out ? "Out of stock" : i.left !== null ? `${i.left} left` : "In stock", i.limit ? ` · at most ${i.limit} per pilot` : ""),
          i.collect_at ? h("p", {}, h("b", {}, "Collect at: "), i.collect_at) : null,
          i.description ? h("p", {}, i.description) : null,
          i.fit ? h("div", {}, h("h3", {}, "Fit"), h("pre", { class: "fit" }, i.fit), copyButton(i.fit, "Copy fit")) : null,
          h("p", {}, buy),
          msg,
        ),
      ),
    );
  }

  function copyButton(text, label) {
    const note = h("span", { class: "note" });
    const hidden = h("textarea", { readonly: true, class: "sr", "aria-hidden": "true" }, text);
    return h("p", {},
      h("button", { type: "button", class: "small", onclick: async () => (note.textContent = (await copy(text, hidden)) ? " Copied." : " Couldn't copy here: select the text above.") }, label),
      note, hidden,
    );
  }

  // ---------- my orders ----------

  function stepsOf(o) {
    const done = { placed: 1, claimed: 2, delivered: 3 }[o.state] || 1;
    if (o.state === "rejected" || o.state === "cancelled") {
      return h("span", { class: "steps" }, h("span", { class: "done" }, "Placed"), h("span", { class: "stop" }, o.state === "rejected" ? "Rejected" : "Cancelled"));
    }
    return h("span", { class: "steps" },
      ...["Placed", "Claimed", "Delivered"].map((s, n) => h("span", { class: n < done ? "done" : "" }, s)),
    );
  }

  async function orders() {
    const r = await api("GET", `${base()}/orders/mine`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const list = r.body.orders;
    if (!list.length) return view.replaceChildren(h("p", { class: "note" }, "No orders yet. ", h("a", { href: "#store" }, "Visit the store.")));
    const rows = list.map((o) =>
      h("tr", {},
        h("td", {}, o.item_name, h("span", { class: "sub" }, when(o.at))),
        h("td", {}, copyField(o.code)),
        h("td", { class: "num" }, coins(o.price)),
        h("td", {}, stepsOf(o),
          o.claimed_by_name && o.state === "claimed" ? h("span", { class: "sub" }, `Claimed by ${o.claimed_by_name}`) : null,
          o.reason ? h("span", { class: "sub" }, `Reason: ${o.reason}`) : null,
          o.collect_at && o.state !== "rejected" && o.state !== "cancelled" ? h("span", { class: "sub" }, `Collect at ${o.collect_at}`) : null,
        ),
        h("td", {},
          o.state === "placed"
            ? h("button", {
                type: "button",
                class: "small danger",
                onclick: async (e) => {
                  e.target.disabled = true;
                  const x = await api("POST", `${base()}/orders/${o.code}/cancel`, {});
                  if (x.status !== 200) {
                    e.target.disabled = false;
                    e.target.after(h("span", { class: "error" }, " " + errorOf(x)));
                    return;
                  }
                  await refreshBalance();
                  orders();
                },
              }, "Cancel")
            : null,
        ),
      ),
    );
    view.replaceChildren(
      h("table", { class: "wide" },
        h("thead", {}, h("tr", {}, h("th", {}, "Item"), h("th", {}, "Code"), h("th", { class: "num" }, "Price"), h("th", {}, "Status"), h("th", {}))),
        h("tbody", {}, ...rows),
      ),
    );
  }

  // ---------- wallet ----------

  const KIND = {
    earn: "Fleet",
    reverse: "Taken back",
    grant: "Grant",
    adjust: "Adjustment",
    redeem: "Order",
    refund: "Refund",
    transfer_out: "Sent",
    transfer_in: "Received",
    transfer_refund: "Returned",
  };

  function entryRow(e) {
    const what = e.fleet_name || e.note || "";
    return h("tr", {},
      h("td", {}, when(e.at)),
      h("td", {}, KIND[e.kind] || e.kind),
      h("td", {}, what, e.fleet_name && e.note ? h("span", { class: "sub" }, e.note) : null, e.order ? h("span", { class: "sub" }, e.order) : null, e.by_name ? h("span", { class: "sub" }, `By ${e.by_name}`) : null),
      h("td", { class: "num " + (e.amount >= 0 ? "plus" : "minus") }, (e.amount > 0 ? "+" : "") + e.amount.toLocaleString()),
    );
  }

  // A member picker: type a name, pick from the program's members.
  function memberPicker(onPick) {
    const input = h("input", { type: "search", placeholder: "Pilot name", autocomplete: "off" });
    const list = h("ul", { class: "picks" });
    let timer = 0;
    let picked = null;
    input.addEventListener("input", () => {
      picked = null;
      onPick(null);
      clearTimeout(timer);
      const q = input.value.trim();
      if (q.length < 2) return list.replaceChildren();
      timer = setTimeout(async () => {
        const r = await api("GET", `${base()}/members?q=${encodeURIComponent(q)}`);
        if (r.status !== 200) return list.replaceChildren(h("li", { class: "error" }, errorOf(r)));
        if (!r.body.members.length) return list.replaceChildren(h("li", { class: "note" }, "No member of this program by that name."));
        list.replaceChildren(
          ...r.body.members.map((m) =>
            h("li", {
              tabindex: "0",
              onclick: () => {
                picked = m;
                input.value = m.name;
                list.replaceChildren();
                onPick(m);
              },
            }, m.name),
          ),
        );
      }, 300);
    });
    return h("div", {}, input, list);
  }

  async function wallet(before) {
    const r = await api("GET", `${base()}/wallet${before ? `?before=${before}` : ""}`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const w = r.body;
    const kids = [
      h("div", { class: "stats panel" },
        h("div", {}, h("b", {}, coins(w.balance)), h("span", { class: "note" }, "to spend")),
        h("div", {}, h("b", {}, coins(w.held)), h("span", { class: "note" }, "held by pending orders and transfers")),
      ),
    ];

    if (!w.frozen && w.program.enabled) {
      let to = null;
      const amount = h("input", { type: "number", min: 1, max: w.program.transfer_cap, value: 1, "aria-label": "Amount" });
      const note = h("input", { type: "text", maxlength: 200, placeholder: "Optional note, such as Welcome gift" });
      const msg = h("p", {});
      const send = h("button", { type: "submit", class: "primary", disabled: true }, "Send for approval");
      const form = h("form", { class: "panel" },
        h("h3", {}, "Send coins"),
        h("p", { class: "note" }, `An officer approves each transfer before it arrives. Your coins are held until then. At most ${coins(w.program.transfer_cap)} per transfer.`),
        h("label", {}, h("span", {}, "To"), memberPicker((m) => ((to = m), (send.disabled = !m)))),
        h("label", {}, h("span", {}, "Amount"), amount),
        h("label", {}, h("span", {}, "Note"), note),
        h("p", {}, send),
        msg,
      );
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        if (!to) return;
        send.disabled = true;
        const x = await api("POST", `${base()}/transfers`, { to: to.account, amount: Number(amount.value), note: note.value });
        if (x.status !== 200) {
          send.disabled = false;
          return msg.replaceChildren(h("span", { class: "error" }, errorOf(x)));
        }
        await refreshBalance();
        wallet();
      });
      kids.push(form);
    }

    if (w.transfers.length) {
      kids.push(h("h3", {}, "Transfers"));
      kids.push(
        h("table", { class: "wide" },
          h("thead", {}, h("tr", {}, h("th", {}, "When"), h("th", {}, "From → to"), h("th", { class: "num" }, "Coins"), h("th", {}, "Status"), h("th", {}))),
          h("tbody", {},
            ...w.transfers.map((t) => {
              const sent = t.from === me.me.account;
              return h("tr", {},
                h("td", {}, when(t.at)),
                h("td", {}, `${t.from_name || "?"} → ${t.to_name || "?"}`, t.note ? h("span", { class: "sub" }, t.note) : null),
                h("td", { class: "num" }, t.amount.toLocaleString()),
                h("td", {}, t.state, t.reason ? h("span", { class: "sub" }, t.reason) : null, t.decided_by_name ? h("span", { class: "sub" }, `By ${t.decided_by_name}`) : null),
                h("td", {},
                  sent && t.state === "pending"
                    ? h("button", {
                        type: "button",
                        class: "small danger",
                        onclick: async (e) => {
                          e.target.disabled = true;
                          const x = await api("POST", `${base()}/transfers/${t.id}/cancel`, {});
                          if (x.status !== 200) return e.target.after(h("span", { class: "error" }, " " + errorOf(x)));
                          await refreshBalance();
                          wallet();
                        },
                      }, "Cancel")
                    : null,
                ),
              );
            }),
          ),
        ),
      );
    }

    kids.push(h("h3", {}, "History"));
    if (!w.entries.length) {
      kids.push(h("p", { class: "note" }, "Nothing yet. Fly in your fleets: coins arrive a day after each fleet ends."));
    } else {
      kids.push(
        h("table", { class: "wide" },
          h("thead", {}, h("tr", {}, h("th", {}, "When"), h("th", {}, "What"), h("th", {}, "Details"), h("th", { class: "num" }, "Coins"))),
          h("tbody", {}, ...w.entries.map(entryRow)),
        ),
      );
      if (w.more) kids.push(h("p", {}, h("button", { type: "button", onclick: () => wallet(w.more) }, "Older")));
    }
    view.replaceChildren(...kids);
  }

  // ---------- officers: items ----------

  async function items(editId) {
    const r = await api("GET", `${base()}/items`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const { items: list, categories } = r.body;
    const editing = editId === "new" ? {} : list.find((i) => i.id === editId);
    if (editing) return view.replaceChildren(itemForm(editing, categories));
    view.replaceChildren(
      h("p", {}, h("a", { class: "btn", href: "#items/new" }, "Add an item")),
      list.length
        ? h("table", { class: "wide" },
            h("thead", {}, h("tr", {}, h("th", {}, ""), h("th", {}, "Item"), h("th", { class: "num" }, "Price"), h("th", { class: "num" }, "Left"), h("th", {}, "Shown"), h("th", {}))),
            h("tbody", {},
              ...list.map((i) =>
                h("tr", {},
                  h("td", {}, i.type_id ? h("img", { src: `https://images.evetech.net/types/${i.type_id}/icon?size=32`, alt: "", width: 32, height: 32 }) : null),
                  h("td", {}, i.name, h("span", { class: "sub" }, [i.category, i.featured ? "featured" : ""].filter(Boolean).join(" · "))),
                  h("td", { class: "num" }, coins(i.price)),
                  h("td", { class: "num" }, i.left === null ? "∞" : i.left),
                  h("td", {}, i.visible ? "Yes" : "Hidden"),
                  h("td", {}, h("a", { href: `#items/${i.id}` }, "Edit")),
                ),
              ),
            ),
          )
        : h("p", { class: "note" }, "No items yet."),
    );
  }

  function itemForm(i, categories) {
    const f = h("form", { class: "panel" });
    const field = (label, input) => h("label", {}, h("span", {}, label), input);
    const name = h("input", { type: "text", maxlength: 100, required: true, value: i.name || "", size: 40 });
    let typeId = i.type_id || null;
    const typeNote = h("span", { class: "note" });
    const typePic = h("span", {});
    const guide = h("span", { class: "note" });
    const showType = async () => {
      typePic.replaceChildren(typeId ? h("img", { src: `https://images.evetech.net/types/${typeId}/icon?size=32`, alt: "", width: 32, height: 32 }) : "");
      typeNote.textContent = typeId ? ` EVE type ${typeId}` : " No EVE type: free text, no picture.";
      guide.textContent = "";
      if (!typeId) return;
      const p = await api("GET", `/price/${typeId}`);
      guide.textContent = p.status === 200 && p.body.jita_buy ? ` · Jita buy: ${isk(p.body.jita_buy)} ISK` : p.status === 200 ? " No Jita buy orders." : ` Price guide unavailable: ${errorOf(p)}`;
    };
    const lookup = h("button", {
      type: "button",
      class: "small",
      onclick: async () => {
        typeNote.textContent = " Looking up…";
        const r = await api("GET", `/types?q=${encodeURIComponent(name.value.trim())}`);
        if (r.status !== 200) return (typeNote.textContent = " " + errorOf(r));
        const t = r.body.types[0];
        if (!t) return (typeNote.textContent = " No EVE item has exactly that name.");
        typeId = t.id;
        name.value = t.name;
        showType();
      },
    }, "Find in EVE");
    const clear = h("button", { type: "button", class: "small", onclick: () => ((typeId = null), showType()) }, "No type");
    const category = h("select", {}, h("option", { value: "" }, "No category"), ...categories.map((c) => h("option", { value: c, selected: c === i.category }, c)));
    const price = h("input", { type: "number", min: 1, max: 1000000, required: true, value: i.price || 1 });
    const stock = h("input", { type: "number", min: 0, max: 100000, placeholder: "Unlimited", value: i.left ?? "" });
    const limit = h("input", { type: "number", min: 1, max: 1000, placeholder: "No limit", value: i.limit ?? "" });
    const collect = h("input", { type: "text", maxlength: 200, size: 40, value: i.collect_at || "", placeholder: "Station or structure" });
    const description = h("textarea", { maxlength: 2000 }, i.description || "");
    const fit = h("textarea", { maxlength: 10000, placeholder: "[Caracal, Doctrine]\n…" }, i.fit || "");
    const visible = h("input", { type: "checkbox", checked: i.visible !== false });
    const featured = h("input", { type: "checkbox", checked: !!i.featured });
    const msg = h("p", {});
    f.append(
      h("h3", {}, i.id ? `Edit ${i.name}` : "Add an item"),
      field("Name", h("span", {}, name, " ", lookup, " ", clear)),
      h("p", {}, typePic, typeNote, guide),
      h("div", { class: "cols" },
        field("Price in R3V-Coin", price),
        field("Units left (blank for unlimited)", stock),
        field("Most per pilot (blank for no limit)", limit),
        field("Category", category),
      ),
      field("Where to collect it", collect),
      field("Description", description),
      field("Fit (EVE text format, for doctrine ships)", fit),
      h("label", { class: "check" }, visible, h("span", {}, "Shown in the store")),
      h("label", { class: "check" }, featured, h("span", {}, "Featured")),
      h("p", {}, h("button", { type: "submit", class: "primary" }, "Save"), " ", h("a", { href: "#items" }, "Back")),
      msg,
    );
    showType();
    f.addEventListener("submit", async (e) => {
      e.preventDefault();
      const num = (el) => (el.value === "" ? null : Number(el.value));
      const r = await api("POST", `${base()}/items`, {
        id: i.id || null,
        name: name.value,
        type_id: typeId,
        category: category.value,
        description: description.value,
        fit: fit.value,
        price: Number(price.value),
        stock: num(stock),
        limit: num(limit),
        collect_at: collect.value,
        visible: visible.checked,
        featured: featured.checked,
      });
      if (r.status !== 200) return msg.replaceChildren(h("span", { class: "error" }, errorOf(r)));
      location.hash = "#items";
    });
    return f;
  }

  // ---------- officers: order queue ----------

  async function queue() {
    const r = await api("GET", `${base()}/queue`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const list = r.body.orders;
    if (!list.length) return view.replaceChildren(h("p", { class: "note" }, "No open orders."));
    const act = async (o, action, body, cell) => {
      const x = await api("POST", `${base()}/orders/${o.code}/${action}`, body || {});
      if (x.status !== 200) return cell.append(h("span", { class: "error" }, " " + errorOf(x)));
      queue();
    };
    view.replaceChildren(
      h("p", { class: "note" }, "Claim an order, hand the item over in game with the order code in the contract's description, then mark it delivered. Nobody fulfils their own order."),
      h("table", { class: "wide" },
        h("thead", {}, h("tr", {}, h("th", {}, "Placed"), h("th", {}, "Item"), h("th", {}, "Pilot"), h("th", {}, "Code"), h("th", {}, "Status"), h("th", {}))),
        h("tbody", {},
          ...list.map((o) => {
            const cell = h("td", {});
            const reason = h("input", { type: "text", placeholder: "Reason", maxlength: 200, size: 14 });
            const mine = o.account === me.me.account;
            cell.append(
              o.state === "placed" ? h("button", { type: "button", class: "small primary", disabled: mine, onclick: () => act(o, "claim", null, cell) }, "Claim") : null,
              o.state === "claimed" ? h("button", { type: "button", class: "small primary", disabled: mine, onclick: () => act(o, "deliver", null, cell) }, "Delivered") : null,
              o.state === "claimed" ? h("button", { type: "button", class: "small", disabled: mine, onclick: () => act(o, "unclaim", null, cell) }, "Contract failed") : null,
              h("span", {}, " ", reason, " ", h("button", { type: "button", class: "small danger", disabled: mine, onclick: () => act(o, "reject", { reason: reason.value }, cell) }, "Reject")),
            );
            return h("tr", {},
              h("td", {}, when(o.at)),
              h("td", {}, o.item_name, h("span", { class: "sub" }, coins(o.price)), o.collect_at ? h("span", { class: "sub" }, o.collect_at) : null),
              h("td", {}, o.name || "?"),
              h("td", {}, copyField(o.code)),
              h("td", {}, o.state, o.claimed_by_name ? h("span", { class: "sub" }, `by ${o.claimed_by_name}`) : null),
              cell,
            );
          }),
        ),
      ),
    );
  }

  // ---------- officers: transfer queue ----------

  async function transfers() {
    const r = await api("GET", `${base()}/transfer-queue`);
    if (r.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(r)));
    const list = r.body.transfers;
    if (!list.length) return view.replaceChildren(h("p", { class: "note" }, "No transfers waiting."));
    view.replaceChildren(
      h("p", { class: "note" }, "Coins are held from the sender until you decide. A transfer nobody answers in 14 days goes back by itself."),
      h("table", { class: "wide" },
        h("thead", {}, h("tr", {}, h("th", {}, "Asked"), h("th", {}, "From → to"), h("th", { class: "num" }, "Coins"), h("th", {}, "Note"), h("th", {}))),
        h("tbody", {},
          ...list.map((t) => {
            const cell = h("td", {});
            const reason = h("input", { type: "text", placeholder: "Reason", maxlength: 200, size: 14 });
            const party = t.from === me.me.account || t.to === me.me.account;
            const act = async (action, body) => {
              const x = await api("POST", `${base()}/transfers/${t.id}/${action}`, body || {});
              if (x.status !== 200) return cell.append(h("span", { class: "error" }, " " + errorOf(x)));
              transfers();
            };
            cell.append(
              h("button", { type: "button", class: "small primary", disabled: party, onclick: () => act("approve") }, "Approve"),
              " ", reason, " ",
              h("button", { type: "button", class: "small danger", disabled: party, onclick: () => act("reject", { reason: reason.value }) }, "Reject"),
            );
            return h("tr", {},
              h("td", {}, when(t.at)),
              h("td", {}, `${t.from_name || "?"} → ${t.to_name || "?"}`),
              h("td", { class: "num" }, t.amount.toLocaleString()),
              h("td", {}, t.note),
              cell,
            );
          }),
        ),
      ),
    );
  }

  // ---------- officers: settings, grants, stats, export ----------

  const KINDS = { cta: "CTA", stratop: "Strat op", roam: "Roam", home_defense: "Home defense", mining: "Mining", training: "Training", other: "Other" };

  async function settings() {
    const [s, st] = await Promise.all([api("GET", `${base()}/settings`), api("GET", `${base()}/stats`)]);
    if (s.status !== 200) return view.replaceChildren(h("p", { class: "error" }, errorOf(s)));
    const cfg = s.body;
    const kids = [];
    if (st.status === 200) {
      const x = st.body;
      kids.push(
        h("div", { class: "panel stats" },
          ...[[x.pilots, "pilots with coins"], [coins(x.coins), "to spend"], [coins(x.held), "held"], [x.open_orders, "open orders"], [x.pending_transfers, "pending transfers"], [`${x.visible_items}/${x.items}`, "items shown"]].map(
            ([v, l]) => h("div", {}, h("b", {}, v), h("span", { class: "note" }, l)),
          ),
        ),
      );
    }

    // Settings.
    const enabled = h("input", { type: "checkbox", checked: cfg.program.enabled });
    const rates = Object.fromEntries(Object.keys(KINDS).map((k) => [k, h("input", { type: "number", min: 0, max: 100, value: cfg.rates[k] ?? 1 })]));
    const hold = h("input", { type: "number", min: 0, max: 336, value: cfg.hold_hours });
    const min = h("input", { type: "number", min: 0, max: 1000, value: cfg.min_pilots });
    const cap = h("input", { type: "number", min: 1, max: 10000, value: cfg.program.transfer_cap });
    const cats = h("input", { type: "text", size: 50, value: cfg.program.categories.join(", ") });
    const msg = h("p", {});
    const form = h("form", { class: "panel" },
      h("h3", {}, `${cfg.program.name}'s program`),
      h("label", { class: "check" }, enabled, h("span", {}, "On: pays for fleets and keeps the store open")),
      h("p", { class: "note" },
        cfg.backfill_done ? `Paid back fleets from ${when(cfg.backfill_from)}. ` : `Paying back fleets from ${when(cfg.backfill_from)}; this can take a few runs. `,
        cfg.last_run ? `Last checked ${when(cfg.last_run)}.` : "The first check runs within 5 minutes.",
      ),
      h("h3", {}, "Coins per fleet type"),
      h("p", { class: "note" }, "One payout per account per fleet. 0 turns a type off. Changes apply to fleets that end from now on."),
      h("div", { class: "rates" }, ...Object.entries(KINDS).map(([k, l]) => h("label", {}, h("span", {}, l), rates[k]))),
      h("div", { class: "cols" },
        h("label", {}, h("span", {}, "Hold before paying (hours)"), hold),
        h("label", {}, h("span", {}, "Minimum pilots in a fleet"), min),
        h("label", {}, h("span", {}, "Most coins per transfer"), cap),
      ),
      h("label", {}, h("span", {}, "Store categories, separated by commas"), cats),
      h("p", {}, h("button", { type: "submit", class: "primary" }, "Save")),
      msg,
    );
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const r = await api("PUT", base(), {
        enabled: enabled.checked,
        rates: Object.fromEntries(Object.entries(rates).map(([k, el]) => [k, Number(el.value)])),
        hold_hours: Number(hold.value),
        min_pilots: Number(min.value),
        transfer_cap: Number(cap.value),
        categories: cats.value.split(","),
      });
      msg.replaceChildren(r.status === 200 ? h("span", { class: "good" }, "Saved.") : h("span", { class: "error" }, errorOf(r)));
      if (r.status === 200) refreshBalance();
    });
    kids.push(form);

    // Grants and adjustments.
    let who = null;
    const amount = h("input", { type: "number", min: -10000, max: 10000, value: 10 });
    const kind = h("select", {}, h("option", { value: "grant" }, "Grant (adds coins)"), h("option", { value: "adjust" }, "Adjustment (can take coins away)"));
    const reason = h("input", { type: "text", maxlength: 200, size: 40, placeholder: "The pilot sees this" });
    const gmsg = h("p", {});
    const grant = h("form", { class: "panel" },
      h("h3", {}, "Grant or adjust"),
      h("p", { class: "note" }, "For prizes, corrections and gifts from leadership. Up to 10,000 coins an entry; nobody changes their own balance. Each one goes in the audit log."),
      h("label", {}, h("span", {}, "Pilot"), memberPicker((m) => (who = m))),
      h("div", { class: "cols" }, h("label", {}, h("span", {}, "Coins"), amount), h("label", {}, h("span", {}, "Kind"), kind)),
      h("label", {}, h("span", {}, "Reason"), reason),
      h("p", {}, h("button", { type: "submit" }, "Apply")),
      gmsg,
    );
    grant.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (!who) return gmsg.replaceChildren(h("span", { class: "error" }, "Pick a pilot first."));
      const r = await api("POST", `${base()}/grants`, { account: who.account, amount: Number(amount.value), kind: kind.value, reason: reason.value });
      gmsg.replaceChildren(r.status === 200 ? h("span", { class: "good" }, `Done. ${who.name} now has ${coins(r.body.balance)}.`) : h("span", { class: "error" }, errorOf(r)));
    });
    kids.push(grant);

    // Export.
    const out = h("textarea", { readonly: true, hidden: true, rows: 8 });
    const emsg = h("span", { class: "note" });
    kids.push(
      h("div", { class: "panel" },
        h("h3", {}, "Export the ledger"),
        h("p", { class: "note" }, "Every coin movement as CSV, to keep a copy outside Sovrel. The export is written to the audit log."),
        h("button", {
          type: "button",
          onclick: async () => {
            const lines = ["account,seq,time_utc,kind,amount,fleet,order,transfer,by,note"];
            const q = (v) => `"${String(v ?? "").replace(/"/g, '""')}"`;
            let after = null;
            emsg.textContent = " Reading…";
            do {
              const r = await api("GET", `${base()}/export${after ? `?after=${encodeURIComponent(after)}` : ""}`);
              if (r.status !== 200) return (emsg.textContent = " " + errorOf(r));
              for (const row of r.body.rows) {
                const e = row.entry;
                lines.push([row.account, row.seq, when(e.at), e.kind, e.amount, e.fleet_name || e.fleet, e.order, e.transfer, e.by_name || e.by, e.note].map(q).join(","));
              }
              after = r.body.next;
            } while (after);
            out.value = lines.join("\n");
            out.hidden = false;
            emsg.textContent = (await copy(out.value, out)) ? ` ${lines.length - 1} rows copied.` : ` ${lines.length - 1} rows: select the text and copy it.`;
          },
        }, "Build CSV"),
        emsg,
        out,
      ),
    );
    view.replaceChildren(...kids);
  }

  // ---------- routing ----------

  async function render() {
    if (!me && !(await loadMe())) return;
    header();
    if (!current) return none();
    const [at, arg] = (location.hash.slice(1) || "store").split("/");
    const r = current.rights;
    const routes = {
      store: () => store(),
      item: () => item(arg),
      orders: () => orders(),
      wallet: () => wallet(),
      items: () => (r.manage ? items(arg) : store()),
      queue: () => (r.fulfil ? queue() : store()),
      transfers: () => (r.transfers ? transfers() : store()),
      settings: () => (r.manage ? settings() : store()),
    };
    view.replaceChildren(h("p", { class: "note" }, "Loading…"));
    // Only the routes' own names: "#constructor" and the like fall back to the store.
    await (Object.hasOwn(routes, at) ? routes[at] : routes.store)();
  }

  window.addEventListener("hashchange", render);
  await render();
})();
