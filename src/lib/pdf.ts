// The one-page PDF report (spec §9). Always drawn light on white, whatever the theme.
import { jsPDF } from "jspdf";
import "svg2pdf.js";
import { createElement, createRef } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import regular from "@expo-google-fonts/inter/400Regular/Inter_400Regular.ttf?url";
import semibold from "@expo-google-fonts/inter/600SemiBold/Inter_600SemiBold.ttf?url";
import { RoastChart, type CSS_PALETTE } from "../components/RoastChart";
import type { Library } from "../ipc/bindings/Library";
import type { RoastDetail } from "../ipc/bindings/RoastDetail";
import { EVENTS, batchNumber, clock, longDate, loss, percent, temp, timeOfDay } from "./format";

const PAPER: typeof CSS_PALETTE = {
  grid: "#EFEFF2",
  text: "#6B6B70",
  bt: "#0B0B0D",
  et: "#1F66E5",
  ror: "#7B3FE0",
  ref: "#6B6B70",
  dot: "#FFFFFF",
  marker: "#EBEBEF",
  markerText: "#0B0B0D",
  selected: "#0B0B0D",
  selectedText: "#FFFFFF",
};

async function base64(url: string) {
  const bytes = new Uint8Array(await (await fetch(url)).arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

export async function roastPdf({ roast, ror, phases }: RoastDetail, library: Library): Promise<Uint8Array> {
  const unit = library.settings.unit;
  const doc = new jsPDF({ unit: "mm", format: unit === "F" ? "letter" : "a4" });
  for (const [file, url, style] of [["Inter-Regular.ttf", regular, "normal"], ["Inter-SemiBold.ttf", semibold, "bold"]]) {
    doc.addFileToVFS(file, await base64(url));
    doc.addFont(file, "Inter", style);
  }
  // The chart labels are weight 600; without this they fall back to a serif font.
  doc.addFont("Inter-SemiBold.ttf", "Inter", "normal", 600);

  const width = doc.internal.pageSize.getWidth();
  const height = doc.internal.pageSize.getHeight();
  const left = 15;
  const inner = width - 2 * left;
  let y = 20;
  const write = (text: string, x: number, at: number, size = 10, bold = false, gray = false) => {
    doc.setFont("Inter", bold ? "bold" : "normal");
    doc.setFontSize(size);
    doc.setTextColor(gray ? 107 : 11);
    doc.text(text, x, at);
  };

  write(doc.splitTextToSize(roast.coffee || "Roast", inner)[0], left, y, 18, true);
  y += 6;
  write(`${batchNumber(roast.batch)} · ${longDate(roast.startedAt)} · ${timeOfDay(roast.startedAt)} · ${roast.machine.name}`, left, y, 9, false, true);
  y += 4;

  const host = document.createElement("div");
  host.style.cssText = "position:absolute;left:-10000px;width:1000px";
  document.body.appendChild(host);
  const root = createRoot(host);
  try {
    const svg = createRef<SVGSVGElement>();
    flushSync(() =>
      root.render(createElement(RoastChart, { svgRef: svg, palette: PAPER, unit, label: "Roast curves", samples: roast.samples, events: roast.events, ror })),
    );
    const chart = inner / 2;
    await doc.svg(svg.current!, { x: left, y, width: inner, height: chart });
    y += chart + 8;
  } finally {
    root.unmount();
    host.remove();
  }

  const drop = roast.events.find((e) => e.type === "drop");
  const stats = [
    ["Total time", clock(phases.total)],
    ["Drop bean temp", temp(drop?.bt, unit)],
    ["Green → roasted", `${roast.greenWeightG} g → ${roast.roastedWeightG ? `${roast.roastedWeightG} g` : "—"}`],
    ["Weight loss", loss(roast.greenWeightG, roast.roastedWeightG)],
    ["Drying", phases.drying == null ? "—" : clock(phases.drying)],
    ["Maillard", phases.maillard == null ? "—" : clock(phases.maillard)],
    ["Development", phases.development == null ? "—" : clock(phases.development)],
    ["DTR", percent(phases.dtr)],
  ];
  stats.forEach(([name, value], i) => {
    const x = left + (i % 4) * (inner / 4);
    const at = y + Math.floor(i / 4) * 12;
    write(name, x, at, 8, false, true);
    write(value, x, at + 5, 11, true);
  });
  y += 28;

  write("Events", left, y, 11, true);
  y += 6;
  for (const e of roast.events) {
    write(EVENTS[e.type] + (e.auto ? " (auto)" : ""), left, y, 9);
    write(clock(e.t), left + 60, y, 9);
    write(temp(e.bt, unit), left + 80, y, 9);
    y += 5;
  }

  const names = [...new Set(roast.automationsRun.map((run) => library.rules.find((r) => r.id === run.ruleId)?.name ?? run.ruleId))];
  const sections: [string, string][] = [
    ["Automations that ran", names.join(", ")],
    ["Notes", roast.notes],
  ];
  for (const [title, body] of sections) {
    if (!body || y > height - 25) continue;
    y += 5;
    write(title, left, y, 11, true);
    y += 6;
    doc.setFont("Inter", "normal");
    doc.setFontSize(9);
    const lines: string[] = doc.splitTextToSize(body, inner);
    const fits = Math.max(1, Math.floor((height - 12 - y) / 4.5));
    const shown = lines.slice(0, fits);
    if (lines.length > fits) shown[fits - 1] = `${shown[fits - 1]} …`;
    for (const line of shown) {
      write(line, left, y, 9);
      y += 4.5;
    }
  }
  return new Uint8Array(doc.output("arraybuffer"));
}
