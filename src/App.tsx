import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import {
  Check,
  CircleAlert,
  Info,
  LoaderCircle,
  RefreshCw,
  ShieldCheck,
  Square,
} from "lucide-react";
import {
  bridgeMode,
  getReadiness,
  onMenuAction,
  onStop,
  resumeAgent,
  stopAgent,
  type BridgeMode,
  type MenuAction,
  type Readiness,
} from "./bridge";
import {
  PROVIDERS,
  readStoredProvider,
  storeProvider,
  type ProviderId,
} from "./providers";
import Operator from "./Operator";

type CheckState = "idle" | "checking" | "ready" | "error";

const DOUBLE_ESC_WINDOW_MS = 900;

function browserStorage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

function formatCheckedAt(ms: number): string {
  return new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(ms);
}

function formatShortcut(shortcut: string): string {
  return shortcut.split("+").map((key) => key.trim()).join(" + ");
}

function bridgeLabel(mode: BridgeMode): string {
  if (mode === "tauri") return "Tauri IPC";
  if (mode === "preview") return "Dev preview";
  return "Offline";
}

function BrandMark({ size = 34 }: { size?: number }) {
  return (
    <svg
      className="brand-mark"
      width={size}
      height={size}
      viewBox="0 0 32 32"
      role="img"
      aria-label="Windfall"
    >
      <rect width="32" height="32" rx="9" fill="var(--ink)" />
      <path
        d="M7 10l4.2 12L16 13l4.8 9L25 10"
        fill="none"
        stroke="var(--accent)"
        strokeWidth="3.1"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="16" cy="27" r="1.6" fill="var(--paper)" />
    </svg>
  );
}

interface SystemCheckProps {
  readiness: Readiness | null;
  state: CheckState;
  error: string;
  onRetry: () => void;
}

function SystemCheck({ readiness, state, error, onRetry }: SystemCheckProps) {
  const busy = state === "checking";
  const chipLabel =
    state === "error" ? "Needs attention" : busy ? "Checking" : state === "ready" ? "Ready" : "Not run";

  const rows = readiness
    ? [
        {
          label: "Platform",
          value: readiness.platformLabel,
          detail: `${readiness.arch} architecture`,
        },
        {
          label: "Logical cores",
          value: String(readiness.logicalCores),
          detail: "available to the console",
        },
        {
          label: "App version",
          value: `v${readiness.appVersion}`,
          detail: "Phase 1 shell",
        },
        {
          label: "Panic stop",
          value: formatShortcut(readiness.panicShortcut),
          detail: readiness.panicShortcutActive
            ? "registered with Windows"
            : readiness.bridge === "preview"
              ? "window-only in browser preview"
              : "unavailable — use Esc twice here",
        },
        {
          label: "Desktop bridge",
          value: bridgeLabel(readiness.bridge),
          detail: "local, read-only",
        },
      ]
    : [];

  return (
    <aside className="system-card" aria-labelledby="system-title" aria-busy={busy}>
      <div className="system-top">
        <span className="micro">System check</span>
        <span className={`check-chip check-chip--${state}`}>
          {busy ? (
            <LoaderCircle className="spin" size={14} aria-hidden="true" />
          ) : state === "error" ? (
            <CircleAlert size={14} aria-hidden="true" />
          ) : (
            <Check size={14} strokeWidth={2.8} aria-hidden="true" />
          )}
          {chipLabel}
        </span>
      </div>

      <h2 id="system-title">This machine</h2>
      <p className="system-lede">
        What the desktop shell can see before any model or microphone starts.
      </p>

      {state === "error" ? (
        <div className="check-error" role="alert">
          <strong>Could not finish the check.</strong>
          <p>{error}</p>
        </div>
      ) : null}

      {readiness ? (
        <dl className="spec-list" key={readiness.checkedAtMs}>
          {rows.map((row, index) => (
            <div
              className="spec-row"
              key={row.label}
              style={{ "--i": index } as CSSProperties}
            >
              <dt>{row.label}</dt>
              <dd>
                <span className="spec-value">{row.value}</span>
                <span className="spec-detail">{row.detail}</span>
              </dd>
            </div>
          ))}
        </dl>
      ) : state !== "error" ? (
        <div className="spec-skeleton" aria-label="Reading this machine">
          {[0, 1, 2, 3, 4].map((row) => (
            <div className="skeleton-row" key={row}>
              <span />
              <span />
            </div>
          ))}
        </div>
      ) : null}

      <div className="system-actions">
        <button type="button" className="btn-secondary" onClick={onRetry} disabled={busy}>
          <RefreshCw size={16} className={busy ? "spin" : undefined} aria-hidden="true" />
          {busy ? "Checking…" : readiness ? "Run check again" : "Run system check"}
        </button>
        <span className="checked-at">
          {readiness ? `Checked ${formatCheckedAt(readiness.checkedAtMs)}` : "Local only"}
        </span>
      </div>

      <p className="system-foot">
        One read-only command to the Rust side. No network, no key, nothing stored.
      </p>
    </aside>
  );
}

