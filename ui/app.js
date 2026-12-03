// WACH interface: title bar, account rail, two panes, sheets.
// The WhatsApp pages themselves are native webviews placed by Rust over the
// pane bodies; this file only tells Rust where those rectangles are.
"use strict";

const T = window.__TAURI_INTERNALS__;
const invoke = (cmd, args = {}) => T.invoke(cmd, args);
const listen = (event, cb) =>
  T.invoke("plugin:event|listen", { event, target: { kind: "Any" }, handler: T.transformCallback((e) => cb(e.payload)) });

const COLORS = ["sky", "violet", "mint", "amber", "rose", "teal"];
// Theme ids match ui/tokens.css and THEMES in src-tauri/src/rules.rs.
const THEMES = [
  ["night-signal", "Night Signal", "Deep navy with an electric-blue glow."],
  ["glass", "Glass", "Frosted, see-through window over your desktop."],
  ["daylight", "Daylight", "Light: cool white and crisp blue."],
  ["graphite", "Graphite", "Calm charcoal greys, quiet indigo."],
  ["ember", "Ember", "Warm cocoa and amber, easy at night."],
  ["contrast", "High Contrast", "Black, white and yellow. Clearest text."],
];
const SPLIT_MIN_WIDTH = 700;

const S = { cfg: null, unread: {}, maximized: false, sheet: false, crashed: {} };
const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "text") el.textContent = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat()) if (kid !== null && kid !== undefined && kid !== false) el.append(kid);
  return el;
}
function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", "#" + name);
  svg.append(use);
  return svg;
}
const initial = (name) => (Array.from(name.trim())[0] || "?").toUpperCase();
const accounts = () => S.cfg.accounts;
const acc = (id) => accounts().find((a) => a.id === id) || null;
const L = () => S.cfg.layout;
const sideId = (side) => (side === 0 ? L().left : L().right);
const setSide = (side, id) => { if (side === 0) L().left = id; else L().right = id; };
const split = () => L().split && window.innerWidth >= SPLIT_MIN_WIDTH;
const visibleSides = () => (split() ? [0, 1] : [L().focused]);

// ------------------------------------------------------------ layout actions

let saveTimer = 0;
function saveLayout() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(async () => {
    try { S.cfg.layout = await invoke("set_layout", { layout: L() }); } catch (e) { console.error(e); }
  }, 150);
}

function commit({ focus = false } = {}) {
  render();
  place();
  saveLayout();
  if (focus) focusPane(L().focused);
}

function focusPane(side) {
  const id = sideId(side);
  if (id && !S.sheet) invoke("focus_account", { id }).catch(() => {});
}

function assign(side, id) {
  const other = 1 - side;
  if (sideId(other) === id) setSide(other, sideId(side)); // it was in the other pane: swap
  setSide(side, id);
}

function showInFocused(id) {
  if (!acc(id)) return;
  assign(L().focused, id);
  commit({ focus: true });
}

function showInOther(id) {
  if (!acc(id)) return;
  L().split = true;
  assign(1 - L().focused, id);
  commit();
}

function swapPanes() {
  [L().left, L().right] = [L().right, L().left];
  commit({ focus: true });
}

function toggleSplit() {
  L().split = !L().split;
  if (L().split && !sideId(1 - L().focused)) {
    const free = accounts().find((a) => a.id !== sideId(L().focused));
    if (free) setSide(1 - L().focused, free.id);
  }
  commit({ focus: true });
}

function otherPane() {
  if (!split()) return;
  L().focused = 1 - L().focused;
  commit({ focus: true });
}

function setFocusedSide(side, { moveKeyboard = false } = {}) {
  if (L().focused === side) return;
  L().focused = side;
  render();
  saveLayout();
  if (moveKeyboard) focusPane(side);
}

function onShortcut(s) {
  if (S.sheet) return;
  switch (s.action) {
    case "toggle-split": return toggleSplit();
    case "other-pane": return otherPane();
    case "swap": return split() && swapPanes();
    case "account": { const a = accounts()[s.n - 1]; if (a) showInFocused(a.id); return; }
    case "new-chat": return newChatSheet();
  }
}

// ------------------------------------------------------------ placing the webviews

let placeQueued = false;
function place() {
  if (placeQueued) return;
  placeQueued = true;
  requestAnimationFrame(() => {
    placeQueued = false;
    const panes = [];
    if (!S.sheet) {
      for (const side of visibleSides()) {
        const id = sideId(side);
        if (!id || !acc(id)) continue;
        const r = $(`.pane[data-side="${side}"] .pane-body`).getBoundingClientRect();
        if (r.width < 1 || r.height < 1) continue;
        panes.push({ id, rect: { x: r.left, y: r.top, w: r.width, h: r.height } });
      }
    }
    invoke("place_panes", { panes }).catch((e) => console.error("place_panes", e));
  });
}

// ------------------------------------------------------------ rendering

function render() {
  const app = $("#app");
  app.classList.toggle("maximized", S.maximized);
  $("#btn-max use").setAttribute("href", S.maximized ? "#i-restore" : "#i-max");
  $("#btn-max").setAttribute("aria-label", S.maximized ? "Restore" : "Maximize");
  $("#btn-single").setAttribute("aria-pressed", String(!L().split));
  $("#btn-split").setAttribute("aria-pressed", String(L().split));
  document.documentElement.style.setProperty("--glow-size", S.cfg.settings.glow + "px");

  const panes = $("#panes");
  panes.classList.toggle("split", split());
  panes.classList.toggle("single", !split());
  panes.style.setProperty("--ratio", String(L().ratio));

  renderRail();
  for (const side of [0, 1]) renderPane(side);
  renderStatus();
}

