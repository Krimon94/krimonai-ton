#!/usr/bin/env python3
"""Build user-journey-desktop.html from user-journey.html (mobile).

The mobile file is the source: texts, states, colours and icons live there.
This script puts the same content into the desktop layout (chats on the left,
chat in the middle, panel on the right) and holds only desktop differences.

Run after every change of the mobile mockup:  python3 docs/mockups/build-desktop.py
"""
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
src = (HERE / "user-journey.html").read_text()
BLOCK = re.compile(r"<(/?)(div|ol|ul)\b[^>]*>")


def blocks(html):
    """Top-level <div> blocks of a fragment as (class, outer, inner)."""
    out, depth, start = [], 0, None
    for m in BLOCK.finditer(html):
        if not m[1]:
            if depth == 0:
                start = m
            depth += 1
        else:
            depth -= 1
            if depth == 0:
                cls = re.search(r'class="([^"]*)"', start[0])
                out.append((cls[1] if cls else "", html[start.start():m.end()], html[start.end():m.start()]))
    return out


parts = []  # (section title, [(id, phone blocks, caption)])
for sec in re.split(r'<h2 class="part">', src)[1:]:
    title = sec[: sec.index("</h2>")]
    figs = []
    for m in re.finditer(r'<figure id="(\w+)">(.*?)<figcaption>(.*?)</figcaption>', sec, re.S):
        figs.append((m[1], blocks(blocks(m[2])[0][2]), m[3]))
    parts.append((title, figs))
by_id = {i: b for _, f in parts for i, b, _ in f}


def get(b, name):
    """First block whose first class is `name`: (class, outer, inner) or None."""
    return next((x for x in b if x[0].split(" ")[0] == name), None)


ic = lambda n: f'<svg><use href="#{n}"/></svg>'
CHATS = ["Sunset poster", "Payment channels explained", "Translate contract to Chinese", "Rust axum streaming question", "Trip plan, Georgia"]
PC = CHATS[1]


def side(kind="list", active=PC, menu=""):
    top = f'<div class="slogo">krimonai<span>.ton</span></div><div class="new">{ic("plus")}New chat</div>'
    find = f'<div class="find">{ic("search")}Search chats</div>'
    if kind == "guest":
        body = '<div class="snote">Connect your wallet to see your chats.</div>'
    elif kind == "empty":
        body = '<div class="snote"><b>No chats yet</b>Your chats will appear here. They follow your wallet: connect it on any device and they are back.</div>'
    elif kind == "search0":
        body = f'<div class="find typed">{ic("search")}solidity</div><div class="snote"><b>Nothing found</b>No chat matches "solidity".</div>'
    else:
        row = lambda c: f'<div class="ch{" on" if c == active else ""}"><span>{c}</span>{"<i class=more>⋯</i>" if c == active else ""}</div>'.replace("class=more", 'class="more"')
        body = find + '<div class="day">Today</div>' + "".join(map(row, CHATS[:2])) + '<div class="day">Earlier</div>' + "".join(map(row, CHATS[2:])) + menu
    return f'<aside class="side">{top}{body}</aside>'


# Desktop differences per screen. Anything not listed follows the general rules below.
#   side: list | empty | guest | search0    active: open chat    base: screen that supplies the chat behind a panel
#   page: the sheet fills the middle instead of a side panel      pop: the sheet is a popover above the input
#   coin, foot: paying coin and line under the input
#   dlg: replaces the dialog's HTML      cap: desktop caption      skip: covered by another desktop screen
QR = '<div class="qr">' + "".join(f'<i style="grid-area:{a}"></i>' for a in ("1/1/4/4", "1/7/4/10", "7/1/10/4")) + "".join(
    f'<u style="grid-area:{r}/{c}"></u>' for r in range(1, 10) for c in range(1, 10)
    if not (r < 4 and (c < 4 or c > 6)) and not (r > 6 and c < 4) and (r * 5 + c * 3 + r * c) % 7 in (0, 2, 5)) + "</div>"
