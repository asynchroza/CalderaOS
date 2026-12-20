/* Small shared helpers for the prototypes: theme switch, segmented controls,
   switches, steppers. Production code will replace this with real components. */
(function () {
  function store(k, v) { try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch (e) { return null; } }

  var theme = store("caldera.theme") || "dark";
  function applyTheme(t) { document.documentElement.className = "theme-" + t; theme = t; store("caldera.theme", t); }
  applyTheme(theme);

  document.addEventListener("click", function (e) {
    var b = e.target.closest("[data-theme-toggle]");
    if (b) applyTheme(theme === "dark" ? "light" : "dark");

    var sw = e.target.closest(".switch");
    if (sw && !sw.disabled) sw.setAttribute("aria-checked", sw.getAttribute("aria-checked") === "true" ? "false" : "true");

    var sb = e.target.closest(".seg button");
    if (sb) {
      sb.parentElement.querySelectorAll("button").forEach(function (x) { x.setAttribute("aria-pressed", x === sb ? "true" : "false"); });
      sb.parentElement.dispatchEvent(new CustomEvent("change", { detail: sb.dataset.value || sb.textContent, bubbles: true }));
    }

    var st = e.target.closest("[data-step]");
    if (st) {
      var row = st.closest("[data-stepper]");
      var out = row.querySelector(".num, .num-input");
      var min = +row.dataset.min, max = +row.dataset.max, step = +row.dataset.inc || 5;
      var cur = parseFloat(out.value !== undefined && out.tagName === "INPUT" ? out.value : out.textContent) || 0;
      var next = Math.max(min, Math.min(max, cur + step * (+st.dataset.step)));
      if (out.tagName === "INPUT") out.value = next; else out.textContent = next;
      row.dispatchEvent(new CustomEvent("change", { detail: next, bubbles: true }));
    }
  });

  window.Caldera = { applyTheme: applyTheme, store: store };
})();
