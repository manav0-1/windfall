import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { MenuAction, Readiness } from "./bridge";

const bridgeMocks = vi.hoisted(() => ({
  bridgeMode: vi.fn(),
  getReadiness: vi.fn(),
  onStop: vi.fn(),
  stopAgent: vi.fn().mockResolvedValue(undefined),
  resumeAgent: vi.fn().mockResolvedValue(undefined),
  onMenuAction: vi.fn(),
}));

vi.mock("./bridge", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./bridge")>();
  return { ...actual, ...bridgeMocks };
});

import App from "./App";

const READY: Readiness = {
  platform: "windows",
  platformLabel: "Windows",
  arch: "x64",
  logicalCores: 8,
  appVersion: "0.1.0",
  panicShortcut: "Ctrl+Alt+Esc",
  panicShortcutActive: true,
  checkedAtMs: 1_766_160_000_000,
  bridge: "tauri",
};

let stopHandler: (() => void) | undefined;
let menuHandler: ((action: MenuAction) => void) | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  stopHandler = undefined;
  menuHandler = undefined;

  bridgeMocks.bridgeMode.mockReturnValue("tauri");
  bridgeMocks.getReadiness.mockResolvedValue(READY);
  bridgeMocks.onStop.mockImplementation(async (handler: () => void) => {
    stopHandler = handler;
    return () => undefined;
  });
  bridgeMocks.onMenuAction.mockImplementation(async (handler: (action: MenuAction) => void) => {
    menuHandler = handler;
    return () => undefined;
  });
});

async function renderConsole() {
  const user = userEvent.setup();
  render(<App />);
  await screen.findByText("Windows", { selector: ".spec-value" });
  return user;
}

describe("Windfall console", () => {
  it("shows the machine check over IPC and refreshes it on demand", async () => {
    const user = await renderConsole();

    expect(bridgeMocks.getReadiness).toHaveBeenCalledTimes(1);
    expect(screen.getByText("8")).toBeInTheDocument();
    expect(screen.getByText("registered with Windows")).toBeInTheDocument();
    expect(screen.getByText("Tauri IPC")).toBeInTheDocument();

    bridgeMocks.getReadiness.mockResolvedValueOnce({
      ...READY,
      logicalCores: 12,
      checkedAtMs: READY.checkedAtMs + 1000,
    });

    await user.click(screen.getByRole("button", { name: "Run check again" }));

    expect(await screen.findByText("12")).toBeInTheDocument();
    expect(bridgeMocks.getReadiness).toHaveBeenCalledTimes(2);
  });

  it("shows an error when the first check fails, then retries", async () => {
    bridgeMocks.getReadiness.mockRejectedValueOnce(new Error("bridge offline"));
    const user = userEvent.setup();
    render(<App />);

    expect(await screen.findByText("Could not finish the check.")).toBeInTheDocument();
    expect(screen.getByText("bridge offline")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Run system check" }));

    expect(await screen.findByText("Windows", { selector: ".spec-value" })).toBeInTheDocument();
    expect(screen.queryByText("Could not finish the check.")).not.toBeInTheDocument();
  });

  it("keeps the last good check visible with an error, then retries", async () => {
    const user = await renderConsole();

    bridgeMocks.getReadiness.mockRejectedValueOnce(new Error("bridge offline"));
    await user.click(screen.getByRole("button", { name: "Run check again" }));

    expect(await screen.findByText("Could not finish the check.")).toBeInTheDocument();
    expect(screen.getByText("bridge offline")).toBeInTheDocument();
    expect(screen.getByText("Windows", { selector: ".spec-value" })).toBeInTheDocument();
    expect(screen.getByText("8")).toBeInTheDocument();

    bridgeMocks.getReadiness.mockResolvedValueOnce({
      ...READY,
      logicalCores: 12,
      checkedAtMs: READY.checkedAtMs + 2000,
    });
    await user.click(screen.getByRole("button", { name: "Run check again" }));

    expect(await screen.findByText("12")).toBeInTheDocument();
    expect(screen.queryByText("Could not finish the check.")).not.toBeInTheDocument();
  });

  it("offers five providers, saves the pick, and moves with arrow keys", async () => {
    const user = await renderConsole();

    const radios = screen.getAllByRole("radio");
    expect(radios).toHaveLength(5);
    expect(screen.getByRole("radio", { name: /OpenAI/ })).toHaveAttribute("aria-checked", "true");

    await user.click(screen.getByRole("radio", { name: /Anthropic/ }));

    expect(screen.getByRole("radio", { name: /Anthropic/ })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("radio", { name: /OpenAI/ })).toHaveAttribute("aria-checked", "false");
    expect(localStorage.getItem("windfall.provider.v1")).toBe("anthropic");

    await user.keyboard("{ArrowRight}");

    expect(screen.getByRole("radio", { name: /Google Gemini/ })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByRole("radio", { name: /Google Gemini/ })).toHaveFocus();
    expect(localStorage.getItem("windfall.provider.v1")).toBe("gemini");
  });

  it("restores the saved provider on the next launch", async () => {
    localStorage.setItem("windfall.provider.v1", "ollama");
    await renderConsole();

    expect(screen.getByRole("radio", { name: /Ollama/ })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("radio", { name: /OpenAI/ })).toHaveAttribute("aria-checked", "false");
  });

  it("stops from the button and from two quick Escape presses, then resumes", async () => {
    const user = await renderConsole();

    const goal = screen.getByLabelText(/What should Windfall do/i);
    await user.type(goal, "open notepad");
    const run = screen.getByRole("button", { name: "Run task" });
    expect(run).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Stop everything" }));
    expect(bridgeMocks.stopAgent).toHaveBeenCalledOnce();
    expect(run).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent("Stop received. Auto-act is parked.");

    await user.click(screen.getByRole("button", { name: "Resume console" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    expect(bridgeMocks.resumeAgent).toHaveBeenCalledOnce();
    expect(run).toBeEnabled();
    fireEvent.keyDown(goal, { key: "Escape" });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    fireEvent.keyDown(goal, { key: "Escape" });
    expect(bridgeMocks.stopAgent).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("alert")).toHaveTextContent("Stop received. Auto-act is parked.");
  });

  it("answers native menu and global-shortcut events", async () => {
    await renderConsole();
    await waitFor(() => {
      expect(menuHandler).toBeTypeOf("function");
      expect(stopHandler).toBeTypeOf("function");
    });

    act(() => menuHandler?.("check"));
    await waitFor(() => expect(bridgeMocks.getReadiness).toHaveBeenCalledTimes(2));

    act(() => menuHandler?.("stop"));
    expect(screen.getByRole("alert")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Resume console" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    act(() => stopHandler?.());
    expect(bridgeMocks.stopAgent).toHaveBeenCalledOnce();
    expect(screen.getByRole("alert")).toBeInTheDocument();
  });
});