function renderRail() {
  const list = $("#rail-list");
  list.replaceChildren(
    ...accounts().map((a, i) => {
      const where = a.id === sideId(L().focused) ? "in-focused" : split() && a.id === sideId(1 - L().focused) ? "in-other" : "";
      const n = S.unread[a.id] || 0;
      return h(
        "button",
        {
          type: "button",
          class: `rail-acc ${where}`,
          "data-color": a.color,
          title: `${a.name}${i < 9 ? `  (Ctrl+${i + 1})` : ""}\nClick: this pane · Ctrl+click: other pane · Right-click: options`,
          "aria-label": `${a.name}${n ? `, ${n} unread` : ""}`,
          onclick: (e) => (e.ctrlKey ? showInOther(a.id) : showInFocused(a.id)),
          onauxclick: (e) => { if (e.button === 1) showInOther(a.id); },
          oncontextmenu: (e) => { e.preventDefault(); accountSheet(a.id); },
        },
        initial(a.name),
        n ? h("span", { class: "badge", text: n > 999 ? "999+" : String(n) }) : null,
        a.notifications ? null : h("span", { class: "muted-mark" }, icon("i-bell-off")),
      );
    }),
  );
}

function renderPane(side) {
  const pane = $(`.pane[data-side="${side}"]`);
  pane.classList.toggle("focused", L().focused === side);
  const a = acc(sideId(side));
  const chip = $(".chip", pane);
  chip.dataset.color = a ? a.color : "";
  chip.setAttribute("aria-label", `Choose the account in the ${side ? "right" : "left"} pane`);
  chip.replaceChildren(
    ...[
      a ? h("span", { class: "avatar", text: initial(a.name) }) : null,
      h("span", { class: "name", text: a ? a.name : "Choose account" }),
      icon("i-chevron"),
    ].filter(Boolean), // replaceChildren would print null as text
  );
  const dot = $(".dot", pane);
  dot.className = "dot" + (!a ? " off" : S.crashed[a.id] ? " warn" : "");
  $(".side-label", pane).textContent = side ? "Right" : "Left";
  $('[data-act="reload"]', pane).hidden = !a;
  $('[data-act="new-chat"]', pane).hidden = !a;

  const empty = $(".empty", pane);
  if (accounts().length === 0) {
    const logo = icon("logo");
    logo.setAttribute("class", "logo");
    logo.setAttribute("aria-hidden", "true");
    empty.replaceChildren(
      logo,
      h("h3", { text: "Welcome to WACH" }),
      h("p", { text: "Add your first WhatsApp account. Each one gets its own private storage, so you can stay logged in to several at once." }),
      h("button", { type: "button", class: "btn primary", text: "Add account", onclick: addSheet }),
    );
  } else if (!a) {
    empty.replaceChildren(
      h("p", { text: "No account in this pane." }),
      h("button", { type: "button", class: "btn", text: "Choose account", onclick: () => pickSheet(side) }),
    );
  } else {
    empty.replaceChildren(h("p", { text: `Loading ${a.name}…` }));
  }
}

function renderStatus() {
  const n = accounts().length;
  const total = accounts().reduce((t, a) => t + (S.unread[a.id] || 0), 0);
  const crashed = accounts().find((a) => S.crashed[a.id]);
  $("#status .dot").className = "dot " + (crashed ? "warn" : n ? "ok" : "off");
  $("#status-text").textContent = crashed
    ? `${crashed.name} stopped — reloading`
    : n === 0
      ? "No accounts yet"
      : `${n} account${n === 1 ? "" : "s"}${total ? ` · ${total} unread` : ""}${muted() ? " · notifications muted" : " · each in its own storage"}`;
  renderUpdate();
}

const muted = () => (S.settings?.muted_until || 0) > Date.now() / 1000;

// Status-bar chip: only shows when there is something to say about updates.
function renderUpdate() {
  const chip = $("#update-chip");
  const u = S.update || { state: "idle" };
  const text = {
    available: `Update ${u.version} ready · Restart`,
    installing: "Installing update…",
    checking: "Checking for updates…",
  }[u.state];
  chip.hidden = !text;
  chip.textContent = text || "";
  chip.classList.toggle("quiet", u.state !== "available");
  chip.disabled = u.state !== "available";
}

/** "New: Links open in WACH." → a "New" tag and the rest. */
function changeItem(line) {
  const m = /^(new|improved|fixed|changed|removed)\s*:\s*(.+)$/i.exec(line);
  const kind = m && m[1][0].toUpperCase() + m[1].slice(1).toLowerCase();
  return h("li", {}, kind ? h("span", { class: "tag " + kind.toLowerCase(), text: kind }) : null, h("span", { text: m ? m[2] : line }));
}

/** Before an update installs (chip, tray, Settings): what changed, then Update now or Later. */
function whatsNewSheet() {
  const u = S.update;
  if (u?.state !== "available") return;
  const notes = u.notes || [];
  openSheet(`What's new in WACH ${u.version}`, [
    notes.length
      ? h("ul", { class: "changes", id: "whats-new" }, notes.map(changeItem))
      : h("p", { class: "note", text: "Small improvements and fixes." }),
    h("p", { class: "note", text: "WACH closes, updates and opens again by itself (a few seconds). You stay logged in." }),
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn", text: "Later", onclick: closeSheet }),
      h("button", { type: "button", class: "btn primary", id: "whats-new-install", text: "Update now", onclick: () => { closeSheet(); installUpdate(); } })),
  ]);
  $("#whats-new-install")?.focus();
}

async function installUpdate() {
  S.update = { state: "installing" };
  renderUpdate();
  try { await invoke("install_update"); }
  catch (e) { S.update = { state: "error", message: String(e) }; renderUpdate(); }
}

// ------------------------------------------------------------ sheets (modals)

function openSheet(title, body) {
  S.sheet = true;
  $("#sheet-title").textContent = title;
  $("#sheet-body").replaceChildren(...body);
  $("#sheet").hidden = false;
  place(); // moves the WhatsApp panes out of the way
  const first = $("#sheet input, #sheet button");
  if (first) first.focus();
}