D = {
    "S1": dict(side="guest", cap="<b>Guest.</b> New chat, the chat list and the input all open the wallet choice. Models and prices are open without login. The theme switch is in the top bar until login."),
    "S2": dict(side="guest", page=1, cap="<b>Models and prices.</b> Open to guests. Fills the middle, so the table is easy to compare. A click on a model opens its card."),
    "S1a": dict(side="guest", base="S1"),
    "S1b": dict(side="guest", base="S1", wide=1,
        dlg='<h3>Connect your wallet</h3><div class="sub">Your wallet is your account. No e-mail, no password.</div><div class="two"><div>' + QR + '<div class="sub center">Scan with the wallet on your phone</div></div><div class="list"><div class="li"><span class="t">MyTonWallet<small>Browser extension</small></span><span class="tag">INSTALLED</span></div><div class="li"><span class="t">TON Wallet<small>Browser extension</small></span><span class="chev"></span></div><div class="li"><span class="t">Wallet in Telegram</span><span class="chev"></span></div><div class="li"><span class="t">Tonkeeper</span><span class="chev"></span></div></div></div>',
        cap="<b>Choose a wallet.</b> On a computer the extension comes first, then a QR code for a wallet on the phone. The QR here is a drawing."),
    "S1c": dict(side="guest", base="S1",
        dlg='<div class="wait"><div class="spin"></div><h3>Confirm the login in MyTonWallet</h3><div class="sub">This is a signature, not a payment. It costs nothing.</div><div class="btn gray">Open the wallet again</div></div>',
        cap="<b>Login signature.</b> The extension opens its own window. With a wallet on the phone the text is \"Confirm the login on your phone\"."),
    "S1e": dict(side="guest"),
    "S3n": dict(side="empty", cap="<b>Connected, no money yet.</b> Typing and attachments work, Send is locked. Top up opens the Balance panel."),
    "S3a": dict(active=None),
    "S3": dict(active=CHATS[0], cap="<b>Connected chat.</b> Chats are always on the left; ⋯ shows on the open or hovered chat. Language, balance and domain are top right. The message column is at most 720 px wide."),
    "S3e": dict(active=None, cap="<b>Attachment.</b> The clip opens the file dialog of the system. <i class=\"gold\">●</i> A file can also be dropped on the chat or pasted."),
    "S3j": dict(active=CHATS[0]),
    "S3c": dict(pop=1, cap="<b>Model picker.</b> Opens above the input. The choice applies to this chat; a new chat starts with the last used model. ⓘ on hover opens the model card."),
    "S3d": dict(modal=1, cap="<b>Model card.</b> From ⓘ in the picker or a row in Models and prices. For a guest the button reads \"Connect wallet to start\"."),
    "S3b": dict(mid="talk"),
    "S4": dict(skip=1), "S4b": dict(side="empty", base="S3a", mid="base", cap="<b>No chats yet.</b> On desktop the empty list is a note on the left, and the middle is already a new chat."),
    "S4c": dict(mid="talk", menu='<div class="menu chatmenu"><div>Rename</div><div class="danger">Delete</div></div>', cap="<b>Chat menu.</b> ⋯ or a right click on a chat: Rename, Delete."),
    "S4r": dict(mid="talk"), "S4d": dict(mid="talk"),
    "S4e": dict(mid="talk", side="search0", cap="<b>Search, nothing found.</b> Search is always in the sidebar."),
    "S5e": dict(base="S3n", side="empty"), "S5g": dict(base="S3n", side="empty"), "S5f": dict(base="S3n", side="empty"),
    "S9b": dict(base="S3n", side="empty"),
    "S9": dict(base="S3n", side="empty",
        sheet='<div class="wait"><div class="spin"></div><h3>Confirm in MyTonWallet</h3><div class="sub">Top up $10 USDT · network fee ≈ 0.004 GRAM</div><div class="btn gray">Open the wallet again</div><div class="sub" style="margin-top:14px">This panel changes by itself when the wallet answers.</div></div>',
        cap="<b>Wallet confirmation.</b> Shown in the Balance panel while the extension asks the user. With a wallet on the phone: \"Confirm on your phone\". Then: confirmed → D5f; rejected or timed out → D9b."),
    "S5": dict(cap="<b>Balance.</b> A panel on the right, from the balance pill. The chat moves over and keeps working. × or a second click on the pill closes it."),
    "S3g": dict(foot="≈ <b>$0.30</b> · your balance is $0.12"),
    "S5d": dict(coin="gram"), "S12": dict(coin="gram"), "S12b": dict(coin="gram"), "S12c": dict(coin="gram"), "S12d": dict(coin="gram"),
    "S10": dict(cap="<b>Service unreachable.</b> The site cannot reach the gateway, or Withdraw all did not finish within a few minutes. The button opens D11 in the panel."),
    "S13": dict(side="guest", page=1), "S14": dict(side="guest", page=1),
}
OPEN_PROFILE = {"S6", "S6c", "S6d", "S7", "S7b", "S8", "S8b", "S8c"}
TALK = ('<div class="msg me">What happens to my money if I stop using the service?</div><div class="msg ai">It stays in your own channel contract. Nothing is charged while you do not send requests. Press Withdraw all in Balance, and the whole rest returns to your wallet.</div>'
        + '<div class="receipt"><i class="coin usdt" role="img" aria-label="USDT"></i>388 tokens · $0.0004 · receipt ›</div>')


