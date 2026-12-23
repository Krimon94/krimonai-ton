// Over TON a file of the site sometimes does not come (a 504 on the way, seen 2026-12-22
// in about 3 loads of 10). Then it is asked again, so that people see the site and not a
// white page. After 4 tries the page itself is asked anew, past every cache, once: a page
// kept from an older release names files that are gone (2026-12-21). Then a word and a
// button that does the same.
(function () {
  var tries = {};
  addEventListener(
    "error",
    function (e) {
      var old = e.target;
      if (!old || (old.tagName !== "SCRIPT" && old.tagName !== "LINK")) return;
      var place = old.tagName === "SCRIPT" ? "src" : "href";
      var url = old.getAttribute(place);
      if (!url) return;
      var base = url.split("?")[0];
      var n = (tries[base] || 0) + 1;
      tries[base] = n;
      if (n > 4) return fresh() || failed();
      setTimeout(function () {
        var again = document.createElement(old.tagName);
        for (var i = 0; i < old.attributes.length; i++) again.setAttribute(old.attributes[i].name, old.attributes[i].value);
        again.setAttribute(place, base + "?try=" + n);
        old.parentNode.replaceChild(again, old);
      }, 700 * n);
    },
    true,
  );
  function fresh(force) {
    var key = "kai-fresh";
    try {
      if (!force && sessionStorage.getItem(key)) return false;
      sessionStorage.setItem(key, "1");
    } catch (_) {}
    // Whatever else the address carries (a referral code) stays; only the old fresh word goes.
    var rest = location.search.replace(/[?&]fresh=\d+/, "").replace(/^&/, "?");
    var url = location.pathname + (rest ? rest + "&" : "?") + "fresh=" + Date.now() + location.hash;
    location.replace(url);
    return true;
  }
  // Some browsers and proxies keep the page of an older release although it says no-cache
  // (seen 2026-12-22 over TON): the page then names files that are not the newest. Once the
  // page is loaded, ask it anew past every cache; if it names another script, load it. Once
  // per script name, so a page that never matches cannot loop.
  addEventListener("load", function () {
    var running = document.querySelector('script[src*="assets/index-"]');
    if (!running || !window.fetch) return;
    fetch(location.pathname + "?fresh=" + Date.now(), { cache: "no-store", credentials: "omit" })
      .then(function (r) {
        return r.ok ? r.text() : "";
      })
      .then(function (html) {
        var named = /assets\/index-[A-Za-z0-9_-]+\.js/.exec(html);
        if (!named || (running.getAttribute("src") || "").indexOf(named[0]) !== -1) return;
        try {
          if (sessionStorage.getItem("kai-updated") === named[0]) return;
          sessionStorage.setItem("kai-updated", named[0]);
        } catch (_) {}
        fresh(true);
      })
      .catch(function () {});
  });
  addEventListener("load", function () {
    setTimeout(function () {
      try {
        if (document.getElementById("root").childNodes.length) sessionStorage.removeItem("kai-fresh");
      } catch (_) {}
    }, 3000);
  });
  function failed() {
    var root = document.getElementById("root");
    if (!root || root.childNodes.length) return;
    var lang = (navigator.language || "en").slice(0, 2);
    var words = {
      ru: ["Сеть TON сейчас не отвечает.", "Обновить"],
      zh: ["TON 网络暂时没有响应。", "刷新"],
    }[lang] || ["The TON network is not answering right now.", "Reload"];
    root.innerHTML =
      '<div style="font:16px system-ui,sans-serif;text-align:center;padding:40vh 24px 0">' +
      "<p></p><button style=\"font:inherit;padding:10px 20px\"></button></div>";
    root.querySelector("p").textContent = words[0];
    var button = root.querySelector("button");
    button.textContent = words[1];
    button.onclick = function () {
      fresh(true);
    };
  }
})();
