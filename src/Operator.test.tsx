import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { planNext, runAgent, getOnboarding, hasProviderKey, saveSettings, checkUpdate, downloadUpdate, installUpdate } = vi.hoisted(() => ({
  planNext: vi.fn(),
  runAgent: vi.fn(),
  getOnboarding: vi.fn(),
  hasProviderKey: vi.fn(),
  saveSettings: vi.fn(),
  checkUpdate: vi.fn(),
  downloadUpdate: vi.fn(),
  installUpdate: vi.fn(),
}));

vi.mock("./bridge", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./bridge")>();
  return {
    ...actual,
    planNext,
    runAgent,
    getOnboarding,
    hasProviderKey,
    saveSettings,
    checkUpdate,
    downloadUpdate,
    installUpdate,
  };
});

import Operator from "./Operator";

describe("Operator", () => {
  beforeEach(() => {
    planNext.mockReset();
    runAgent.mockReset();
    getOnboarding.mockReset();
    hasProviderKey.mockReset();
    hasProviderKey.mockResolvedValue(false);
    saveSettings.mockReset();
    saveSettings.mockImplementation(async (settings: unknown) => settings);
    checkUpdate.mockReset();
    downloadUpdate.mockReset();
    installUpdate.mockReset();
  });

  it("shows a dry-run plan without acting", async () => {
    planNext.mockResolvedValue({
      action: { action: "click", x: 10, y: 20 },
      screenText: "Notepad",
    });
    render(<Operator provider="openai" />);
    await userEvent.type(screen.getByLabelText(/What should Windfall do/i), "open notepad");
    await userEvent.click(screen.getByRole("button", { name: "Dry run" }));
    expect(await screen.findByLabelText("Planned action")).toHaveTextContent('"action": "click"');
    expect(planNext).toHaveBeenCalledWith("open notepad", true, expect.objectContaining({ provider: "openai" }));
    expect(runAgent).not.toHaveBeenCalled();
  });

  it("saves edited settings from the console", async () => {
    render(<Operator provider="openai" />);
    await act(async () => {});
    const model = screen.getByLabelText("Model");
    await userEvent.clear(model);
    await userEvent.type(model, "gpt-5-mini");
    await userEvent.click(screen.getByRole("button", { name: "Save settings" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Settings saved.");
    expect(saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ provider: "openai", model: "gpt-5-mini" }),
    );
    expect(model).toHaveValue("gpt-5-mini");
  });

  it("uses the chosen provider's default model when switching providers", async () => {
    const { rerender } = render(<Operator provider="openai" />);
    await act(async () => {});
    expect(screen.getByLabelText("Model")).toHaveValue("gpt-4.1-mini");
    rerender(<Operator provider="anthropic" />);
    await act(async () => {});
    expect(screen.getByLabelText("Model")).toHaveValue("claude-sonnet-4-5");
    await userEvent.click(screen.getByRole("button", { name: "Save settings" }));
    expect(saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ provider: "anthropic", model: "claude-sonnet-4-5" }),
    );
  });

  it("shows the setup checklist from onboarding", async () => {
    getOnboarding.mockResolvedValue({
      ready: false,
      steps: [{ id: "mic", label: "Microphone available", ok: false, required: true }],
    });
    render(<Operator provider="ollama" />);
    await userEvent.click(screen.getByRole("button", { name: "Check setup" }));
    const checklist = await screen.findByLabelText("Setup checklist");
    expect(checklist).toHaveTextContent("Setup needs attention");
    expect(checklist).toHaveTextContent("Microphone available");
  });

  it("explains when the build has no update feed", async () => {
    render(<Operator provider="openai" />);
    await userEvent.click(screen.getByRole("button", { name: "Check updates" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("No update feed is configured in this build.");
    expect(checkUpdate).not.toHaveBeenCalled();
  });

  it("downloads and starts the update installer", async () => {
    vi.stubEnv("VITE_UPDATE_FEED", "https://example.com/windfall-update.json");
    try {
      const manifest = { version: "0.2.0", url: "https://example.com/setup.exe", sha256: "a".repeat(64), size: 10 };
      checkUpdate.mockResolvedValue(manifest);
      downloadUpdate.mockResolvedValue("C:\\updates\\Windfall_0.2.0_x64-setup.exe");
      installUpdate.mockResolvedValue(undefined);
      render(<Operator provider="openai" />);
      await userEvent.click(screen.getByRole("button", { name: "Check updates" }));
      await userEvent.click(await screen.findByRole("button", { name: "Download and install 0.2.0" }));
      expect(downloadUpdate).toHaveBeenCalledWith(manifest);
      expect(installUpdate).toHaveBeenCalledWith(manifest, "C:\\updates\\Windfall_0.2.0_x64-setup.exe");
      expect(await screen.findByRole("status")).toHaveTextContent("Started the installer for 0.2.0.");
    } finally {
      vi.unstubAllEnvs();
    }
  });
});