def words(h):
    """Mobile wording -> desktop wording."""
    for a, b in (("Tap a channel", "Click a channel"), (">Share</span>", ">Copy</span>"),
                 ('<div class="sub" style="margin-top:-4px">In Telegram: Share opens Telegram\'s share sheet. Elsewhere this button is Copy.</div>', "")):
        h = h.replace(a, b)
    return h


def screen(i, b, cap):
    o = D.get(i, {})
    base = by_id[o.get("base", i)]
    sheet, pick = get(b, "sheet"), get(b, "picker")
    kind = o.get("side", "list")
    guest = "Connect</div>" in get(b, "top")[1] and kind == "guest"
    # middle column
    mid = get(base, "mid")
    mid = mid[2] if mid else ""
    if not guest and (o.get("mid") == "talk" or (sheet and "base" not in o) or (pick and not mid.strip()) or i == "S6b"):
        mid = TALK
    donor = base if get(base, "input") or any("lockbadge" in x[1] for x in base) else by_id["S1" if guest else "S3"]
    if sheet and "base" not in o and not guest:
        donor = by_id["S3"]
    if i == "S1e":
        donor = by_id["S1"]
    banner = get(b, "banner")
    dock = "".join(x[1] for x in donor if x[0].split(" ")[0] in ("snack", "chips", "input") or "lockbadge" in x[1])
    foot = get(donor, "foot")[2].replace("<br>", "</span><span>")
    if o.get("foot"):
        foot = o["foot"]
    if o.get("coin") == "gram":
        dock = dock.replace("coin usdt", "coin gram").replace('"USDT"', '"GRAM"')
    if 'class="hero"' in mid or 'class="empty"' in mid:
        center = f'<div class="stage">{mid}</div>'
    else:
        center = f'<div class="scroll"><div class="col">{mid}</div></div>'
    bar = get(b, "top")[2]
    bar = bar[bar.index("</div>") + 6:]  # drop the logo, it is in the sidebar
    active = o.get("active", PC)
    name = active if kind in ("list", "search0") and active else ""
    panel = modal = ""
    if sheet:
        body = words(o.get("sheet", sheet[2].strip()))
        body = re.sub(r'^<div class="grab"></div>\s*', "", body)
        if o.get("page"):
            center, dock, foot, name = f'<div class="scroll pg"><div class="col">{body}</div></div>', "", "", ""
        elif o.get("modal"):
            modal = f'<div class="picker auto">{body}</div>'
        else:
            m = re.match(r"<h3>(.*?)</h3>", body)
            head = m[1] if m else "Balance"
            back = '<span class="back">‹</span>' if i in OPEN_PROFILE - {"S6", "S6c", "S6d"} or i == "S11" else ""
            panel = f'<aside class="panel"><div class="phead"><h3>{back}{head}</h3><div class="x">{ic("x")}</div></div>{body[m.end():] if m else body}</aside>'
            if i in OPEN_PROFILE:
                bar = re.sub(r'<div class="pill"( style="[^"]*")?>', '<div class="pill open">', bar)
            else:
                bar = bar.replace("pill money", "pill money open")
    if pick:
        body = words(o.get("dlg", pick[2].strip())).replace('<div class="grab"></div>', "")
        cls = "pop" if o.get("pop") else "auto wide" if o.get("wide") else "auto"
        modal = f'<div class="picker {cls}">{body}</div>'
    dim = '<div class="dim"></div>' if modal and not o.get("pop") else ""
    did = "D" + i[1:]
    cap = re.sub(r"^<b>S\d+[a-z]? ", "<b>", o.get("cap", cap))
    cap = re.sub(r"\bS(\d+[a-z]?)\b", r"D\1", cap)
    return f'''<figure id="{did}">
  <div class="win"><div class="chrome"><i></i><i></i><i></i><span>krimonai.ton{"/terms" if i == "S13" else "/privacy" if i == "S14" else ""}</span></div>
    <div class="app">{side(kind, active, o.get("menu", ""))}
      <section class="main"><div class="hbar"><h2>{name}</h2>{bar}</div>{banner[1] if banner else ""}{center}{f'<div class="dock"><div class="col">{dock}<div class="foot"><span>{foot}</span></div></div></div>' if dock else ""}{modal if o.get("pop") else ""}</section>{panel}
      {dim}{"" if o.get("pop") else modal}
    </div></div>
  <figcaption><b class="id">{did}</b> {cap}</figcaption>
</figure>'''


