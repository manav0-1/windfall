import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type BridgeMode = "tauri" | "preview" | "unavailable";
export type MenuAction = "check" | "stop";

export interface Readiness {
  platform: string;
  platformLabel: string;
  arch: string;
  logicalCores: number;
  appVersion: string;
  panicShortcut: string;
  panicShortcutActive: boolean;
  checkedAtMs: number;
  bridge: BridgeMode;
}

export const EVENTS = {
  stop: "windfall://stop",
  menu: "windfall://menu",
  pushToTalk: "windfall://push-to-talk",
  transcript: "windfall://transcript",
} as const;

export interface Transcript {
  text: string;
  durationMs: number;
  onDevice: boolean;
}

export interface ReleaseManifest {
  version: string;
  url: string;
  sha256: string;
  size: number;
  signature: string;
  metadataSignature: string;
}

export interface RollbackRecord {
  currentVersion: string;
  previousVersion: string;
  previousInstaller: string;
  previousManifest?: ReleaseManifest | null;
}

function hasTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function bridgeMode(): BridgeMode {
  if (hasTauri()) return "tauri";
  return import.meta.env.DEV ? "preview" : "unavailable";
}

function previewReadiness(): Readiness {
  const platform = navigator.platform.toLowerCase().includes("win") ? "windows" : "browser";
  return {
    platform,
    platformLabel: "Browser preview",
    arch: navigator.userAgent.includes("x86_64") || navigator.userAgent.includes("Win64") ? "x64" : "unknown",
    logicalCores: navigator.hardwareConcurrency || 1,
    appVersion: "0.1.0",
    panicShortcut: "Ctrl+Alt+Esc",
    panicShortcutActive: false,
    checkedAtMs: Date.now(),
    bridge: "preview",
  };
}

export async function getReadiness(): Promise<Readiness> {
  if (hasTauri()) {
    return invoke<Readiness>("get_readiness");
  }
  if (import.meta.env.DEV) {
    return previewReadiness();
  }
  throw new Error("Open Windfall in its desktop window to run the system check.");
}

async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (!hasTauri()) return () => undefined;
  const unlisten = await listen<T>(event, (message) => handler(message.payload));
  return unlisten;
}

export function onStop(handler: () => void): Promise<() => void> {
  return subscribe<void>(EVENTS.stop, handler);
}

export function onMenuAction(handler: (action: MenuAction) => void): Promise<() => void> {
  return subscribe<MenuAction>(EVENTS.menu, handler);
}

export function onPushToTalk(handler: (pressed: boolean) => void): Promise<() => void> {
  return subscribe<boolean>(EVENTS.pushToTalk, handler);
}

export function onTranscript(handler: (transcript: Transcript) => void): Promise<() => void> {
  return subscribe<Transcript>(EVENTS.transcript, handler);
}

export interface Settings {
  provider: string;
  model: string;
  pushToTalk: string;
  pauseOnBattery: boolean;
  launchAtLogin: boolean;
  allowHazardous: boolean;
  maxSteps: number;
  promptCharBudget: number;
}

export interface OnboardingStep {
  id: string;
  label: string;
  ok: boolean;
  required: boolean;
}

export interface OnboardingReport {
  steps: OnboardingStep[];
  ready: boolean;
}

export interface AgentReport {
  stopReason: string;
  message: string;
  steps: { step: number; action: string; outcome: string; screenText: string }[];
}

export interface PlanResult {
  action: Record<string, unknown>;
  screenText: string;
}

export const DEFAULT_SETTINGS: Settings = {
  provider: "openai",
  model: "gpt-4.1-mini",
  pushToTalk: "Ctrl+Space",
  pauseOnBattery: true,
  launchAtLogin: false,
  allowHazardous: false,
  maxSteps: 12,
  promptCharBudget: 12000,
};

function requireDesktop(): never {
  throw new Error("This step runs in the Windfall desktop window on Windows.");
}

export async function getSettings(): Promise<Settings> {
  if (!hasTauri()) return DEFAULT_SETTINGS;
  return invoke<Settings>("get_settings");
}

export async function saveSettings(settings: Settings): Promise<Settings> {
  if (!hasTauri()) return settings;
  return invoke<Settings>("save_settings", { settings });
}

export async function hasProviderKey(provider: string): Promise<boolean> {
  if (!hasTauri()) return false;
  return invoke<boolean>("has_provider_key", { provider });
}

export async function setProviderKey(provider: string, key: string): Promise<void> {
  if (!hasTauri()) requireDesktop();
  return invoke<void>("set_provider_key", { provider, key });
}

export async function getOnboarding(settings: Settings): Promise<OnboardingReport> {
  if (!hasTauri()) {
    return {
      ready: false,
      steps: [
        { id: "window", label: "Desktop window", ok: false, required: true },
      ],
    };
  }
  return invoke<OnboardingReport>("get_onboarding", { settings });
}

export async function testProvider(settings: Settings): Promise<string> {
  if (!hasTauri()) requireDesktop();
  return invoke<string>("test_provider", { settings });
}

export async function startRecording(): Promise<void> {
  if (!hasTauri()) requireDesktop();
  return invoke<void>("start_recording");
}

export async function stopRecording(): Promise<Transcript> {
  if (!hasTauri()) requireDesktop();
  return invoke<Transcript>("stop_recording");
}

export async function checkUpdate(feedUrl: string): Promise<ReleaseManifest | null> {
  if (!hasTauri()) requireDesktop();
  return invoke<ReleaseManifest | null>("check_update", { feedUrl });
}

export async function downloadUpdate(manifest: ReleaseManifest): Promise<string> {
  if (!hasTauri()) requireDesktop();
  return invoke<string>("download_update", { manifest });
}

export async function installUpdate(manifest: ReleaseManifest, installerPath: string): Promise<void> {
  if (!hasTauri()) requireDesktop();
  return invoke<void>("install_update", { manifest, installerPath });
}

export async function getRollback(): Promise<RollbackRecord | null> {
  if (!hasTauri()) return null;
  return invoke<RollbackRecord | null>("get_rollback");
}

export async function saveRollbackPoint(
  previousInstaller: string,
  nextVersion: string,
): Promise<RollbackRecord> {
  if (!hasTauri()) requireDesktop();
  return invoke<RollbackRecord>("save_rollback_point", { previousInstaller, nextVersion });
}

export async function runRollback(installerPath: string): Promise<string> {
  if (!hasTauri()) requireDesktop();
  return invoke<string>("run_rollback", { installerPath });
}

export async function planNext(goal: string, dryRun: boolean, settings: Settings): Promise<PlanResult> {
  if (!hasTauri()) requireDesktop();
  return invoke<PlanResult>("plan_next", { goal, dryRun, settings });
}

export async function runAgent(goal: string): Promise<AgentReport> {
  if (!hasTauri()) requireDesktop();
  return invoke<AgentReport>("run_agent", { goal });
}

export async function getSupportBundle(): Promise<string> {
  if (!hasTauri()) requireDesktop();
  return invoke<string>("get_support_bundle");
}
