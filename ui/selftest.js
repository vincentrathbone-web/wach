// Debug-only self-test (WACH_SELFTEST=1 with a debug build). Drives the UI
// the way a user would and checks where Rust actually put each webview.
"use strict";

window.WACH_SELFTEST = async function (api) {
  const { S, L, invoke, sleep } = api;
  const log = (line) => invoke("debug_log", { line });
  let fails = 0;
  const check = (name, ok, extra = "") => {
    if (!ok) fails++;
    return log(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  };
  const bounds = () => invoke("debug_bounds");
  const shown = (b, id) => b[id] && b[id][0] > -1000;
  const settle = () => sleep(500);
  const ids = S.cfg.accounts.map((a) => a.id);
  const [A, B, C] = ids;

  await log(`start: ${ids.length} accounts`);
  const t0 = Date.now();
  let b = await bounds();
  while (Object.keys(b).length < ids.length && Date.now() - t0 < 30000) { await sleep(250); b = await bounds(); }
  await log(`all webviews up after ${Date.now() - t0} ms`);
  await settle();
  b = await bounds();
  const rest = ids.filter((id) => id !== L().left && id !== L().right);
  await check("split shows left+right, parks the rest", shown(b, L().left) && shown(b, L().right) && rest.every((id) => !shown(b, id)), JSON.stringify(b));
  await check("left pane is left of right pane", b[L().left][0] < b[L().right][0]);

  const [l0, r0] = [L().left, L().right];
  api.swapPanes(); await settle(); b = await bounds();
  await check("swap exchanges panes", L().left === r0 && L().right === l0 && b[r0][0] < b[l0][0]);

  api.toggleSplit(); await settle(); b = await bounds();
  const f = L().focused === 0 ? L().left : L().right;
  const o = L().focused === 0 ? L().right : L().left;
  await check("single shows only the focused account", shown(b, f) && !shown(b, o));
  api.toggleSplit(); await settle(); b = await bounds();
  await check("split again shows both", shown(b, f) && shown(b, o));

  api.showInFocused(C); await settle(); b = await bounds();
  await check("rail click puts account in focused pane", (L().focused === 0 ? L().left : L().right) === C && shown(b, C));

  api.onShortcut({ action: "account", n: 1 }); await settle(); b = await bounds();
  await check("Ctrl+1 shows account 1 in focused pane", (L().focused === 0 ? L().left : L().right) === A && shown(b, A));

  api.onShortcut({ action: "other-pane" }); await settle();
  const fBefore = L().focused;
  api.onShortcut({ action: "other-pane" }); await settle();
  await check("Ctrl+Tab moves focus between panes", L().focused !== fBefore);

  api.settingsSheet(); await settle(); b = await bounds();
  await check("open sheet parks every webview", ids.every((id) => !shown(b, id)));
  api.closeSheet(); await settle(); b = await bounds();
  await check("closing sheet brings panes back", shown(b, L().left) && shown(b, L().right));

  // Divider: ratio 0.3 → left pane narrower than right.
  L().ratio = 0.3; api.commit(); await settle(); b = await bounds();
  await check("divider ratio changes pane widths", b[L().left][2] < b[L().right][2], `${b[L().left][2]} vs ${b[L().right][2]}`);
  L().ratio = 0.5; api.commit(); await settle();

  // Add, rename, remove an account through the real commands.
  let added = null;
  try {
    added = await invoke("add_account", { name: "  Selftest  ", color: "teal" });
    S.cfg.accounts.push(added);
    await check("add_account trims name and creates id", added.name === "Selftest" && /^[A-Za-z0-9_-]{12}$/.test(added.id));
  } catch (e) { await check("add_account", false, String(e)); }
  try { await invoke("add_account", { name: "x", color: "#ff0000" }); await check("add_account rejects bad colour", false); }
  catch { await check("add_account rejects bad colour", true); }
  try { await invoke("add_account", { name: "   ", color: "sky" }); await check("add_account rejects empty name", false); }
  catch { await check("add_account rejects empty name", true); }
  if (added) {
    await sleep(2500);
    b = await bounds();
    await check("new account webview exists and is parked", b[added.id] && !shown(b, added.id));
    const upd = await invoke("update_account", { id: added.id, patch: { name: "Renamed", notifications: false } });
    await check("update_account renames and toggles", upd.name === "Renamed" && upd.notifications === false);
    await invoke("remove_account", { id: added.id });
    S.cfg.accounts = S.cfg.accounts.filter((a) => a.id !== added.id);
    await sleep(500);
    b = await bounds();
    await check("remove_account closes its webview", !b[added.id]);
  }
  try { await invoke("place_panes", { panes: [{ id: A, rect: { x: -5, y: 0, w: 10, h: 10 } }] }); await check("place_panes rejects bad rect", false); }
  catch { await check("place_panes rejects bad rect", true); }
  api.commit(); await settle();

  const st = await invoke("get_state");
  await check("layout saved in Rust", st.config.layout.left === L().left && st.config.layout.right === L().right);

  // ---- Phase 3–4 (simulated events) ----
  const sim = (kind, id, n) => invoke("debug_simulate", { kind, id, n });
  await sim("title", A, 7); await sleep(300);
  await check("unread from title reaches the rail", S.unread[A] === 7 && document.querySelector(".rail-acc .badge")?.textContent === "7");
  await check("status bar shows total unread", document.getElementById("status-text").textContent.includes("7 unread"));
  await sim("unread", B, 3); await sleep(300);
  await check("second account adds to total", document.getElementById("status-text").textContent.includes("10 unread"));
  await sim("unread", A, 0); await sim("unread", B, 0); await sleep(300);
  await check("unread clears", !document.querySelector(".rail-acc .badge"));

  try { await sim("toast", A); await check("toast shows without error", true); }
  catch (e) { await check("toast shows without error", false, String(e)); }

  let z = await sim("zoom-in", A);
  await check("Ctrl+= zooms that account", Math.abs(z.zoom - 1.1) < 1e-9, String(z.zoom));
  z = await sim("zoom-reset", A);
  await check("Ctrl+0 resets zoom", z.zoom === 1);

  const placedBefore = (await bounds())[L().left];
  await sim("crash", L().left); await sleep(400);
  await check("renderer crash marks the account and reloads", S.crashed[L().left] === true && (await bounds())[L().left]);
  const victim = L().right;
  await sim("crash-browser", victim);
  let back = false;
  for (let i = 0; i < 60 && !back; i++) { await sleep(250); const bb = await bounds(); back = !!bb[victim] && shown(bb, victim); }
  await check("browser crash recreates the webview in its pane", back);
  await check("left pane unaffected by right pane's crash", JSON.stringify((await bounds())[L().left]) === JSON.stringify(placedBefore));
  await sim("crash", C); await sim("crash", C); await sim("crash", C);
  let limited = false;
  await api.listen("account-crashed", (p) => { if (p.id === C) limited = p.reloading === false; });
  await sim("crash", C); await sleep(300);
  await check("4th crash in a minute is not reloaded", limited);

  // ---- Tray settings, autostart, updates ----
  // The crash checks above leave a "stopped" message that would hide "muted".
  for (const k of Object.keys(S.crashed)) delete S.crashed[k];
  let s = await invoke("set_settings", { mute: "hour" }); await sleep(300);
  const now = Date.now() / 1000;
  await check("mute 1 hour sets about an hour", s.muted_until > now + 3500 && s.muted_until < now + 3700);
  await check("status bar says muted", document.getElementById("status-text").textContent.includes("muted"));
  s = await invoke("set_settings", { mute: "forever" });
  await check("mute until turned on", s.muted_until >= Number.MAX_SAFE_INTEGER);
  s = await invoke("set_settings", { mute: "off" }); await sleep(300);
  await check("unmute", s.muted_until === 0 && !document.getElementById("status-text").textContent.includes("muted"));
  try { await invoke("set_settings", { mute: "week" }); await check("bad mute choice rejected", false); }
  catch { await check("bad mute choice rejected", true); }

  // Never touch the installed WACH's start-up entry from a test build.
  if (await invoke("debug_link", { action: "autostart-foreign" })) {
    await log("SKIP autostart checks: the start-up entry belongs to the installed WACH");
    let refused = false;
    try { await invoke("set_settings", { autostart: true }); } catch { refused = true; }
    await check("test build refuses to change another WACH's start-up entry", refused && (await invoke("debug_link", { action: "autostart-foreign" })));
  } else {
    const before = S.settings.autostart;
    s = await invoke("set_settings", { autostart: true });
    await check("autostart on writes the Run entry", s.autostart === true);
    s = await invoke("set_settings", { autostart: false });
    await check("autostart off removes it", s.autostart === false);
    if (before) await invoke("set_settings", { autostart: true });
  }

  const u = await invoke("check_update");
  await check("update check answers", ["up-to-date", "available", "error"].includes(u.state), JSON.stringify(u));
  await sleep(200);
  const chip = document.getElementById("update-chip");
  await check("update chip only for a ready update", chip.hidden === (u.state !== "available"));
  // Placement: title bar, right after the brand, left of the layout switch.
  const wasHidden = chip.hidden, wasText = chip.textContent;
  chip.hidden = false;
  if (!wasText) chip.textContent = "Update 9.9.9 ready · Restart";
  const brand = document.querySelector("#titlebar .brand").getBoundingClientRect();
  const seg = document.querySelector("#titlebar .segmented").getBoundingClientRect();
  const c = chip.getBoundingClientRect();
  await check("update chip sits right of the logo in the title bar",
    chip.parentElement.id === "titlebar" && c.left > brand.right && c.right < seg.left && c.top >= 0 && c.bottom <= brand.bottom + 12,
    JSON.stringify({ chip: [c.left, c.right, c.top, c.bottom], brand: brand.right, seg: seg.left }));
  chip.hidden = wasHidden;
  chip.textContent = wasText;

  // Themes
  const tb = document.getElementById("btn-theme").getBoundingClientRect();
  const sbtn = document.getElementById("btn-settings").getBoundingClientRect();
  await check("theme button sits just above settings", tb.bottom <= sbtn.top && sbtn.top - tb.bottom < 24 && Math.abs(tb.left - sbtn.left) < 2);
  const appBg = () => getComputedStyle(document.documentElement).getPropertyValue("--app-bg").trim();
  await api.setTheme("night-signal"); // start from the default, whatever the test folder had
  await sleep(100);
  const night = appBg();
  const seen = new Set([night]);
  for (const id of ["glass", "daylight", "graphite", "ember", "contrast"]) {
    await api.setTheme(id);
    await sleep(100);
    const st = await invoke("get_state");
    const bg = appBg();
    await check(`theme ${id} applies and is saved`, document.documentElement.dataset.theme === id && st.config.settings.theme.name === id && !seen.has(bg), bg);
    seen.add(bg);
  }
  let bad = false;
  try { await invoke("set_settings", { theme: "nope" }); } catch (e) { bad = true; }
  await check("unknown theme rejected", bad && (await invoke("get_state")).config.settings.theme.name === "contrast");
  api.themeSheet();
  await sleep(150);
  const cardBgs = Array.from(document.querySelectorAll(".tp-win")).map((el) => getComputedStyle(el).backgroundColor);
  await check("theme picker shows 6 different previews", cardBgs.length === 6 && new Set(cardBgs).size === 6, cardBgs.join(" | "));
  const pb = await bounds();
  await check("theme picker parks every webview", Object.values(pb).every((r) => r[0] < -1000), JSON.stringify(pb));
  api.closeSheet();
  await api.setTheme("night-signal");
  await sleep(100);
  await check("back to Night Signal", !document.documentElement.dataset.theme && appBg() === night);

  // ---- New chat with any number, WhatsApp links from the browser (0.4) ----
  const nb = document.getElementById("btn-new").getBoundingClientRect();
  await check("new chat button sits above the theme button", nb.bottom <= tb.top && tb.top - nb.bottom < 24 && Math.abs(nb.left - tb.left) < 2);
  const cc = async (input, countryCode) => { try { return await invoke("check_chat", { input, countryCode }); } catch (e) { return { error: String(e) }; } };
  let r = await cc("082 123 4567", "+27");
  await check("local number gets the country code", r.kind === "chat" && r.phone === "27821234567" && r.display === "+27 821234567", JSON.stringify(r));
  r = await cc("+44 20 7946 0958", "27");
  await check("number with + keeps its own code", r.phone === "442079460958", JSON.stringify(r));
  r = await cc("https://wa.me/15555550123?text=Hi%20there", "");
  await check("pasted wa.me link is understood", r.phone === "15555550123" && r.text === "Hi there", JSON.stringify(r));
  r = await cc("call me maybe", "27");
  await check("letters are refused with a reason", !!r.error && !r.kind, JSON.stringify(r));
  r = await cc("082 123 4567", "");
  await check("local number without country code is refused", !!r.error, JSON.stringify(r));
  r = await cc("+44 20 7946 0958", "");
  await check("foreign number shows its own country code", r.display === "+44 2079460958" && !r.warning, JSON.stringify(r));
  r = await cc("+42 9123 4567", "");
  await check("unknown country code gets a warning", r.kind === "chat" && !!r.warning, JSON.stringify(r));

  const navs = () => invoke("debug_link", { action: "navs" });
  const waitNav = async (id, part) => {
    for (let i = 0; i < 40; i++) { const n = (await navs())[id] || ""; if (n.includes(part)) return n; await sleep(100); }
    return (await navs())[id] || "";
  };
  api.newChatSheet(); await settle();
  b = await bounds();
  const radios = Array.from(document.querySelectorAll('#sheet [role="radio"]'));
  const focusedId = L().focused === 0 ? L().left : L().right;
  await check("new chat sheet parks every webview", ids.every((id) => !shown(b, id)));
  await check("new chat lists every account, focused pane's one picked",
    radios.length === ids.length && radios.find((x) => x.getAttribute("aria-checked") === "true")?.dataset.id === focusedId);
  await check("new chat puts the cursor in the number field", document.activeElement?.id === "chat-number");
  // Pick another account, type a local number and a message, open.
  const pick = ids.find((id) => id !== focusedId);
  document.querySelector(`#sheet [role="radio"][data-id="${pick}"]`).click();
  document.getElementById("chat-cc").value = "+27";
  const numEl = document.getElementById("chat-number");
  numEl.value = "082 123 4567";
  numEl.dispatchEvent(new Event("input"));
  document.getElementById("chat-text").value = "Hello from WACH";
  await sleep(300);
  await check("line under the number says what will open", document.getElementById("chat-line").textContent.includes("+27 821234567"));
  document.getElementById("chat-open").click();
  let nav = await waitNav(pick, "phone=27821234567");
  await check("Open chat loads WhatsApp's chat page in the picked account", nav === "https://web.whatsapp.com/send/?phone=27821234567&text=Hello+from+WACH", nav);
  await sleep(300); b = await bounds();
  await check("…and shows that account in the focused pane", !S.sheet && (L().focused === 0 ? L().left : L().right) === pick && shown(b, pick));
  await check("country code is remembered", (await invoke("get_state")).settings.country_code === "27");

  // A chat link from the browser, 3 accounts: the New chat box, filled in,
  // shows the number exactly as the link had it; then the same Open chat.
  await invoke("debug_link", { action: "incoming", arg: "whatsapp://send/?phone=15555550123&text=hello+there%0Asecond+line&type=phone_number&app_absent=0" });
  await sleep(500);
  const rows = Array.from(document.querySelectorAll('#sheet [role="radio"]'));
  await check("browser link opens the New chat box, filled in", S.sheet && document.getElementById("sheet-title").textContent === "Chat from a WhatsApp link"
    && document.getElementById("chat-number").value === "+15555550123" && rows.length === ids.length, document.getElementById("sheet-title").textContent);
  await check("…showing the number exactly as the link had it", document.querySelector("#chat-received .as-sent")?.textContent === "15555550123");
  await check("…and what will open", document.getElementById("chat-line").textContent.includes("+1 5555550123"), document.getElementById("chat-line").textContent);
  await check("…with the link's message, line breaks kept", document.getElementById("chat-text").value === "hello there\nsecond line", JSON.stringify(document.getElementById("chat-text").value));
  await check("…and the account choice takes the keyboard", document.activeElement?.getAttribute("role") === "radio" && document.activeElement.getAttribute("aria-checked") === "true");
  const target = rows[rows.length - 1].dataset.id;
  rows[rows.length - 1].click();
  document.getElementById("chat-open").click();
  nav = await waitNav(target, "phone=15555550123");
  await check("chosen account opens the chat", nav === "https://web.whatsapp.com/send/?phone=15555550123&text=hello+there%0Asecond+line", nav);
  await sleep(300); b = await bounds();
  await check("…in the focused pane", !S.sheet && (L().focused === 0 ? L().left : L().right) === target && shown(b, target));
  // A web designer's mistake: a local number. Shown and fixed with the
  // country code instead of the link doing nothing.
  await invoke("debug_link", { action: "incoming", arg: "https://wa.me/0821234567?text=Hi" });
  await sleep(500);
  await check("link with a local number still opens the box", S.sheet && document.getElementById("chat-number").value === "0821234567"
    && document.querySelector("#chat-received .as-sent")?.textContent === "0821234567" && document.getElementById("chat-received").textContent.includes("not a full number"));
  await check("…and the country code makes it a full number", document.getElementById("chat-line").textContent.includes("+27 821234567"), document.getElementById("chat-line").textContent);
  api.closeSheet();
  await invoke("debug_link", { action: "incoming", arg: "whatsapp://send?phone=CALL-NOW" });
  await sleep(500);
  await check("link with letters for a number says what's wrong", S.sheet && document.getElementById("chat-line").className === "error"
    && document.querySelector("#chat-received .as-sent")?.textContent === "CALL-NOW", document.getElementById("chat-line").textContent);
  document.getElementById("chat-open").click();
  await sleep(300);
  await check("…and won't open it", S.sheet && document.getElementById("sheet-title").textContent === "Chat from a WhatsApp link");
  api.closeSheet();
  await invoke("debug_link", { action: "incoming", arg: "https://chat.whatsapp.com/AbCdEfGhIjKlMnOpQrStUv" });
  await sleep(300);
  await check("group invite asks which account joins", document.getElementById("sheet-title").textContent === "Join a group");
  api.closeSheet();
  await check("a non-WhatsApp argument is ignored", (await invoke("debug_link", { action: "incoming", arg: "https://example.com/" })) === false && !S.sheet);
  const rt = await invoke("debug_link", { action: "roundtrip" });
  await check("link registration: register, then remove cleanly", rt.ok === true, JSON.stringify(rt));
  const st2 = await invoke("get_state");
  await check("settings report who opens WhatsApp links", ["wach", "other", "nobody"].includes(st2.settings.links) && st2.settings.open_links === true, JSON.stringify(st2.settings));

  // ---- What's new, before an update installs ----
  const realUpdate = S.update;
  S.update = { state: "available", version: "9.9.9", notes: ["New: Chat links show the number first.", "Fixed: Something small.", "Improved: Faster start.", "Plain line"] };
  api.renderUpdate();
  document.getElementById("update-chip").click();
  await settle();
  const items = Array.from(document.querySelectorAll("#whats-new li"));
  await check("update chip shows What's new first", S.sheet && document.getElementById("sheet-title").textContent === "What's new in WACH 9.9.9" && items.length === 4);
  await check("…each change tagged New, Fixed or Improved", ["New", "Fixed", "Improved"].every((t, i) => items[i].querySelector(".tag")?.textContent === t)
    && items[0].lastChild.textContent === "Chat links show the number first." && !items[3].querySelector(".tag"));
  await check("…with Update now ready on the keyboard", document.activeElement?.id === "whats-new-install");
  b = await bounds();
  await check("…and the webviews parked while it's open", ids.every((id) => !shown(b, id)));
  api.closeSheet();
  await check("Later leaves the update waiting", !S.sheet && S.update.state === "available");
  S.update = realUpdate; api.renderUpdate();

  await log(`done: ${fails === 0 ? "ALL PASS" : fails + " FAILED"}`);
  // Leave a sheet open so a screenshot can check it by eye
  // (WACH_SELFTEST_SHEET=settings, theme, new-chat, link or whats-new; default settings).
  const leave = (await invoke("get_state")).selftest_sheet;
  if (leave === "theme") api.themeSheet();
  else if (leave === "link") await invoke("debug_link", { action: "incoming", arg: "https://wa.me/27821234567?text=Hi%2C%20I%20saw%20your%20advert" });
  else if (leave === "whats-new") {
    S.update = { state: "available", version: "0.4.1", notes: ["New: Links show the number before the chat opens.", "Improved: Chat links work like New chat.", "Fixed: Links with a local number no longer do nothing.", "New: See what changed before you update."] };
    api.whatsNewSheet();
  }
  else if (leave === "new-chat") {
    api.newChatSheet();
    const n = document.getElementById("chat-number");
    n.value = "082 123 4567";
    n.dispatchEvent(new Event("input"));
    document.getElementById("chat-text").value = "Hi, I saw your advert";
  } else api.settingsSheet();
};
