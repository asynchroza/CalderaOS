import { fireEvent, render, screen } from "@testing-library/react";
import { marked } from "marked";
import { describe, expect, it } from "vitest";
import { Markdown } from "../components/Markdown";
import { DOCS, SECTIONS, search } from "../lib/docs";
import { Help } from "../screens/Help";

const found = (query: string) => search(query, 3).map((h) => h.section.title);
const shown = (query: string) => search(query)[0].snippet.map((p) => p.text).join("");

describe("Searching the guides", () => {
  it("holds the guides in the order a new roaster would read them", () => {
    expect(DOCS.map((d) => d.title)).toEqual([
      "Your first roast",
      "Staying safe",
      "Making a profile",
      "Roasting with a profile",
      "Automations",
      "History",
      "Preheating and batches",
      "Roaster, cooling and settings",
    ]);
  });

  it("is written for someone who roasts, with no code, file paths or design history", () => {
    for (const doc of DOCS) {
      const types = new Set<string>();
      const text: string[] = [];
      marked.walkTokens(doc.tokens, (t) => {
        types.add(t.type);
        if (t.type === "text") text.push(t.text);
      });
      expect([...types].filter((t) => t === "code" || t === "codespan"), doc.id).toEqual([]);
      expect(text.join(" "), doc.id).not.toMatch(/\.(md|rs|tsx?|json)\b|\b(docs|src|crates)\/|\bRust\b|\bspec\b|pnpm|cargo/);
    }
  });

  it.each([
    ["how do I create my own profile", "Create your own profile"],
    ["what does ramp mean", "HOLD and RAMP"],
    ["how does auto work", "How Auto works"],
    ["how do I take over", "Take over"],
    ["how do automations work", "Automations"],
    ["what happens if bluetooth disconnects", "If the connection drops"],
  ])("answers %j", (question, section) => {
    expect(found(question)).toContain(section);
  });

  it("keeps the warnings a roaster needs", () => {
    expect(shown("what happens if bluetooth disconnects")).toContain("heater keeps its last setting");
    expect(DOCS.find((d) => d.id === "safety")).toBeTruthy();
    expect(SECTIONS.flatMap((s) => s.lines).join(" ")).toContain("Auto heat has never run on a real roaster");
  });

  it("forgives typos, endings and unfinished words", () => {
    expect(found("automaton")).toContain("Automations");
    expect(found("paus")).toContain("Change one control yourself");
    expect(found("ramping")).toContain("HOLD and RAMP");
  });

  it("finds nothing for nonsense or for filler alone", () => {
    expect(search("xqzv")).toEqual([]);
    expect(search("how do I the")).toEqual([]);
  });

  it("has a different address for every section", () => {
    expect(new Set(SECTIONS.map((s) => s.id)).size).toBe(SECTIONS.length);
  });
});

describe("Help tab", () => {
  const heading = (name: string) => screen.getByRole("heading", { level: 1, name });
  const type = (value: string) => fireEvent.change(screen.getByRole("searchbox", { name: "Search help" }), { target: { value } });

  it("shows a guide, and another from the contents", () => {
    render(<Help />);
    expect(heading("Your first roast")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Staying safe" }));
    expect(heading("Staying safe")).toBeTruthy();
  });

  it("opens the guide a result is in", () => {
    render(<Help />);
    type("hold and ramp");
    fireEvent.click(screen.getAllByRole("button", { name: /HOLD and RAMP/ })[0]);
    expect(heading("Making a profile")).toBeTruthy();
    type("xqzv");
    expect(screen.getByText(/Nothing found/)).toBeTruthy();
  });

  it("opens the first result on Enter", () => {
    render(<Help />);
    type("air temperature limit");
    fireEvent.submit(screen.getByRole("search"));
    expect(screen.queryByRole("heading", { level: 1, name: "Your first roast" })).toBeNull();
  });
});

describe("Links in a guide", () => {
  it("scrolls within the guide without leaving the tab, and leaves web links as text", () => {
    const followed: string[] = [];
    render(<Markdown tokens={marked.lexer("[Below](#below) and [elsewhere](https://example.com)")} idPrefix="x" onAnchor={(a) => followed.push(a)} />);
    const before = location.hash;
    fireEvent.click(screen.getByRole("link", { name: "Below" }));
    expect([followed, location.hash]).toEqual([["below"], before]);
    expect(screen.queryByRole("link", { name: "elsewhere" })).toBeNull();
  });
});
