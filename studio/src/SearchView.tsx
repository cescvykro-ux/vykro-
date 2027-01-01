import { useState, useCallback } from "react";
import { useStudioState } from "./store";
import { errText } from "./api";
import {
  searchInWorkspace,
  openFile,
} from "./actions";
import type { SearchOptions, SearchMatch } from "./types";

export function SearchView() {
  const { workspace } = useStudioState();
  const [query, setQuery] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [regex, setRegex] = useState(false);
  const [wholeWord, setWholeWord] = useState(false);
  const [includeGlob, setIncludeGlob] = useState("");
  const [results, setResults] = useState<SearchMatch[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSearch = useCallback(async () => {
    if (!query.trim()) {
      setResults([]);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const options: SearchOptions = {
        query,
        caseSensitive,
        regex,
        wholeWord,
        includeGlob: includeGlob || undefined,
      };
      const res = await searchInWorkspace(options);
      setResults(res.matches);
      if (res.error) setError(res.error);
    } catch (e) {
      setError(errText(e));
    } finally {
      setLoading(false);
    }
  }, [query, caseSensitive, regex, wholeWord, includeGlob]);

  const handleOpen = (match: SearchMatch) => {
    void openFile(match.file);
  };

  if (!workspace) {
    return <div className="view search empty">Open a folder to search across project files.</div>;
  }

  return (
    <div className="view search">
      <div className="toolbar">
        <input
          className="search-input"
          placeholder="Search files…"
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && handleSearch()}
        />
        <button className="btn btn-sm" onClick={handleSearch} disabled={loading || !query.trim()}>
          {loading ? "Searching…" : "Search"}
        </button>
      </div>
      <div className="options">
        <label><input type="checkbox" checked={caseSensitive} onChange={(e) => setCaseSensitive(e.currentTarget.checked)} /> Aa</label>
        <label><input type="checkbox" checked={regex} onChange={(e) => setRegex(e.currentTarget.checked)} /> .*</label>
        <label><input type="checkbox" checked={wholeWord} onChange={(e) => setWholeWord(e.currentTarget.checked)} /> ♺</label>
        <input className="glob-input" placeholder="Glob (e.g. src/**/*.vyk)" value={includeGlob} onChange={(e) => setIncludeGlob(e.currentTarget.value)} />
      </div>
      {error && <div className="error">{error}</div>}
      <div className="results">
        {results.length === 0 && !loading && <div className="empty">No matches.</div>}
        {results.map((match) => (
          <div key={`${match.file}:${match.line}`} className="result" onClick={() => handleOpen(match)}>
            <div className="result-file">{match.file}</div>
            <div className="result-line">
              <span className="line-no">{match.line}</span>
              <span className="line-text">{match.lineText}</span>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}