import { useEffect, useState } from "react";
import {
  DEFAULT_SETTINGS,
  checkUpdate,
  downloadUpdate,
  getOnboarding,
  getRollback,
  getSettings,
  getSupportBundle,
  hasProviderKey,
  installUpdate as applyUpdate,
  onPushToTalk,
  onTranscript,
  planNext,
  runAgent,
  runRollback,
  saveSettings,
  setProviderKey,
  startRecording,
  stopRecording,
  testProvider,
  type AgentReport,
  type OnboardingReport,
  type PlanResult,
  type ReleaseManifest,
  type RollbackRecord,
  type Settings,
} from "./bridge";
import type { ProviderId } from "./providers";

const DEFAULT_MODELS: Record<ProviderId, string> = {
  openai: "gpt-4.1-mini",
  anthropic: "claude-sonnet-4-5",
  gemini: "gemini-2.5-flash",
  openrouter: "openai/gpt-4.1-mini",
  ollama: "llama3.2-vision",
};

function defaultSettingsFor(provider: ProviderId): Settings {
  return {
    ...DEFAULT_SETTINGS,
    provider,
    model: DEFAULT_MODELS[provider],
  };
}

export default function Operator({ provider, stopped = false }: { provider: ProviderId; stopped?: boolean }) {
  const [goal, setGoal] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [keyStatus, setKeyStatus] = useState<"unknown" | "saved" | "none">("unknown");
  const [busy, setBusy] = useState<"none" | "plan" | "run" | "check">("none");
  const [error, setError] = useState("");
  const [plan, setPlan] = useState<PlanResult | null>(null);
  const [report, setReport] = useState<AgentReport | null>(null);
  const [onboarding, setOnboarding] = useState<OnboardingReport | null>(null);
  const [settings, setSettings] = useState<Settings>(() => defaultSettingsFor(provider));
  const [settingsNote, setSettingsNote] = useState("");
  const [bundle, setBundle] = useState<string | null>(null);
  const [providerNote, setProviderNote] = useState("");
  const [recording, setRecording] = useState(false);
  const [voiceNote, setVoiceNote] = useState("");
  const [update, setUpdate] = useState<ReleaseManifest | null>(null);
  const [updateNote, setUpdateNote] = useState("");
  const [rollback, setRollback] = useState<RollbackRecord | null>(null);

  useEffect(() => {
    let active = true;
    setSettings(defaultSettingsFor(provider));
    getSettings()
      .then((saved) => {
        if (active && saved.provider === provider) setSettings(saved);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [provider]);

  useEffect(() => {
    let active = true;
    getRollback().then((record) => {
      if (active) setRollback(record);
    }).catch(() => undefined);
    const unsubTranscript = onTranscript((transcript) => {
      setGoal(transcript.text);
      setVoiceNote(`Heard on device: ${transcript.text}`);
      setRecording(false);
    });
    const unsubPtt = onPushToTalk((pressed) => {
      setError("");
      if (pressed) {
        startRecording()
          .then(() => setRecording(true))
          .catch((cause) => setError(cause instanceof Error ? cause.message : "Could not start recording."));
      } else {
        stopRecording()
          .then(() => setRecording(false))
          .catch((cause) => {
            setRecording(false);
            setError(cause instanceof Error ? cause.message : "Could not transcribe the recording.");
          });
      }
    });
    return () => {
      active = false;
      void unsubTranscript.then((off) => off());
      void unsubPtt.then((off) => off());
    };
  }, []);

  const settingsFor = (): Settings => ({ ...settings, provider });

  const checkProvider = async () => {
    setError("");
    setProviderNote("");
    try {
      setProviderNote(await testProvider(settingsFor()));
      void refreshOnboarding();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Provider test failed.");
    }
  };

  const checkUpdates = async () => {
    setError("");
    setUpdateNote("");
    try {
      const feed = import.meta.env.VITE_UPDATE_FEED;
      if (!feed) {
        setError("No update feed is configured in this build.");
        return;
      }
      const manifest = await checkUpdate(feed);
      setUpdate(manifest);
      setUpdateNote(manifest ? `Version ${manifest.version} is available.` : "Windfall is up to date.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not check for updates.");
    }
  };

  const installUpdate = async () => {
    if (!update) return;
    setError("");
    try {
      const path = await downloadUpdate(update);
      setUpdateNote(`Downloaded ${update.version} to ${path}`);
      await applyUpdate(update, path);
      setRollback(await getRollback());
      setUpdateNote(`Started the installer for ${update.version}. Windfall closes to finish updating.`);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not install the update.");
    }
  };

  const rollBack = async () => {
    if (!rollback) return;
    setError("");
    try {
      const path = await runRollback(rollback.previousInstaller);
      setUpdateNote(`Started rollback installer ${path}`);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not start the rollback.");
    }
  };

  const persistSettings = async () => {
    setError("");
    try {
      const saved = await saveSettings(settingsFor());
      setSettings(saved);
      setSettingsNote("Settings saved.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not save settings.");
    }
  };

  const showBundle = async () => {
    setError("");
    try {
      setBundle(await getSupportBundle());
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not build the support bundle.");
    }
  };

  const refreshOnboarding = async () => {
    setBusy("check");
    setError("");
    try {
      const current = settingsFor();
      const report = await getOnboarding(current);
      setOnboarding(report);
      const saved = await hasProviderKey(current.provider);
      setKeyStatus(saved ? "saved" : "none");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not check setup.");
    } finally {
      setBusy("none");
    }
  };

  const saveKey = async () => {
    setError("");
    try {
      await setProviderKey(provider, apiKey);
      setApiKey("");
      setKeyStatus("saved");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not save the key.");
    }
  };

  const previewPlan = async () => {
    setBusy("plan");
    setError("");
    setPlan(null);
    setReport(null);
    try {
      setPlan(await planNext(goal, true, settingsFor()));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not plan the next action.");
    } finally {
      setBusy("none");
    }
  };

  const startAgent = async () => {
    setBusy("run");
    setError("");
    setPlan(null);
    setReport(null);
    try {
      setReport(await runAgent(goal));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not run the task.");
    } finally {
      setBusy("none");
    }
  };

  return (
    <section className="operator" aria-labelledby="operator-title">
      <div className="section-head">
        <div>
          <p className="micro">02 / The operator</p>
          <h2 id="operator-title">Give it a job.</h2>
        </div>
        <p className="section-lede">
          The model plans one action at a time from what is on screen. Dry run only shows the plan;
          Run acts and keeps the stop key live.
        </p>
      </div>

      <label className="operator-field">
        <span>What should Windfall do?</span>
        <textarea
          rows={2}
          value={goal}
          onChange={(event) => setGoal(event.target.value)}
          placeholder="Reply to Priya's email and attach the signed quote"
        />
      </label>

      <label className="operator-field">
        <span>{provider} API key</span>
        <div className="operator-row">
          <input
            type="password"
            value={apiKey}
            onChange={(event) => setApiKey(event.target.value)}
            placeholder={keyStatus === "saved" ? "Saved in Windows Credential Manager" : "Paste key once"}
          />
          <button type="button" className="btn-secondary" onClick={() => void saveKey()} disabled={!apiKey.trim()}>
            Save key
          </button>
        </div>
      </label>

      <label className="operator-field">
        <span>Model</span>
        <input
          value={settings.model}
          onChange={(event) => setSettings((current) => ({ ...current, model: event.target.value }))}
        />
      </label>

      <div className="operator-row">
        <label className="operator-field">
          <span>Push-to-talk key</span>
          <input
            value={settings.pushToTalk}
            onChange={(event) => setSettings((current) => ({ ...current, pushToTalk: event.target.value }))}
          />
        </label>
        <label className="operator-field">
          <span>Max steps</span>
          <input
            type="number"
            min={1}
            max={50}
            value={settings.maxSteps}
            onChange={(event) =>
              setSettings((current) => ({ ...current, maxSteps: Number(event.target.value) || 1 }))
            }
          />
        </label>
      </div>

      <div className="operator-row" role="group" aria-label="Automation limits">
        <label>
          <input
            type="checkbox"
            checked={settings.pauseOnBattery}
            onChange={(event) => setSettings((current) => ({ ...current, pauseOnBattery: event.target.checked }))}
          />{" "}
          Pause on battery
        </label>
        <label>
          <input
            type="checkbox"
            checked={settings.launchAtLogin}
            onChange={(event) => setSettings((current) => ({ ...current, launchAtLogin: event.target.checked }))}
          />{" "}
          Launch at login
        </label>
        <label>
          <input
            type="checkbox"
            checked={settings.allowHazardous}
            onChange={(event) => setSettings((current) => ({ ...current, allowHazardous: event.target.checked }))}
          />{" "}
          Allow payments and deletes
        </label>
        <button type="button" className="btn-secondary" onClick={() => void persistSettings()}>
          Save settings
        </button>
        {settingsNote ? <span role="status">{settingsNote}</span> : null}
      </div>

      <div className="operator-row">
        <button type="button" className="btn-secondary" onClick={() => void previewPlan()} disabled={!goal.trim() || busy !== "none"}>
          Dry run
        </button>
        <button type="button" className="stop-button" onClick={() => void startAgent()} disabled={stopped || !goal.trim() || busy !== "none"}>
          Run task
        </button>
        <button
          type="button"
          className="btn-secondary"
          onClick={() => void refreshOnboarding()}
          disabled={busy !== "none"}
        >
          Check setup
        </button>
        <button type="button" className="btn-secondary" onClick={() => void showBundle()}>
          Support bundle
        </button>
        <button type="button" className="btn-secondary" onClick={() => void checkProvider()}>
          Test provider
        </button>
        <button type="button" className="btn-secondary" onClick={() => void checkUpdates()}>
          Check updates
        </button>
        {rollback ? (
          <button type="button" className="btn-secondary" onClick={() => void rollBack()}>
            Roll back to {rollback.previousVersion}
          </button>
        ) : null}
      </div>

      {recording ? <p role="status">Recording… release the push-to-talk key to transcribe.</p> : null}
      {voiceNote ? <p role="status">{voiceNote}</p> : null}
      {providerNote ? <p role="status">{providerNote}</p> : null}
      {updateNote ? <p role="status">{updateNote}</p> : null}
      {update ? (
        <button type="button" className="btn-secondary" onClick={() => void installUpdate()}>
          Download and install {update.version}
        </button>
      ) : null}

      {bundle ? (
        <div className="operator-result" aria-label="Support bundle">
          <strong>Support bundle (screenshots excluded, secrets redacted)</strong>
          <pre>{bundle}</pre>
        </div>
      ) : null}

      {error ? (
        <div className="check-error" role="alert">
          {error}
        </div>
      ) : null}

      {plan ? (
        <div className="operator-result" aria-label="Planned action">
          <strong>Next action (dry run)</strong>
          <pre>{JSON.stringify(plan.action, null, 2)}</pre>
        </div>
      ) : null}

      {report ? (
        <div className="operator-result" aria-label="Run report">
          <strong>{report.stopReason}: {report.message}</strong>
          <ol>
            {report.steps.map((step) => (
              <li key={step.step}>{step.action} — {step.outcome}</li>
            ))}
          </ol>
        </div>
      ) : null}

      {onboarding ? (
        <div className="operator-result" aria-label="Setup checklist">
          <strong>{onboarding.ready ? "Ready to run" : "Setup needs attention"}</strong>
          <ul>
            {onboarding.steps.map((step) => (
              <li key={step.id}>{step.ok ? "✓" : "•"} {step.label}</li>
            ))}
          </ul>
        </div>
      ) : null}
    </section>
  );
}
