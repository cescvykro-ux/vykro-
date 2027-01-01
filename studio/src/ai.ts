import { api, errText } from "./api";
import { getState, logIde, pushToast, setState } from "./store";
import type {
  AiChatMessage,
  AiConfigPublic,
  ProposedEdit,
} from "./types";

export function aiNotConfigured(): boolean {
  const cfg = getState().aiConfig;
  return !cfg || !cfg.configured;
}

export async function refreshAiConfig(): Promise<void> {
  try {
    const cfg = await api.getAiConfig();
    setState({ aiConfig: cfg, aiError: null });
  } catch (e) {
    logIde("AI", `could not read config: ${errText(e)}`);
  }
}

export async function configureAi(
  baseUrl: string,
  model: string,
  apiKey?: string | null,
  clearKey = false,
): Promise<AiConfigPublic> {
  const cfg = await api.setAiConfig(baseUrl, model, apiKey ?? null, clearKey);
  setState({ aiConfig: cfg, aiError: null });
  return cfg;
}

export async function sendAiMessage(
  messages: AiChatMessage[],
  temperature: number = 0.2,
): Promise<AiConfigPublic | { content: string; error?: string }> {
  if (aiNotConfigured()) {
    const err = "AI assistant is not configured. Open Settings (AI) and enter a real OpenAI-compatible endpoint (base URL, model, API key).";
    setState({ aiError: err });
    pushToast("error", err);
    return { content: "", error: err };
  }
  setState({ aiBusy: true, aiError: null });
  try {
    const result = await api.aiChat(messages, temperature);
    setState({ aiBusy: false });
    return result;
  } catch (e) {
    const msg = errText(e);
    setState({ aiBusy: false, aiError: msg });
    pushToast("error", `AI request failed: ${msg}`);
    logIde("AI", `request failed: ${msg}`);
    return { content: "", error: msg };
  }
}

export function parseAiEditBlocks(content: string): ProposedEdit[] {
  const edits: ProposedEdit[] = [];
  const re = /```vykro-edit\s+path="([^"]+)"\s*([\s\S]*?)```/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(content)) !== null) {
    const path = match[1];
    let body = match[2];
    // Trim a leading newline right after the opening tag for cleaner diffs.
    if (body.startsWith("\n")) body = body.slice(1);
    if (body.endsWith("\n")) body = body.slice(0, -1);
    edits.push({ path, newContent: body, expectedOriginal: null });
  }
  return edits;
}