function closeSheet() {
  if (!S.sheet) return;
  S.sheet = false;
  $("#sheet").hidden = true;
  render();
  place();
  focusPane(L().focused);
}

function colorPicker(current, onPick) {
  const wrap = h("div", { class: "swatches", role: "group", "aria-label": "Colour" });
  for (const c of COLORS) {
    wrap.append(
      h("button", {
        type: "button",
        class: "swatch",
        "data-color": c,
        "aria-label": c,
        "aria-pressed": String(c === current),
        onclick: (e) => {
          $$(".swatch", wrap).forEach((s) => s.setAttribute("aria-pressed", "false"));
          e.currentTarget.setAttribute("aria-pressed", "true");
          onPick(c);
        },
      }),
    );
  }
  return wrap;
}

function addSheet() {
  let color = COLORS[accounts().length % COLORS.length];
  const name = h("input", { type: "text", id: "acc-name", maxlength: "40", placeholder: "Work, Personal, Family…", autocomplete: "off" });
  const err = h("p", { class: "error" });
  const submit = async () => {
    try {
      const a = await invoke("add_account", { name: name.value, color });
      accounts().push(a);
      closeSheet();
      showInFocused(a.id);
    } catch (e) {
      err.textContent = String(e);
    }
  };
  name.addEventListener("keydown", (e) => { if (e.key === "Enter") submit(); });
  openSheet("Add account", [
    h("div", { class: "field" }, h("label", { for: "acc-name", text: "Name" }), name),
    h("div", { class: "field" }, h("span", { class: "label", text: "Colour" }), colorPicker(color, (c) => (color = c))),
    h("p", { class: "note", text: "WhatsApp will show a QR code. On your phone open WhatsApp → Settings → Linked devices → Link a device, and scan it." }),
    err,
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet }),
      h("button", { type: "button", class: "btn primary", text: "Add account", onclick: submit })),
  ]);
}

function accountSheet(id) {
  const a = acc(id);
  if (!a) return;
  let color = a.color;
  const name = h("input", { type: "text", id: "acc-name", maxlength: "40", value: a.name, autocomplete: "off" });
  const notif = h("input", { type: "checkbox", id: "acc-notif", checked: a.notifications });
  const media = h("input", { type: "checkbox", id: "acc-media", checked: a.media });
  const calls = h("input", { type: "checkbox", id: "acc-calls", checked: a.force_calling });
  const err = h("p", { class: "error" });
  const idx = accounts().indexOf(a);
  const move = async (to) => {
    await invoke("move_account", { id, to });
    accounts().splice(idx, 1);
    accounts().splice(to, 0, a);
    accountSheet(id);
  };
  let armed = false;
  const remove = h("button", {
    type: "button",
    class: "btn danger",
    text: "Remove account",
    onclick: async (e) => {
      if (!armed) {
        armed = true;
        e.currentTarget.classList.add("armed");
        e.currentTarget.textContent = "Click again to remove";
        return;
      }
      try {
        await invoke("remove_account", { id });
        S.cfg.accounts = accounts().filter((x) => x.id !== id);
        if (L().left === id) L().left = null;
        if (L().right === id) L().right = null;
        delete S.unread[id];
        closeSheet();
        saveLayout();
      } catch (er) {
        err.textContent = String(er);
      }
    },
  });
  const save = async () => {
    try {
      const updated = await invoke("update_account", {
        id,
        patch: { name: name.value, color, notifications: notif.checked, media: media.checked, force_calling: calls.checked },
      });
      Object.assign(a, updated);
      closeSheet();
    } catch (e) {
      err.textContent = String(e);
    }
  };
  name.addEventListener("keydown", (e) => { if (e.key === "Enter") save(); });
  openSheet(a.name, [
    h("div", { class: "field" }, h("label", { for: "acc-name", text: "Name" }), name),
    h("div", { class: "field" }, h("span", { class: "label", text: "Colour" }), colorPicker(color, (c) => (color = c))),
    h("div", {},
      h("label", { class: "toggle", for: "acc-notif" }, h("span", { text: "Notifications" }), notif),
      h("label", { class: "toggle", for: "acc-media" }, h("span", { text: "Microphone & camera (calls, voice notes)" }), media),
      h("label", { class: "toggle", for: "acc-calls" }, h("span", { text: "Experimental: force voice & video calls" }), calls),
      h("p", { class: "note", text: "Only for an account where WhatsApp hasn't switched on calls in the browser yet. It changes WhatsApp's page, which is against WhatsApp's rules (small risk to the account). Saving reloads this account." })),
    h("div", { class: "row" },
      h("button", { type: "button", class: "btn", text: "Move up", disabled: idx === 0, onclick: () => move(idx - 1) }),
      h("button", { type: "button", class: "btn", text: "Move down", disabled: idx === accounts().length - 1, onclick: () => move(idx + 1) }),
      h("button", { type: "button", class: "btn", text: "Reload", onclick: () => { invoke("reload_account", { id }); closeSheet(); } })),
    h("p", { class: "note", text: "Removing signs this account out of WACH and deletes its local data the next time WACH starts. Your chats stay on your phone." }),
    err,
    h("div", { class: "row end" }, remove,
      h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet }),
      h("button", { type: "button", class: "btn primary", text: "Save", onclick: save })),
  ]);
}

function pickSheet(side) {
  const items = accounts().map((a) =>
    h("button", {
      type: "button",
      class: "list-item" + (sideId(side) === a.id ? " current" : ""),
      "data-color": a.color,
      onclick: () => { L().focused = side; assign(side, a.id); closeSheet(); commit({ focus: true }); },
    },
    h("span", { class: "avatar", text: initial(a.name) }),
    h("span", { text: a.name }),
    h("span", { class: "meta", text: S.unread[a.id] ? `${S.unread[a.id]} unread` : sideId(1 - side) === a.id ? `in ${side ? "left" : "right"} pane` : "" })),
  );
  openSheet(`${side ? "Right" : "Left"} pane`, [
    h("div", { class: "list" }, items),
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn", text: "Add account", onclick: addSheet }),
      h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet })),
  ]);
}

