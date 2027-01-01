export function ExtensionsView() {
  return (
    <div className="view extensions">
      <h3>Extensions</h3>
      <p className="note">
        Vykro Studio includes built-in language intelligence for Vykro (syntax highlighting, diagnostics, completions, Go to Definition, references, rename, formatting) powered by the real <code>vykro lsp</code> language server. There is no third-party extension marketplace or extension host integrated in this milestone.
      </p>
      <div className="built-in">
        <h4>Built-in capabilities</h4>
        <ul>
          <li>Monaco Editor with Vykro Monarch tokenizer</li>
          <li>Real `vykro lsp` diagnostics and completions</li>
          <li>Go to Definition / References / Rename</li>
          <li>Document formatting (`vykro fmt`)</li>
          <li>Integrated terminal (ConPTY)</li>
          <li>DAP-backed interpreter debugging</li>
        </ul>
      </div>
    </div>
  );
}