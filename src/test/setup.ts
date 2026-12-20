import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// Rust is replaced by these mocks; tests read the calls to see what the UI asked for.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => {}) }));

// jsdom has <dialog> but cannot open it.
HTMLDialogElement.prototype.showModal = function () {
  this.open = true;
};

afterEach(cleanup);