function settingsSheet() {
  const st = S.cfg.settings;
  const tray = h("input", { type: "checkbox", id: "set-tray", checked: st.close_to_tray });
  const glow = h("input", { type: "range", id: "set-glow", min: "0", max: "48", step: "2", value: String(st.glow) });
  tray.addEventListener("change", () => { st.close_to_tray = tray.checked; invoke("set_settings", { closeToTray: tray.checked }); });

  const err = h("p", { class: "error" });
  const auto = h("input", { type: "checkbox", id: "set-auto", checked: !!S.settings?.autostart });
  auto.addEventListener("change", async () => {
    try { S.settings = await invoke("set_settings", { autostart: auto.checked }); err.textContent = ""; }
    catch (e) { err.textContent = String(e); }
    auto.checked = !!S.settings?.autostart;
  });

  // WhatsApp links from the browser (wa.me…) → WACH.
  const links = h("input", { type: "checkbox", id: "set-links", checked: !!S.settings?.open_links });
  const linkNote = h("p", { class: "note" });
  const linkBtn = h("button", { type: "button", class: "btn", text: "Choose WACH in Windows Settings", onclick: () => invoke("open_default_apps") });
  const renderLinks = () => {
    const s = S.settings || {};
    linkBtn.hidden = !(s.open_links && s.links === "other");
    linkNote.textContent = !s.open_links
      ? "WhatsApp links open WhatsApp Web in your browser."
      : s.links === "wach"
        ? "Click a wa.me link in your browser and WACH asks which account opens the chat. Your browser asks once first: tick “Always allow”."
        : s.links === "other"
          ? "Windows is set to open WhatsApp links with another app. Pick WACH for WhatsApp links in Windows Settings."
          : "Windows hasn't given WhatsApp links to WACH yet. Turn this off and on again.";
  };
  renderLinks();
  links.addEventListener("change", async () => {
    try { S.settings = await invoke("set_settings", { openLinks: links.checked }); err.textContent = ""; }
    catch (e) { err.textContent = String(e); }
    links.checked = !!S.settings?.open_links;
    renderLinks();
  });

  // New chat: a number that starts with 0 gets this country code.
  const showCc = () => (S.settings?.country_code ? "+" + S.settings.country_code : "");
  const ccIn = h("input", { type: "text", id: "set-cc", class: "short", inputmode: "numeric", maxlength: "4", autocomplete: "off", placeholder: "+27", value: showCc() });
  ccIn.addEventListener("change", async () => {
    try { S.settings = await invoke("set_settings", { countryCode: ccIn.value.replace(/\D/g, "") }); err.textContent = ""; }
    catch (e) { err.textContent = String(e); }
    ccIn.value = showCc();
  });

  // Business lookup: show a business number's name and picture in New chat.
  const biz = h("input", { type: "checkbox", id: "set-biz", checked: !!S.settings?.business_lookup });
  biz.addEventListener("change", async () => {
    try { S.settings = await invoke("set_settings", { businessLookup: biz.checked }); err.textContent = ""; }
    catch (e) { err.textContent = String(e); }
    biz.checked = !!S.settings?.business_lookup;
  });

  const mu = S.settings?.muted_until || 0;
  const current = !muted() ? "off" : mu >= Number.MAX_SAFE_INTEGER ? "forever" : "hour";
  const muteSeg = h("div", { class: "segmented wide", role: "group", "aria-label": "Mute all notifications" },
    [["off", "On"], ["hour", "Mute 1 hour"], ["forever", "Mute until I turn them on"]].map(([v, t]) =>
      h("button", {
        type: "button",
        "aria-pressed": String(v === current),
        text: t,
        onclick: async (e) => {
          S.settings = await invoke("set_settings", { mute: v });
          $$("button", muteSeg).forEach((b) => b.setAttribute("aria-pressed", "false"));
          e.currentTarget.setAttribute("aria-pressed", "true");
          renderStatus();
        },
      })));

  const updText = h("span", { class: "note", text: updateLine() });
  const updBtn = h("button", {
    type: "button",
    class: "btn",
    text: S.update?.state === "available" ? `Install ${S.update.version}` : "Check for updates",
    onclick: async () => {
      if (S.update?.state === "available") return whatsNewSheet();
      updBtn.disabled = true;
      updText.textContent = "Checking…";
      try { S.update = await invoke("check_update"); } catch (e) { S.update = { state: "error", message: String(e) }; }
      updText.textContent = updateLine();
      updBtn.disabled = false;
      updBtn.textContent = S.update?.state === "available" ? `Install ${S.update.version}` : "Check for updates";
      renderUpdate();
    },
  });
  glow.addEventListener("input", () => { st.glow = Number(glow.value); render(); });
  glow.addEventListener("change", () => invoke("set_settings", { glow: st.glow }));
  const keys = [
    ["Ctrl+\\", "Single / split"], ["Ctrl+Tab", "Other pane"], ["Ctrl+U", "Swap panes"],
    ["Ctrl+1…9", "Account 1–9 in this pane"], ["Ctrl + / − / 0", "Zoom this account"], ["Ctrl+click", "Open in the other pane"],
    ["Ctrl+N", "New chat with any number, in this pane's account"],
  ];
  openSheet("Settings", [
    h("label", { class: "toggle", for: "set-tray" }, h("span", { text: "Closing the window keeps WACH in the tray" }), tray),
    h("label", { class: "toggle", for: "set-auto" }, h("span", { text: "Start with Windows (in the tray, accounts load in the background)" }), auto),
    h("div", {},
      h("label", { class: "toggle", for: "set-links" }, h("span", { text: "Open WhatsApp links (wa.me) in WACH" }), links),
      linkNote,
      h("div", { class: "row" }, linkBtn)),
    h("label", { class: "toggle", for: "set-cc" }, h("span", { text: "Your country code, for new-chat numbers that start with 0 (empty: Windows' region)" }), ccIn),
    h("div", {},
      h("label", { class: "toggle", for: "set-biz" }, h("span", { text: "Show a business number's name and picture in New chat" }), biz),
      h("p", { class: "note", text: "Reads WhatsApp's public link page for the number you type (the page a wa.me link opens). Only business numbers show anything; personal numbers don't. Nothing runs inside WhatsApp Web." })),
    h("div", { class: "field" }, h("span", { class: "label", text: "Notifications from all accounts" }), muteSeg),
    h("div", { class: "field" }, h("label", { for: "set-glow", text: "Glow" }), glow),
    h("div", { class: "list" }, keys.map(([k, t]) => h("div", { class: "toggle" }, h("span", { text: t }), h("kbd", { text: k })))),
    h("div", { class: "toggle" }, updText, updBtn),
    err,
    h("p", { class: "note", text: `WACH ${S.version || ""} · each account is a separate WebView2 profile under %LOCALAPPDATA%\\app.wach.desktop. Updates come signed from GitHub. No telemetry.` }),
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn danger", text: "Quit WACH", onclick: () => invoke("window_cmd", { action: "quit" }) }),
      h("button", { type: "button", class: "btn primary", text: "Done", onclick: closeSheet })),
  ]);
}

