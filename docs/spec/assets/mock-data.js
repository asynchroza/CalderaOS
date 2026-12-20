/* Mock data for the prototypes. Shapes here are the ones the real app should use
   (see SPEC.md → "Data formats"). Generated procedurally so the curves look like a
   real light roast on a Kaleido M2 Lite. Times are seconds since CHARGE. */
(function () {
  function bt(t, k) {                      // bean temperature model, k = small variation
    k = k || 0;
    if (t <= 68) { var s = t / 68; return 91 + (200 - 91) * Math.pow(1 - s, 2.2); }
    var T = 91, x = 68, dt = 1;
    while (x < t) {
      var m = (x - 68) / 60;
      var r = (26 + k) * Math.exp(-0.14 * m) * (1 - Math.exp(-m / 0.35));
      if (x > 477) r *= 0.82;                // flick damping after first crack
      T += r * dt / 60; x += dt;
    }
    return T;
  }
  function et(t) {
    var m = t / 60;
    if (m < 0.6) return 228 - 55 * (m / 0.6);
    return 173 + 75 * (1 - Math.exp(-(m - 0.6) / 1.9)) - 3 * Math.exp(-Math.pow((m - 8.25) / 0.35, 2));
  }
  function round1(v) { return Math.round(v * 10) / 10; }
  function makeRoast(dropT, k) {
    var samples = [];
    for (var t = 0; t <= dropT; t++) {
      var heat = t < 268 ? 70 : t < 411 ? 60 : t < 480 ? 45 : 35;
      var air = t < 480 ? 30 : 60;
      samples.push({ t: t, bt: round1(bt(t, k)), et: round1(et(t)), heat: heat, air: air, drum: 60, target: t < 1 ? 200 : 250 });
    }
    return samples;
  }
  function at(samples, t) { return samples[Math.min(samples.length - 1, Math.round(t))].bt; }

  var s48 = makeRoast(570, 0);
  var s41 = makeRoast(570, -0.6);

  var feed = makeRoast(780, 0);

  window.CALDERA_MOCK = {
    liveFeed: feed,   /* used by the roast-screen simulation: what the probes would report second by second */
    machine: { id: "kaleido-m2-lite", name: "Kaleido M2 Lite", connection: "usb", port: "/dev/tty.usbserial-1410", sampleRateHz: 2 },
    roast: {
      id: "r_048", batch: 48, startedAt: "2026-12-20T10:42:00+02:00",
      coffee: "Ethiopia Guji natural", greenWeightG: 150, roastedWeightG: 130,
      profileId: "p_guji_light", referenceRoastId: "r_041",
      samples: s48,
      events: [
        { type: "charge", t: 0, bt: at(s48, 0) },
        { type: "tp", t: 68, bt: at(s48, 68), auto: true },
        { type: "dry_end", t: 268, bt: at(s48, 268) },
        { type: "fc_start", t: 480, bt: at(s48, 480) },
        { type: "drop", t: 570, bt: at(s48, 570) }
      ]
    },
    reference: {
      id: "r_041", batch: 41, coffee: "Ethiopia Guji natural", samples: s41,
      events: [
        { type: "charge", t: 0, bt: at(s41, 0) }, { type: "tp", t: 68, bt: at(s41, 68), auto: true },
        { type: "dry_end", t: 270, bt: at(s41, 270) }, { type: "fc_start", t: 480, bt: at(s41, 480) },
        { type: "drop", t: 570, bt: at(s41, 570) }
      ]
    }
  };
})();
