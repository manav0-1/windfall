import { Feather, Gem, HardDrive, Route, Sparkles, type LucideIcon } from "lucide-react";

export type ProviderId = "openai" | "anthropic" | "gemini" | "openrouter" | "ollama";

export interface Provider {
  id: ProviderId;
  name: string;
  kind: "Cloud" | "On this PC";
  icon: LucideIcon;
  detail: string;
  setup: string;
}

export const PROVIDER_STORAGE_KEY = "windfall.provider.v1";
export const DEFAULT_PROVIDER: ProviderId = "openai";

export const PROVIDERS: Provider[] = [
  {
    id: "openai",
    name: "OpenAI",
    kind: "Cloud",
    icon: Sparkles,
    detail: "GPT models through the OpenAI API.",
    setup: "OPENAI_API_KEY",
  },
  {
    id: "anthropic",
    name: "Anthropic",
    kind: "Cloud",
    icon: Feather,
    detail: "Claude models through the Anthropic API.",
    setup: "ANTHROPIC_API_KEY",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    kind: "Cloud",
    icon: Gem,
    detail: "Gemini models through Google AI Studio.",
    setup: "GEMINI_API_KEY",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    kind: "Cloud",
    icon: Route,
    detail: "One key for models from many labs.",
    setup: "OPENROUTER_API_KEY",
  },
  {
    id: "ollama",
    name: "Ollama",
    kind: "On this PC",
    icon: HardDrive,
    detail: "Local models. No account, no key.",
    setup: "localhost:11434",
  },
];

export function isProviderId(value: unknown): value is ProviderId {
  return PROVIDERS.some((provider) => provider.id === value);
}

export function providerById(id: ProviderId): Provider {
  return PROVIDERS.find((provider) => provider.id === id) ?? PROVIDERS[0];
}

export function readStoredProvider(storage: Pick<Storage, "getItem"> | undefined): ProviderId {
  try {
    const value = storage?.getItem(PROVIDER_STORAGE_KEY);
    return isProviderId(value) ? value : DEFAULT_PROVIDER;
  } catch {
    return DEFAULT_PROVIDER;
  }
}

export function storeProvider(storage: Pick<Storage, "setItem"> | undefined, id: ProviderId): void {
  try {
    storage?.setItem(PROVIDER_STORAGE_KEY, id);
  } catch {
    // A locked-down profile can refuse storage; the in-memory pick still applies.
  }
}