// ------------------------------------------------------------ themes

const themeName = () => S.cfg.settings.theme?.name || "night-signal";

function applyTheme(name) {
  const root = document.documentElement;
  if (name === "night-signal") delete root.dataset.theme;
  else root.dataset.theme = name;
  // Glass without Windows 11's backdrop: same colours, solid.
  if (name === "glass" && !S.glassOk) root.dataset.solid = "";
  else delete root.dataset.solid;
}

async function setTheme(name) {
  applyTheme(name);
  S.cfg.settings.theme = { ...S.cfg.settings.theme, name };
  try { await invoke("set_settings", { theme: name }); } catch (e) { console.error("theme", e); }
}

function themePreview(id) {
  return h("div", { class: "tp", "data-theme-preview": id, "aria-hidden": "true" },
    h("div", { class: "tp-win" },
      h("div", { class: "tp-bar" }, h("i")),
      h("div", { class: "tp-body" },
        h("div", { class: "tp-rail" }, h("i"), h("i")),
        h("div", { class: "tp-panes" },
          h("div", { class: "tp-pane" }, h("b"), h("s")),
          h("div", { class: "tp-pane f" }, h("b"), h("s"))))));
}

function themeSheet() {
  const cards = THEMES.map(([id, name, mood]) =>
    h("button", {
      type: "button",
      class: "theme-card",
      "data-theme-id": id,
      "aria-pressed": String(themeName() === id),
      onclick: async (e) => {
        $$(".theme-card").forEach((c) => c.setAttribute("aria-pressed", "false"));
        e.currentTarget.setAttribute("aria-pressed", "true");
        await setTheme(id);
      },
    },
    themePreview(id),
    h("span", { class: "name", text: name }),
    h("span", { class: "note", text: id === "glass" && !S.glassOk ? "Solid here: see-through needs Windows 11." : mood })));
  openSheet("Theme", [
    h("div", { class: "theme-grid" }, cards),
    h("p", { class: "note", text: "Changes WACH's own window. The WhatsApp pages keep WhatsApp's own look; choose light or dark in WhatsApp's own settings." }),
    h("div", { class: "row end" }, h("button", { type: "button", class: "btn primary", text: "Done", onclick: closeSheet })),
  ]);
}

// ------------------------------------------------------------ new chat & WhatsApp links
// WhatsApp Web opens a chat from its own /send page, so opening one = Rust
// reloads that account on the page. Nothing is put into WhatsApp's page.

/** Where a new chat starts by default: the focused pane's account. */
const defaultAccount = () => (acc(sideId(L().focused)) ? sideId(L().focused) : accounts()[0]?.id || null);

function accountMeta(a) {
  if (a.id === sideId(L().focused)) return "this pane";
  if (split() && a.id === sideId(1 - L().focused)) return "other pane";
  return S.unread[a.id] ? `${S.unread[a.id]} unread` : "";
}

function accountRow(a, attrs) {
  return h("button", { type: "button", class: "list-item", "data-color": a.color, "data-id": a.id, ...attrs },
    h("span", { class: "avatar", text: initial(a.name) }),
    h("span", { text: a.name }),
    h("span", { class: "meta", text: accountMeta(a) }));
}

const short = (t, n = 60) => (t.length > n ? t.slice(0, n - 1) + "…" : t);

/** The line under the number: what pressing "Open chat" will do. */
function linkLine(l) {
  if (l.kind === "join") return "Joins the group from this invite link.";
  if (l.kind === "share") return `Lets you pick a chat to send “${short(l.text)}” to.`;
  return `Opens your chat with ${l.display} (the one you already have, or a new one)${l.text ? `, with “${short(l.text, 40)}” typed in` : ""}.`;
}

const regionNames = (() => { try { return new Intl.DisplayNames(["en"], { type: "region" }); } catch { return null; } })();
/** "ZA" → "South Africa". */
const countryName = (iso) => { try { return regionNames?.of(iso) || iso; } catch { return iso; } };
/** "ZA" → the flag (two regional letters, drawn by the bundled flag font). */
const flagOf = (iso) => String.fromCodePoint(...[...iso].map((c) => 0x1f1e6 + c.charCodeAt(0) - 65));