export default function App() {
  const [provider, setProvider] = useState<ProviderId>(() =>
    readStoredProvider(browserStorage()),
  );
  const [readiness, setReadiness] = useState<Readiness | null>(null);
  const [checkState, setCheckState] = useState<CheckState>("idle");
  const [checkError, setCheckError] = useState("");
  const [bridge, setBridge] = useState<BridgeMode>(() => bridgeMode());
  const [stopped, setStopped] = useState(false);
  const [stoppedAt, setStoppedAt] = useState<number | null>(null);

  const checkInFlight = useRef(false);
  const lastEscapeAt = useRef(-Infinity);
  const [stopError, setStopError] = useState("");
  const stopSequence = useRef(0);
  const providerRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const runCheck = useCallback(async () => {
    if (checkInFlight.current) return;
    checkInFlight.current = true;
    setCheckState("checking");
    setCheckError("");
    try {
      const next = await getReadiness();
      setReadiness(next);
      setBridge(next.bridge);
      setCheckState("ready");
    } catch (cause) {
      setCheckError(
        cause instanceof Error ? cause.message : "The desktop bridge did not answer.",
      );
      setCheckState("error");
    } finally {
      checkInFlight.current = false;
    }
  }, []);

  const markStopped = useCallback(() => {
    stopSequence.current++;
    lastEscapeAt.current = -Infinity;
    setStopError("");
    setStopped(true);
    setStoppedAt(Date.now());
  }, []);

  const stopNow = useCallback(() => {
    markStopped();
    const sequence = stopSequence.current;
    void stopAgent().catch(() => {
      if (sequence === stopSequence.current) setStopError("Stop unconfirmed. Press Ctrl+Alt+Esc immediately.");
    });
  }, [markStopped]);

  const resume = useCallback(async () => {
    const sequence = stopSequence.current;
    try {
      await resumeAgent();
    } catch (error) {
      if (sequence === stopSequence.current) setStopError(String(error));
      return;
    }
    if (sequence !== stopSequence.current) return;
    setStopError("");
    setStopped(false);
    setStoppedAt(null);
  }, []);

  useEffect(() => {
    void runCheck();
  }, [runCheck]);

  useEffect(() => {
    let cancelled = false;
    const offs: Array<() => void> = [];
    const register = (pending: Promise<() => void>) => {
      pending
        .then((off) => {
          if (cancelled) off();
          else offs.push(off);
        })
        .catch(() => undefined);
    };

    register(onStop(markStopped));
    register(
      onMenuAction((action: MenuAction) => {
        if (action === "check") void runCheck();
        else if (action === "stop") stopNow();
      }),
    );

    return () => {
      cancelled = true;
      offs.forEach((off) => off());
    };
  }, [runCheck, stopNow, markStopped]);

  useEffect(() => {
    const handleKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat) return;
      const now = performance.now();
      if (now - lastEscapeAt.current <= DOUBLE_ESC_WINDOW_MS) {
        stopNow();
      } else {
        lastEscapeAt.current = now;
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [stopNow]);

  const chooseProvider = (id: ProviderId, moveFocus = false) => {
    setProvider(id);
    storeProvider(browserStorage(), id);
    if (moveFocus) {
      const index = PROVIDERS.findIndex((item) => item.id === id);
      providerRefs.current[index]?.focus();
    }
  };

  const handleProviderKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      nextIndex = (index + 1) % PROVIDERS.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      nextIndex = (index - 1 + PROVIDERS.length) % PROVIDERS.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = PROVIDERS.length - 1;
    }
    if (nextIndex === null) return;
    event.preventDefault();
    chooseProvider(PROVIDERS[nextIndex].id, true);
  };

  const version = readiness?.appVersion ?? "0.1.0";
  const bridgeCopy =
    bridge === "tauri" ? "Desktop bridge" : bridge === "preview" ? "Browser preview" : "Bridge offline";

  return (
    <div className={`app${stopped ? " app--stopped" : ""}`}>
      <div className="page">
        <header className="masthead">
          <div className="brand">
            <BrandMark />
            <span className="brand-name">Windfall</span>
            <span className="brand-tag">for Windows</span>
          </div>
          <div className="masthead-meta">
            <span className={`bridge-chip bridge-chip--${bridge}`}>
              <span className="bridge-dot" aria-hidden="true" />
              {bridgeCopy}
            </span>
            <span className="version">v{version}</span>
          </div>
        </header>

        <main id="top">
          {stopped ? (
            <div className="halt-banner" role="alert">
              <span className="halt-icon" aria-hidden="true">
                <Square size={16} fill="currentColor" />
              </span>
              <div className="halt-copy">
                <strong>{stopError || "Stop received. Auto-act is parked."}</strong>
                <span>
                  {stopError ? "" : stoppedAt
                    ? `Halted at ${formatCheckedAt(stoppedAt)}. Resume to run a new task.`
                    : "Resume to run a new task."}
                </span>
              </div>
              <button type="button" className="btn-resume" onClick={resume}>
                Resume console
              </button>
            </div>
          ) : null}

          <section className="hero" aria-labelledby="hero-title">
            <div className="hero-copy">
              <p className="eyebrow">
                <span className="eyebrow-line" aria-hidden="true" />
                Voice + screen operator for Windows
              </p>
              <h1 id="hero-title">
                Say it out loud.
                <br />
                It handles
                <br />
                the clicks<span className="h1-dot">.</span>
              </h1>
              <p className="hero-lede">
                Windfall hears the job, looks at the screen you are on, and clicks, types and
                scrolls until it is done. You keep one key that stops everything.
              </p>

              <div className="stop-row">
                <button type="button" className="stop-button" onClick={stopNow}>
                  <Square size={17} strokeWidth={2.6} fill="currentColor" aria-hidden="true" />
                  <span>Stop everything</span>
                </button>
                <div className="stop-hint">
                  <span className="micro">Panic stop</span>
                  <span className="keys" aria-label="Control plus Alt plus Escape">
                    <kbd>Ctrl</kbd>
                    <span aria-hidden="true">+</span>
                    <kbd>Alt</kbd>
                    <span aria-hidden="true">+</span>
                    <kbd>Esc</kbd>
                  </span>
                  <span className="stop-hint-note">or press Esc twice in this window</span>
                </div>
              </div>

              <p className="shell-note">
                <ShieldCheck size={18} aria-hidden="true" />
                <span>
                  <strong>Dry run</strong> previews a proposed action before you let Windfall control your desktop.
                </span>
              </p>
            </div>

            <SystemCheck
              readiness={readiness}
              state={checkState}
              error={checkError}
              onRetry={() => void runCheck()}
            />
          </section>

          <section className="providers" aria-labelledby="providers-title">
            <div className="section-head">
              <div>
                <p className="micro">01 / The brain</p>
                <h2 id="providers-title">Choose who does the thinking.</h2>
              </div>
              <p className="section-lede">
                Five ways to run it. The screen, the voice and the stop key stay the same whichever
                you pick.
              </p>
            </div>

            <div className="provider-grid" role="radiogroup" aria-label="Model provider">
              {PROVIDERS.map((item, index) => {
                const Icon = item.icon;
                const selected = provider === item.id;
                return (
                  <button
                    key={item.id}
                    ref={(node) => {
                      providerRefs.current[index] = node;
                    }}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    tabIndex={selected ? 0 : -1}
                    className={`provider-card${selected ? " provider-card--selected" : ""}`}
                    onClick={() => chooseProvider(item.id)}
                    onKeyDown={(event) => handleProviderKeyDown(event, index)}
                  >
                    <span className="provider-top">
                      <span className="provider-icon" aria-hidden="true">
                        <Icon size={20} strokeWidth={1.9} />
                      </span>
                      <span className="provider-kind">{item.kind}</span>
                      <span className="provider-check" aria-hidden="true">
                        {selected ? <Check size={16} strokeWidth={3} /> : null}
                      </span>
                    </span>
                    <span className="provider-name">{item.name}</span>
                    <span className="provider-detail">{item.detail}</span>
                    <span className="provider-setup">{item.setup}</span>
                  </button>
                );
              })}
            </div>

            <p className="provider-note">
              <Info size={16} aria-hidden="true" />
              <span>
                Your pick is saved on this PC. Connections and key storage arrive in Phase 2; no
                key is collected yet.
              </span>
            </p>
          </section>

          <Operator provider={provider} stopped={stopped} />

          <section className="runbook" aria-labelledby="runbook-title">
            <div className="runbook-copy">
              <p className="eyebrow eyebrow--light">
                <span className="eyebrow-line" aria-hidden="true" />
                One request, four moves
              </p>
              <h2 id="runbook-title">From “just handle it” to done.</h2>
              <p className="runbook-quote">“Reply to Priya’s email and attach the signed quote.”</p>
              <p className="runbook-body">
                That is the whole brief. Windfall reads what is on screen, asks your model for the
                single next action, and takes it. Then it looks again. The stop key stays live
                through every move.
              </p>
            </div>
            <ol className="flow">
              <li>
                <span className="flow-num">01</span>
                <div>
                  <h3>Hear</h3>
                  <p>Hold a key and talk. Speech becomes text on this PC.</p>
                </div>
              </li>
              <li>
                <span className="flow-num">02</span>
                <div>
                  <h3>See</h3>
                  <p>The active window, its controls and the text on screen.</p>
                </div>
              </li>
              <li>
                <span className="flow-num">03</span>
                <div>
                  <h3>Plan</h3>
                  <p>Your chosen model picks the single next action.</p>
                </div>
              </li>
              <li>
                <span className="flow-num">04</span>
                <div>
                  <h3>Act</h3>
                  <p>A click, a typed line, a scroll — then it looks again.</p>
                </div>
              </li>
            </ol>
          </section>
        </main>

        <footer className="colophon">
          <div className="colophon-brand">
            <BrandMark size={24} />
            <span>Windfall for Windows</span>
          </div>
          <span>v{version} · Phase 1 shell · Built with Tauri 2</span>
        </footer>
      </div>
    </div>
  );
}
