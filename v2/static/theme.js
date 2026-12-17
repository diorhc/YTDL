// Runs before the first paint so the page never flashes the wrong theme.
(function () {
  try {
    var saved = localStorage.getItem("theme");
    var theme = saved === "light" || saved === "dark" ? saved
      : (window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark");
    document.documentElement.dataset.theme = theme;
  } catch (e) { /* storage blocked: keep the default */ }
  // Text stays hidden until i18n.js has the page's language (never longer than 1.5 s)
  var root = document.documentElement;
  root.classList.add("i18n-wait");
  setTimeout(function () { root.classList.remove("i18n-wait"); }, 1500);
})();