/**
 * The phone number box of New chat and of a chat link: one continuous number
 * (typing keeps only digits; a paste is cleaned in Rust: spaces, +, dashes,
 * brackets and "(0)" go, a pasted WhatsApp link gives its number), the
 * country's flag in front of it, and under it what will open or what's wrong.
 * `check(final)` resolves to the link it will open, or null. While someone is
 * still typing a too-short number, the reason shows quietly; on Open chat or
 * leaving the box it shows as an error.
 */
function numberBox(start = "", onEnter = () => {}) {
  const cc = S.settings?.country_code || "";
  const flag = h("span", { class: "flag", "aria-hidden": "true" });
  const input = h("input", {
    type: "text", id: "chat-number", inputmode: "numeric", maxlength: "20", autocomplete: "off", spellcheck: "false",
    placeholder: cc ? `Country code first (${cc}…), or 0 for +${cc}` : "Country code first, like 27…",
    value: String(start).replace(/\D/g, "").slice(0, 20),
  });
  const box = h("div", { class: "phone-box" }, flag, input);
  const idle = "Digits only; a pasted number is cleaned for you. The contact doesn't need to be saved.";
  const line = h("p", { class: "note", id: "chat-line", text: idle });
  const warn = h("p", { class: "note warn", id: "chat-warn", hidden: true });
  // A business number's name and picture, read from WhatsApp's public link
  // page (Settings switch, off by default). Personal numbers show nothing.
  const biz = h("div", { class: "biz-card", id: "chat-biz", hidden: true });
  let bizPhone = null, bizTimer = 0, bizSeq = 0;
  const clearBiz = () => { bizPhone = null; bizSeq++; clearTimeout(bizTimer); biz.hidden = true; biz.replaceChildren(); };
  const renderBiz = (b) => {
    biz.replaceChildren();
    if (!b) { biz.hidden = true; return; }
    const pic = b.picture
      ? h("img", { class: "biz-pic", src: b.picture, alt: "", referrerpolicy: "no-referrer" })
      : h("span", { class: "biz-pic empty", "aria-hidden": "true" });
    biz.append(pic, h("div", { class: "biz-info" },
      h("span", { class: "biz-name", text: b.name }),
      h("span", { class: "tag " + (b.official ? "verified" : "biz"), text: b.official ? "Verified business" : "Business" })));
    biz.hidden = false;
  };
  const scheduleBiz = (phone) => {
    if (!S.settings?.business_lookup) return clearBiz();
    if (phone === bizPhone) return; // already shown or in flight for this number
    bizPhone = phone;
    biz.hidden = true; biz.replaceChildren();
    clearTimeout(bizTimer);
    const mine = ++bizSeq;
    bizTimer = setTimeout(async () => {
      let b = null;
      try { b = await invoke("lookup_business", { input: input.value }); } catch (e) { /* offline: show nothing */ }
      if (mine === bizSeq) renderBiz(b);
    }, 500);
  };
  const setFlag = (c) => {
    flag.textContent = c ? flagOf(c.iso) : "";
    box.title = c ? `${countryName(c.iso)} (+${c.code})` : "";
    box.classList.toggle("has-flag", !!c);
    box.dataset.country = c ? c.iso : "";
  };
  let seq = 0, link = null;
  const check = async (final = false) => {
    const mine = ++seq;
    const v = input.value;
    if (!v) {
      link = null; setFlag(null); warn.hidden = true; clearBiz();
      line.className = final ? "error" : "note";
      line.textContent = final ? "Type a phone number." : idle;
      return null;
    }
    let r;
    try { r = await invoke("check_chat", { input: v }); } catch (e) { r = { error: String(e) }; }
    if (mine !== seq) return link;
    setFlag(r.country);
    link = r.link || null;
    const where = r.country ? `${countryName(r.country.iso)} · ` : "";
    const quiet = r.short && !final;
    if (link) {
      line.className = "note";
      line.textContent = where + linkLine(link);
      warn.textContent = link.warning || "";
      warn.hidden = !link.warning || quiet;
      // Look up a complete number only (not one still being typed).
      if (r.short) clearBiz(); else scheduleBiz(link.phone);
    } else {
      line.className = quiet ? "note" : "error";
      line.textContent = where + (r.error || "That doesn't look like a phone number.");
      warn.hidden = true;
      clearBiz();
    }
    return link;
  };
  input.addEventListener("input", () => {
    // Typing, dropping or autofill: keep only the digits, and the caret in place.
    const v = input.value, d = v.replace(/\D/g, "").slice(0, 20);
    if (d !== v) {
      const at = v.slice(0, input.selectionStart ?? v.length).replace(/\D/g, "").length;
      input.value = d;
      input.setSelectionRange(at, at);
    }
    check();
  });
  input.addEventListener("paste", async (e) => {
    const text = e.clipboardData?.getData("text") || "";
    e.preventDefault();
    const [from, to] = [input.selectionStart ?? input.value.length, input.selectionEnd ?? input.value.length];
    let d = "";
    try { d = await invoke("clean_number", { input: text }); } catch (err) { d = text.replace(/\D/g, ""); }
    input.setRangeText(d, from, to, "end");
    if (input.value.length > 20) input.value = input.value.slice(0, 20);
    check();
  });
  input.addEventListener("blur", () => { if (S.sheet) check(true); });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); onEnter(); } });
  return { box, input, line, warn, biz, check };
}

/**
 * New chat with any number, in one account: the pane's New chat button (or
 * Ctrl+N and the tray, for the focused pane's account). Only the number is
 * asked for.
 */
