/* CalderaOS roast chart + roast math reference implementation.
   The production app can use any chart library; the maths (RoR, TP detection,
   phases) is the behaviour the app must match. See SPEC.md → "Roast maths". */
(function () {
  var NS = "http://www.w3.org/2000/svg";

  /* Rate of rise in °C/min.
     ror(t) = (BT(t) − BT(t − windowSec)) × 60 / windowSec, then a centred moving
     average over `smooth` points. Not shown before TP + windowSec (pre-TP values
     are negative and meaningless). */
  function computeRoR(samples, opts) {
    opts = opts || {};
    var win = opts.windowSec || 30, smooth = opts.smooth || 5, startT = opts.startT || 0;
    var raw = [];
    for (var i = 0; i < samples.length; i++) {
      var s = samples[i];
      if (s.t < startT + win) continue;
      var j = i; while (j > 0 && samples[j].t > s.t - win) j--;
      var dt = s.t - samples[j].t; if (dt <= 0) continue;
      raw.push({ t: s.t, v: (s.bt - samples[j].bt) * 60 / dt });
    }
    var out = [], h = Math.floor(smooth / 2);
    for (var k = 0; k < raw.length; k++) {
      var a = Math.max(0, k - h), b = Math.min(raw.length - 1, k + h), sum = 0;
      for (var m = a; m <= b; m++) sum += raw[m].v;
      out.push({ t: raw[k].t, v: sum / (b - a + 1) });
    }
    return out;
  }

  /* Turning point: lowest BT after CHARGE. Confirmed (and auto-marked) once BT has
     risen at least `riseC` above that minimum for `holdSec` seconds. Returns null
     until confirmed. */
  function detectTP(samples, opts) {
    opts = opts || {};
    var riseC = opts.riseC || 1.0, holdSec = opts.holdSec || 10;
    var min = null, aboveSince = null;
    for (var i = 0; i < samples.length; i++) {
      var s = samples[i];
      if (!min || s.bt < min.bt) { min = s; aboveSince = null; continue; }
      if (s.bt >= min.bt + riseC) {
        if (aboveSince === null) aboveSince = s.t;
        if (s.t - aboveSince >= holdSec) return { t: min.t, bt: min.bt, confirmedAt: s.t };
      } else aboveSince = null;
    }
    return null;
  }

  /* Phases: drying = CHARGE→DRY_END, maillard = DRY_END→FC_START,
     development = FC_START→DROP (or now). DTR = development / total. */
  function phases(events, nowT) {
    var e = {}; (events || []).forEach(function (x) { e[x.type] = x.t; });
    var end = e.drop != null ? e.drop : nowT;
    var out = { total: end || 0, drying: null, maillard: null, development: null, dtr: null };
    if (e.dry_end != null) out.drying = e.dry_end;
    else if (end) out.drying = end;
    if (e.dry_end != null) out.maillard = (e.fc_start != null ? e.fc_start : end) - e.dry_end;
    if (e.fc_start != null) { out.development = end - e.fc_start; out.dtr = out.development / end; }
    return out;
  }

  function fmt(sec) { sec = Math.max(0, Math.round(sec)); return Math.floor(sec / 60) + ":" + String(sec % 60).padStart(2, "0"); }

  function el(tag, attrs, parent) {
    var n = document.createElementNS(NS, tag);
    for (var k in attrs) n.setAttribute(k, attrs[k]);
    if (parent) parent.appendChild(n);
    return n;
  }

  /* render(svg, { samples, events, reference, nowT, show:{bt,et,ror,ref}, tMax, tempMin, tempMax }) */
  function render(svg, o) {
    o = o || {};
    var show = Object.assign({ bt: true, et: true, ror: true, ref: true }, o.show || {});
    var samples = o.samples || [], events = o.events || [];
    var last = samples.length ? samples[samples.length - 1].t : 0;
    var tMax = Math.max(o.tMax || 720, last + 60);
    var tMin = o.tempMin || 60, tTop = o.tempMax || 270;
    var X = function (t) { return 40 + t * (945 / tMax); };
    var Y = function (v) { return 460 - (v - tMin) * (430 / (tTop - tMin)); };
    var YR = function (r) { return 460 - r * (430 / 30); };
    while (svg.firstChild) svg.removeChild(svg.firstChild);
    svg.setAttribute("viewBox", "0 0 1000 500");

    var g = el("g", { stroke: "var(--grid)", "stroke-width": 1 }, svg);
    var tl = el("g", { "font-size": 10, fill: "var(--mu)", "font-family": "Inter, sans-serif" }, svg);
    for (var v = 270; v >= tMin; v -= 50) {
      el("line", { x1: 40, x2: 985, y1: Y(v), y2: Y(v) }, g);
      el("text", { x: 34, y: Y(v) + 3.5, "text-anchor": "end" }, tl).textContent = v;
    }
    [10, 20].forEach(function (r) { el("text", { x: 983, y: YR(r) - 5, "text-anchor": "end" }, tl).textContent = r; });
    el("text", { x: 983, y: YR(30) - 5, "text-anchor": "end" }, tl).textContent = "30 °/min";
    for (var m = 0; m * 60 <= tMax; m += 2) {
      el("text", { x: X(m * 60), y: 492, "text-anchor": m === 0 ? "start" : "middle" }, tl).textContent = m + ":00";
    }

    function path(points, ys, key, attrs) {
      if (!points.length) return;
      var d = "M" + points.map(function (p) { return X(p.t).toFixed(1) + " " + ys(p[key]).toFixed(1); }).join(" L");
      el("path", Object.assign({ d: d, fill: "none", "stroke-linejoin": "round" }, attrs), svg);
    }
    if (show.ref && o.reference) path(o.reference.samples, Y, "bt", { stroke: "var(--mu)", "stroke-width": 1.5, "stroke-dasharray": "4 5" });
    if (show.et) path(samples, Y, "et", { stroke: "var(--et)", "stroke-width": 2.2 });
    if (show.ror) {
      var tp = events.filter(function (e) { return e.type === "tp"; })[0];
      if (tp) path(computeRoR(samples, { startT: tp.t }), YR, "v", { stroke: "var(--ror)", "stroke-width": 1.8 });
    }
    if (show.bt) path(samples, Y, "bt", { stroke: "var(--bt)", "stroke-width": 3 });

    var labels = { tp: "TP", dry_end: "Dry end", fc_start: "FC", sc_start: "SC" };
    events.forEach(function (e) {
      if (!labels[e.type]) return;
      el("circle", { cx: X(e.t), cy: Y(e.bt), r: 4, fill: "var(--s1)", stroke: "var(--bt)", "stroke-width": 2 }, svg);
      var t = el("text", { x: X(e.t), y: Y(e.bt) + 20, "text-anchor": "middle", "font-size": 10, "font-weight": 600, fill: "var(--mu)", "font-family": "Inter, sans-serif" }, svg);
      t.textContent = labels[e.type] + (e.type === "tp" ? " " + fmt(e.t) : "");
    });
    if (o.nowT != null && samples.length) {
      var s = samples[samples.length - 1];
      el("line", { x1: X(s.t), x2: X(s.t), y1: 30, y2: 472, stroke: "var(--mu)", "stroke-dasharray": "2 3" }, svg);
      if (show.et) el("circle", { cx: X(s.t), cy: Y(s.et), r: 4, fill: "var(--et)" }, svg);
      if (show.bt) el("circle", { cx: X(s.t), cy: Y(s.bt), r: 5.5, fill: "var(--bt)" }, svg);
    }
    return { X: X, Y: Y };
  }

  window.CalderaChart = { render: render, computeRoR: computeRoR, detectTP: detectTP, phases: phases, fmt: fmt };
})();
