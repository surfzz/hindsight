// Runs before the app's code and styles load. It paints the loading screen in the colours
// the app saved last time (src/lib/theme.ts saves them), then shows the window as soon as
// that screen is on it, instead of keeping the window hidden until the whole app is ready.
(function () {
  var root = document.documentElement;
  try {
    var saved = JSON.parse(localStorage.getItem("hindsight-boot") || "null");
    // The window passes the theme it opened with; colours saved for another theme are not used.
    var wanted = window.__HS_THEME;
    if (saved && saved.vars && (wanted === undefined || saved.key === wanted)) {
      root.dataset.theme = saved.theme;
      root.dataset.accent = saved.accent;
      root.dataset.scheme = saved.scheme;
      if (saved.layout) root.dataset.layout = saved.layout;
      for (var name in saved.vars) root.style.setProperty(name, saved.vars[name]);
    }
  } catch (e) {
    // Without saved colours the loading screen is the window's own background colour.
  }

  var shown = false;
  function show() {
    if (shown) return;
    shown = true;
    var ipc = window.__TAURI_INTERNALS__;
    if (!ipc) return;
    window.__hsShown = true;
    ipc.invoke("ui_ready").catch(function () {
      window.__hsShown = false;
    });
  }
  // Two frames: the loading screen has been painted once the second one starts.
  requestAnimationFrame(function () {
    requestAnimationFrame(show);
  });
  setTimeout(show, 250);
})();