function newChatSheet(id = defaultAccount()) {
  if (!accounts().length) return addSheet();
  const a = acc(id) || acc(defaultAccount());
  const err = h("p", { class: "error" });
  let busy = false;
  const submit = async () => {
    if (busy) return;
    if (!(await nb.check(true))) { nb.input.focus(); return; }
    busy = true;
    try {
      await invoke("open_link", { id: a.id, target: nb.input.value });
      closeSheet();
      showInFocused(a.id);
    } catch (e) {
      err.textContent = String(e);
    }
    busy = false;
  };
  const nb = numberBox("", submit);
  openSheet(`New chat from ${a.name}`, [
    h("div", { class: "field" }, h("label", { for: "chat-number", text: "Phone number" }), nb.box, nb.line, nb.warn, nb.biz),
    h("p", { class: "note", text: `WhatsApp reloads ${a.name} to open the chat (a few seconds).` }),
    err,
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet }),
      h("button", { type: "button", class: "btn primary", id: "chat-open", text: "Open chat", onclick: submit })),
  ]);
  nb.input.focus();
}

/**
 * A chat link from the browser ({ link, number, text } from take_link): the
 * number exactly as the link had it, the same number box (filled in, so a
 * wrong number is easy to fix), the link's message, and which account opens it.
 */
function linkChatSheet(from) {
  const many = accounts().length > 1;
  const err = h("p", { class: "error" });
  let busy = false;
  const open = async (id) => {
    if (busy) return;
    if (!(await nb.check(true))) { nb.input.focus(); return; }
    busy = true;
    try {
      await invoke("open_link", { id, target: nb.input.value, text: from.text || null });
      closeSheet();
      showInFocused(id);
    } catch (e) {
      err.textContent = String(e);
    }
    busy = false;
  };
  const first = defaultAccount();
  // Enter in the box: with one account it opens; with several, the account list is next.
  const nb = numberBox(from.link?.phone || from.number, () => (many ? $("#sheet .list-item.current")?.focus() : open(first)));
  const received = h("p", { class: "note", id: "chat-received" },
    "Number in the link: ", h("span", { class: "as-sent", text: from.number }),
    from.link && !from.link.error ? "" : " (check it before opening)");
  openSheet("Chat from a WhatsApp link", [
    h("div", { class: "field" }, h("label", { for: "chat-number", text: "Phone number" }), nb.box, nb.line, nb.warn, nb.biz, received),
    from.text ? h("div", { class: "field" }, h("span", { class: "label", text: "Message from the link (typed in for you; you still press Send)" }), h("p", { class: "quote", id: "chat-text", text: from.text })) : null,
    many ? h("div", { class: "field" }, h("span", { class: "label", text: "Which account should start this chat?" }),
      h("div", { class: "list", id: "chat-accounts" }, accounts().map((a) => accountRow(a, { class: "list-item" + (a.id === first ? " current" : ""), onclick: () => open(a.id) })))) : null,
    h("p", { class: "note", text: "WhatsApp reloads that account to open the chat (a few seconds)." }),
    err,
    h("div", { class: "row end" },
      h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet }),
      many ? null : h("button", { type: "button", class: "btn primary", id: "chat-open", text: "Open chat", onclick: () => open(first) })),
  ].filter(Boolean)); // replaceChildren would print null as text
  nb.check(true);
  // The account is the question, so it takes the keyboard; with one account, the number.
  (many ? $("#sheet .list-item.current") : nb.input)?.focus();
}

/**
 * A WhatsApp link from the browser is waiting in Rust. A chat link (with a
 * number, good or not) opens the chat link box; invites and shares only ask
 * for the account.
 */
async function takeLink() {
  let l = null;
  try { l = await invoke("take_link"); } catch (e) { console.error("take_link", e); }
  if (!l) return;
  if (!accounts().length) {
    return openSheet("Open WhatsApp link", [
      h("p", { class: "note", text: "Add your WhatsApp account first, then click the link again." }),
      h("div", { class: "row end" },
        h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet }),
        h("button", { type: "button", class: "btn primary", text: "Add account", onclick: addSheet })),
    ]);
  }
  if (l.number) {
    // One account and a good number: nothing to choose or check.
    if (accounts().length === 1 && l.link && !l.link.error) return linkSheet(l.link);
    return linkChatSheet(l);
  }
  if (l.link) linkSheet(l.link);
}

/** Invites and shares (and a chat link with only one account). */
function linkSheet(l) {
  const err = h("p", { class: "error" });
  const open = async (id) => {
    try {
      await invoke("open_link", { id, target: l.target });
      closeSheet();
      showInFocused(id);
    } catch (e) {
      err.textContent = String(e);
      if (!S.sheet) openSheet("Couldn't open the link", [err, h("div", { class: "row end" }, h("button", { type: "button", class: "btn primary", text: "Close", onclick: closeSheet }))]);
    }
  };
  // One account: nothing to choose.
  if (accounts().length === 1) return open(accounts()[0].id);
  const title = { chat: `Chat with ${l.display}`, join: "Join a group", share: "Share a message" }[l.kind];
  const ask = { chat: "Which account should start this chat?", join: "Which account should join the group?", share: "Which account should send it?" }[l.kind];
  const first = defaultAccount();
  openSheet(title, [
    h("p", { class: "note", text: ask }),
    l.text ? h("p", { class: "quote", text: l.text }) : null,
    h("div", { class: "list" }, accounts().map((a) => accountRow(a, { class: "list-item" + (a.id === first ? " current" : ""), onclick: () => open(a.id) }))),
    err,
    h("div", { class: "row end" }, h("button", { type: "button", class: "btn", text: "Cancel", onclick: closeSheet })),
  ].filter(Boolean));
  $("#sheet .list-item.current")?.focus();
}

function updateLine() {
  const u = S.update || { state: "idle" };
  switch (u.state) {
    case "available": return `Version ${u.version} is ready to install.`;
    case "up-to-date": return `You have the latest version (${S.version}).`;
    case "checking": return "Checking…";
    case "installing": return "Installing…";
    case "error": return u.message;
    default: return `Version ${S.version}`;
  }
}

// ------------------------------------------------------------ wiring

