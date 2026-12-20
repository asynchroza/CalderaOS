import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { DOCS, SECTIONS, search } from "../lib/docs";
import { Help } from "../screens/Help";

const found = (query: string) => search(query, 3).map((h) => h.section.title);
const shown = (query: string) => search(query)[0].snippet.map((p) => p.text).join("");

describe("Searching the guides", () => {
  it("puts the profile guide first and includes the others", () => {
    expect(DOCS.map((d) => d.title)).toEqual(["Profiles and following", "Adding a roaster"]);
  });

  it("answers a question in other words than the guide's", () => {
    expect(found("what happens if bluetooth disconnects")[0]).toBe("Heat and safety");
    expect(shown("what happens if bluetooth disconnects")).toContain("the profile stops");
    expect(found("burner")[0]).toBe("Auto heat");
    expect(found("how do I save a roast I liked")[0]).toBe("Saving a past roast");
  });

  it("forgives typos, endings and unfinished words", () => {
    expect(found("chrage detecton")[0]).toBe("Charge detection");
    expect(found("paus")).toContain("Using it");
    expect(found("stopping the plan")).toContain("Using it");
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
    expect(heading("Profiles and following")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Adding a roaster" }));
    expect(heading("Adding a roaster")).toBeTruthy();
  });

  it("opens the guide a result is in", () => {
    render(<Help />);
    type("add my own roaster");
    fireEvent.click(screen.getAllByRole("button", { name: /Adding a roaster/ })[0]);
    expect(heading("Adding a roaster")).toBeTruthy();
    type("xqzv");
    expect(screen.getByText(/Nothing found/)).toBeTruthy();
  });

  it("opens the first result on Enter, and follows a link inside a guide without leaving the tab", () => {
    render(<Help />);
    fireEvent.click(screen.getByRole("button", { name: "Adding a roaster" }));
    type("chrage detecton");
    fireEvent.submit(screen.getByRole("search"));
    expect(heading("Profiles and following")).toBeTruthy();
    const before = location.hash;
    fireEvent.click(screen.getByRole("link", { name: "Not yet verified" }));
    expect(location.hash).toBe(before);
  });
});
