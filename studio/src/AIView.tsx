import { useState, useEffect } from "react";
import { useStudioState } from "./store";
import { configureAi, parseAiEditBlocks, sendAiMessage } from "./ai";

export function AIView() {
  const { aiConfig, aiMessages, aiBusy, aiError } = useStudioState();
  const [input, setInput] = useState("");
  const [localMessages, setLocalMessages] = useState<{ role: "user" | "assistant"; content: string }[]>(aiMessages);

  useEffect(() => {
    setLocalMessages(aiMessages);
  }, [aiMessages]);

  const configured = aiConfig?.configured ?? false;

  const handleConfigure = async (e: React.FormEvent) => {
    e.preventDefault();
    const form = e.currentTarget as HTMLFormElement;
    const baseUrl = (form.elements.namedItem("baseUrl") as HTMLInputElement).value;
    const model = (form.elements.namedItem("model") as HTMLInputElement).value;
    const apiKey = (form.elements.namedItem("apiKey") as HTMLInputElement).value || undefined;
    try {
      await configureAi(baseUrl, model, apiKey);
    } catch {
      // error handled in configureAi
    }
  };

  const handleSend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!input.trim()) return;
    const userMsg = input;
    setInput("");
    setLocalMessages([...localMessages, { role: "user", content: userMsg }]);
    const msgs = [
      { role: "system" as const, content: "You are a Vykro programming assistant." },
      ...localMessages,
      { role: "user" as const, content: userMsg },
    ];
    const result = await sendAiMessage(msgs);
    if ("content" in result && result.content) {
      const edits = parseAiEditBlocks(result.content);
      setLocalMessages([...localMessages, { role: "assistant", content: result.content }]);
      if (edits.length > 0) {
        (window as any).__vykroAiEdits = edits;
      }
    }
  };

  if (!configured) {
    return (
      <div className="view ai not-configured">
        <div className="banner">
          <h3>AI Assistant — Not Configured</h3>
          <p>Enter a real OpenAI-compatible endpoint (base URL, model, API key) to enable AI chat and code-editing suggestions.</p>
          <form onSubmit={handleConfigure} className="config-form">
            <input name="baseUrl" placeholder="Base URL (e.g. http://localhost:11434/v1)" required />
            <input name="model" placeholder="Model (e.g. vykro-assistant)" required />
            <input name="apiKey" type="password" placeholder="API key (optional)" />
            <button className="btn btn-sm" type="submit">Save AI Config</button>
          </form>
          <p className="hint">Settings are stored in %APPDATA%/vykro-studio/ai-config.json (or VYKRO_AI_BASE_URL / VYKRO_AI_MODEL / VYKRO_AI_API_KEY env vars).</p>
        </div>
      </div>
    );
  }

  return (
    <div className="view ai configured">
      <div className="header">
        <h3>AI Assistant</h3>
        <span className="model-badge">{aiConfig?.model}</span>
      </div>
      <div className="chat">
        {localMessages.map((m, i) => (
          <div key={i} className={`message ${m.role}`}>
            <strong>{m.role === "user" ? "You" : "Assistant"}:</strong>{" "}
            <span className="content">{m.content}</span>
          </div>
        ))}
        {aiError && <div className="error">{aiError}</div>}
      </div>
      <form onSubmit={handleSend} className="chat-input-form">
        <textarea
          value={input}
          onChange={(e) => setInput(e.currentTarget.value)}
          placeholder="Ask about your Vykro code…"
          rows={2}
          disabled={aiBusy}
        />
        <button className="btn btn-sm send-btn" type="submit" disabled={aiBusy || !input.trim()}>
          {aiBusy ? "Sending…" : "Send"}
        </button>
      </form>
      {(window as any).__vykroAiEdits && (
        <div className="ai-edits">
          <h4>Proposed file edits</h4>
          <p>{(window as any).__vykroAiEdits.length} edit block(s) detected.</p>
        </div>
      )}
    </div>
  );
}