CSS = """
  /* ---- desktop layout, on top of the shared mobile styles ---- */
  body { min-width: 1248px; }
  .page, h2.part { width: 1200px; max-width: none !important; margin-left: auto; margin-right: auto; padding-left: 0 !important; padding-right: 0 !important; }
  h2.part { font-size: 24px; margin-top: 56px; }
  figure { width: 1200px; margin: 28px auto 48px; }
  figcaption { font-size: 14px; line-height: 1.5; max-width: 980px; margin-top: 12px; }
  figcaption .id { color: var(--accent); margin-right: 4px; }
  .win { width: 1200px; height: 780px; background: var(--bg); border: 1px solid var(--line); border-radius: 14px; overflow: hidden; display: flex; flex-direction: column; }
  .chrome { height: 38px; flex: none; display: flex; align-items: center; gap: 8px; padding: 0 14px; background: var(--surface2); border-bottom: 1px solid var(--line); }
  .chrome i { width: 11px; height: 11px; border-radius: 50%; background: var(--line); }
  .chrome span { margin: 0 auto; padding: 4px 90px; border-radius: 8px; background: var(--bg); color: var(--muted); font-size: 12px; transform: translateX(-28px); }
  .app { flex: 1; min-height: 0; display: flex; position: relative; }
  .side { width: 272px; flex: none; background: var(--surface); border-right: 1px solid var(--line); display: flex; flex-direction: column; padding: 0 12px; position: relative; }
  .slogo { height: 60px; display: flex; align-items: center; padding: 0 8px; font-weight: 800; letter-spacing: -.3px; font-size: 18px; } .slogo span { color: var(--accent); }
  .new { height: 40px; border-radius: 12px; border: 1px solid var(--line); background: var(--surface2); display: flex; align-items: center; gap: 8px; padding: 0 10px; font-size: 14px; font-weight: 600; }
  .new svg, .find svg { width: 18px; height: 18px; flex: none; } .new svg { color: var(--accent); }
  .find { height: 36px; display: flex; align-items: center; gap: 8px; padding: 0 10px; color: var(--muted); font-size: 13px; margin-top: 6px; }
  .find.typed { color: var(--text); border: 1px solid var(--accent); border-radius: 10px; margin-top: 8px; }
  .day { font-size: 12px; color: var(--muted); padding: 14px 10px 6px; }
  .ch { display: flex; align-items: center; height: 38px; border-radius: 10px; padding: 0 10px; font-size: 14px; }
  .ch span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-right: auto; }
  .ch.on { background: var(--accent-soft); font-weight: 600; } .more { font-style: normal; }
  .snote { font-size: 13px; line-height: 1.5; color: var(--muted); padding: 16px 10px; } .snote b { display: block; color: var(--text); margin-bottom: 4px; }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; position: relative; }
  .hbar { height: 60px; flex: none; display: flex; align-items: center; gap: 8px; padding: 0 20px; }
  .hbar h2 { font-size: 15px; font-weight: 600; margin: 0 auto 0 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hbar .ic, .hbar .pill { height: 34px; } .hbar .ic { width: 34px; } .hbar .pill { padding: 0 14px; border-radius: 17px; }
  .pill.open { border-color: var(--accent); background: var(--accent-soft); }
  .stage { flex: 1; position: relative; }
  .scroll { flex: 1; min-height: 0; overflow: hidden; padding: 0 20px; display: flex; flex-direction: column; justify-content: flex-end; }
  .scroll.pg { justify-content: flex-start; padding-top: 8px; }
  .col { width: 100%; max-width: 720px; margin: 0 auto; }
  .pg h3 { font-size: 26px; margin: 0 0 14px; } .pg .li { font-size: 15px; padding: 13px 16px; } .pg .li .v { font-size: 13px; } .pg .sub { font-size: 13px; } .pg .search { padding: 11px 14px; font-size: 14px; margin-bottom: 12px; }
  .pg .chip { font-size: 13px; padding: 8px 14px; } .pg .prose { font-size: 15px; max-width: 620px; } .pg .prose h4 { font-size: 15px; } .pg .prose .sub { margin-bottom: 4px; }
  .hero p { font-size: 15px; } .hero a { font-size: 15px; } .empty p { font-size: 14px; max-width: 380px; } .empty .btn { padding: 11px 26px; }
  .msg { font-size: 15px; line-height: 1.5; padding: 10px 15px; border-radius: 18px; width: fit-content; max-width: 80%; margin: 14px 0; } .msg.ai { margin-bottom: 8px; }
  .media { width: 380px; height: 228px; border-radius: 16px; } .media.vid { height: 190px; width: 338px; } .media::after { font-size: 12px; left: 14px; bottom: 12px; }
  .receipt { font-size: 12px; margin-bottom: 4px; } .audio { width: 338px; } .making { margin-top: 14px; }
  .fail { font-size: 13px; padding: 12px 14px; width: fit-content; } .panel .fail, .picker .fail { width: auto; }
  .banner { margin: 0 auto 10px; width: calc(100% - 40px); max-width: 720px; font-size: 13px; padding: 12px 16px; }
  .dock { padding: 16px 20px 0; flex: none; } .dock .chips { padding: 0 0 10px; justify-content: center; } .dock .chip { font-size: 13px; padding: 8px 13px; }
  .dock .snack { position: static; margin: 0 0 10px; font-size: 13px; }
  .input { margin: 0; border-radius: 22px; padding: 14px 10px 10px; } .input .ph { font-size: 15px; height: 34px; padding-left: 8px; } .input .bar .pill { height: 34px; border-radius: 17px; padding: 0 14px; background: var(--surface2); }
  .att { padding: 0 8px 12px; font-size: 13px; }
  .dock .foot { display: flex; text-align: left; justify-content: space-between; flex-wrap: wrap; gap: 2px 12px; font-size: 12px; padding: 10px 8px 16px; }
  .panel { width: 372px; flex: none; background: var(--surface); border-left: 1px solid var(--line); padding: 0 20px 20px; overflow: hidden; position: relative; }
  .phead { height: 60px; display: flex; align-items: center; justify-content: space-between; } .phead h3 { margin: 0; font-size: 18px; }
  .phead .x { width: 34px; height: 34px; display: grid; place-items: center; color: var(--muted); margin-right: -8px; } .phead .x svg { width: 20px; height: 20px; }
  .back { color: var(--muted); font-size: 24px; line-height: 0; margin-right: 10px; position: relative; top: 1px; font-weight: 400; }
  .panel .seg { grid-template-columns: repeat(5, 1fr) 1.5fr; } .panel .seg div { font-size: 13px; }
  .panel .menu { top: 176px; right: 20px; } .side .chatmenu { top: 258px; right: -40px; z-index: 3; }
  .panel .wait { padding-top: 60px; }
  .win .dim { z-index: 4; }
  .win .picker { z-index: 5; width: 420px; left: 50%; right: auto; top: 50%; bottom: auto; transform: translate(-50%, -50%); border: 1px solid var(--line); border-radius: 20px; padding: 22px; box-shadow: 0 24px 60px var(--shadow); }
  .win .picker.wide { width: 620px; }
  .win .picker.pop { width: 460px; left: 108px; top: auto; bottom: 150px; transform: none; padding: 18px; max-height: 540px; }
  .two { display: grid; grid-template-columns: 210px 1fr; gap: 20px; align-items: center; margin: 14px 0; } .two .sub { margin-top: 8px; }
  .qr { width: 210px; height: 210px; padding: 16px; border-radius: 16px; background: #fff; display: grid; grid-template: repeat(9, 1fr) / repeat(9, 1fr); gap: 2px; }
  .qr i { border: 7px solid #0b1220; border-radius: 8px; } .qr u { background: #0b1220; border-radius: 3px; }
"""