function wire() {
  $("#btn-single").onclick = () => { if (L().split) toggleSplit(); };
  $("#btn-split").onclick = () => { if (!L().split) toggleSplit(); };
  $("#btn-min").onclick = () => invoke("window_cmd", { action: "minimize" });
  $("#btn-max").onclick = () => invoke("window_cmd", { action: "toggle-maximize" });
  $("#btn-close").onclick = () => invoke("window_cmd", { action: "close" });
  $("#btn-add").onclick = addSheet;
  $("#btn-settings").onclick = settingsSheet;
  $("#btn-theme").onclick = themeSheet;

  $("#titlebar").addEventListener("mousedown", (e) => {
    if (e.button !== 0 || e.target.closest("button")) return;
    if (e.detail === 2) invoke("window_cmd", { action: "toggle-maximize" });
    else invoke("window_cmd", { action: "drag" });
  });
  for (const el of $$("#edges [data-edge]")) {
    el.addEventListener("mousedown", (e) => {
      if (e.button === 0) invoke("window_resize", { edge: el.dataset.edge });
    });
  }

  for (const pane of $$(".pane")) {
    const side = Number(pane.dataset.side);
    $(".pane-head", pane).addEventListener("mousedown", () => setFocusedSide(side, { moveKeyboard: true }));
    pane.addEventListener("click", (e) => {
      const act = e.target.closest("[data-act]")?.dataset.act;
      if (act === "pick") pickSheet(side);
      else if (act === "swap") swapPanes();
      else if (act === "focus") { L().focused = side; L().split = false; commit({ focus: true }); }
      else if (act === "close") { L().focused = 1 - side; L().split = false; commit({ focus: true }); }
      else if (act === "reload" && sideId(side)) invoke("reload_account", { id: sideId(side) });
      // The chat opens in this pane's account, in this pane.
      else if (act === "new-chat" && sideId(side)) { setFocusedSide(side); newChatSheet(sideId(side)); }
    });
  }

  const divider = $("#divider");
  divider.addEventListener("pointerdown", (e) => {
    divider.setPointerCapture(e.pointerId);
    divider.classList.add("dragging");
  });
  divider.addEventListener("pointermove", (e) => {
    if (!divider.hasPointerCapture(e.pointerId)) return;
    const r = $("#panes").getBoundingClientRect();
    L().ratio = Math.min(0.8, Math.max(0.2, (e.clientX - r.left) / r.width));
    $("#panes").style.setProperty("--ratio", String(L().ratio));
    place();
  });
  divider.addEventListener("pointerup", (e) => {
    divider.releasePointerCapture(e.pointerId);
    divider.classList.remove("dragging");
    saveLayout();
  });
  divider.addEventListener("dblclick", () => { L().ratio = 0.5; commit(); });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && S.sheet) return closeSheet();
    if (!e.ctrlKey || e.altKey) return;
    // Same keys as shortcuts.rs (which handles them inside WhatsApp panes).
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key; // Caps Lock
    const map = e.shiftKey ? { Tab: "other-pane" } : { "\\": "toggle-split", Tab: "other-pane", u: "swap", n: "new-chat" };
    if (map[key]) { e.preventDefault(); onShortcut({ action: map[key] }); }
    else if (/^[1-9]$/.test(e.key)) { e.preventDefault(); onShortcut({ action: "account", n: Number(e.key) }); }
  });
  $("#sheet").addEventListener("mousedown", (e) => { if (e.target.id === "sheet") closeSheet(); });

  let lastSplit = null;
  new ResizeObserver(() => {
    if (lastSplit !== split()) { lastSplit = split(); render(); }
    place();
  }).observe($("#panes"));
}

async function main() {
  const st = await invoke("get_state");
  S.cfg = st.config;
  S.unread = st.unread || {};
  S.maximized = st.maximized;
  S.settings = st.settings;
  S.version = st.version;
  S.update = st.update;
  S.glassOk = !!st.glass_ok;
  applyTheme(themeName());
  // First run with accounts but no layout yet: fill the panes in order.
  if (!L().left && accounts()[0]) L().left = accounts()[0].id;
  if (!L().right && accounts()[1] && accounts()[1].id !== L().left) L().right = accounts()[1].id;

  wire();
  render();
  place();

  await listen("unread", ({ id, count }) => { S.unread[id] = count; renderRail(); renderStatus(); });
  await listen("show-account", (id) => { closeSheet(); showInFocused(id); });
  await listen("shortcut", onShortcut);
  await listen("account-focused", (id) => {
    const side = L().left === id ? 0 : L().right === id ? 1 : -1;
    if (side >= 0) setFocusedSide(side);
  });
  await listen("account-crashed", ({ id, reloading }) => {
    S.crashed[id] = true;
    render();
    setTimeout(() => { delete S.crashed[id]; render(); }, reloading ? 6000 : 30000);
  });
  await listen("relayout", () => place());
  await listen("link", takeLink);
  await listen("settings", (s) => { S.settings = s; renderStatus(); });
  await listen("update", (u) => { S.update = u; renderUpdate(); });
  $("#update-chip").onclick = whatsNewSheet;
  await listen("whats-new", whatsNewSheet);
  await listen("window-state", ({ maximized }) => {
    if (S.maximized !== maximized) { S.maximized = maximized; render(); }
  });

  if (st.selftest) {
    const s = document.createElement("script");
    s.src = "selftest.js";
    s.onload = () =>
      window.WACH_SELFTEST({
        S, L, invoke, listen, sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
        swapPanes, toggleSplit, showInFocused, onShortcut, settingsSheet, closeSheet, commit, themeSheet, setTheme,
        newChatSheet, whatsNewSheet, renderUpdate,
      }).catch((e) => invoke("debug_log", { line: "FAIL crashed: " + e }));
    document.head.append(s);
  } else {
    // Started by the browser for a WhatsApp link.
    takeLink();
  }
}

main().catch((e) => {
  document.body.textContent = "WACH could not start its interface: " + e;
});