head = src[: src.index('<header class="page">')]
head = head.replace("user journey mockup v", "user journey, desktop mockup, from mobile v").replace("</style>", CSS + "</style>", 1)
intro = """<header class="page">
  <div>
    <h1>KrimonAi.ton — user journey, desktop (mockup v0.4)</h1>
    <p>Same screens and states as the mobile mockup, wider: chats on the left, chat in the middle, Balance and Profile as a panel on the right. D5 here is S5 there. Built from <code>user-journey.html</code> by <code>build-desktop.py</code>: change texts in the mobile file. Spec: <code>docs/user-journey.md</code> v0.10. Example values are invented.</p>
  </div>
  <div class="themebtn" onclick="document.body.classList.toggle('light')"><span class="d">Dark</span><span class="l">Light</span></div>
</header>
<div class="legend page"><span>Gold marks = Claude's proposals, waiting for Denis</span></div>
"""
out, n = [head, intro], 0
for title, figs in parts:
    out.append(f'<h2 class="part">{title}</h2>')
    for i, b, cap in figs:
        if not D.get(i, {}).get("skip"):
            out.append(screen(i, b, cap))
            n += 1
out.append("</body>\n</html>\n")
(HERE / "user-journey-desktop.html").write_text("\n".join(out))
print(n, "desktop screens")
