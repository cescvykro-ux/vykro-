import { useState } from "react";
import { useStudioState, setState, pushToast } from "./store";
import { api, errText } from "./api";
import { createWorkspaceEntry } from "./actions";
import type { ModalState } from "./store";

export function Modals() {
  const { modal } = useStudioState();
  if (!modal) return null;

  switch (modal.kind) {
    case "confirm":
      return <ConfirmModal modal={modal} />;
    case "unsaved":
      return <UnsavedModal modal={modal} />;
    case "new_entry":
      return <NewEntryModal parent={modal.parent} isDir={modal.isDir} />;
    case "new_project":
      return <NewProjectModal />;
    case "goto_line":
      return <GotoLineModal />;
    case "ai_diff":
      return <AIDiffModal previews={modal.previews} edits={modal.edits} />;
  }
  return null;
}

function closeModal() {
  setState({ modal: null });
}

function ConfirmModal({ modal }: { modal: Extract<ModalState, { kind: "confirm" }> }) {
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>{modal.title}</h3>
        <p>{modal.message}</p>
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button
            className={`btn btn-sm ${modal.danger ? "danger" : ""}`}
            onClick={async () => {
              await modal.onConfirm?.();
              closeModal();
            }}
          >
            {modal.confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

function UnsavedModal({ modal }: { modal: Extract<ModalState, { kind: "unsaved" }> }) {
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>Unsaved Changes</h3>
        <p>Save changes to <strong>{modal.path.split(/[\\/]/).pop() ?? modal.path}</strong> before closing?</p>
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button className="btn btn-sm" onClick={async () => { closeModal(); await modal.onDiscard?.(); }}>Discard</button>
          <button className="btn btn-sm" onClick={async () => { closeModal(); await modal.onSave?.(); }}>Save</button>
        </div>
      </div>
    </div>
  );
}

function NewEntryModal({ parent, isDir }: { parent: string; isDir: boolean }) {
  const [name, setName] = useState("");
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>{isDir ? "New Folder" : "New File"}</h3>
        <input
          autoFocus
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          placeholder={isDir ? "folder name" : "file name (e.g. main.vyk)"}
        />
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button className="btn btn-sm" onClick={async () => { closeModal(); await createWorkspaceEntry(parent, name.trim(), isDir); }} disabled={!name.trim()}>
            Create
          </button>
        </div>
      </div>
    </div>
  );
}

function NewProjectModal() {
  const [parent, setParent] = useState("");
  const [projName, setProjName] = useState("");
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>New Vykro Project</h3>
        <input value={parent} onChange={(e) => setParent(e.currentTarget.value)} placeholder="Parent folder" />
        <input value={projName} onChange={(e) => setProjName(e.currentTarget.value)} placeholder="Project name" />
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button
            className="btn btn-sm"
            onClick={async () => {
              closeModal();
              const jobId = await api.startJob({ kind: "new_project", parent_dir: parent.trim(), name: projName.trim() });
              if (jobId !== null) pushToast("info", "Creating project…");
            }}
            disabled={!parent.trim() || !projName.trim()}
          >
            Create
          </button>
        </div>
      </div>
    </div>
  );
}

function GotoLineModal() {
  const [line, setLine] = useState("");
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>Go to Line</h3>
        <input autoFocus type="number" value={line} onChange={(e) => setLine(e.currentTarget.value)} placeholder="Line number" />
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button className="btn btn-sm" onClick={() => { closeModal(); }} disabled={!line.trim()}>Go</button>
        </div>
      </div>
    </div>
  );
}

function AIDiffModal({ previews, edits }: { previews: any[]; edits: any[] }) {
  return (
    <div className="modal-overlay">
      <div className="modal">
        <h3>AI Proposed Edits</h3>
        <p>{previews.length} file(s) proposed. Review and apply.</p>
        <ul>
          {previews.map((p) => (
            <li key={p.path}>{p.path} — {p.changed ? "changed" : "unchanged"}</li>
          ))}
        </ul>
        <div className="modal-actions">
          <button className="btn btn-sm" onClick={closeModal}>Cancel</button>
          <button
            className="btn btn-sm"
            onClick={async () => {
              try {
                await api.applyAiEdits(edits);
                closeModal();
                pushToast("success", "AI edits applied");
              } catch (e) {
                pushToast("error", errText(e));
              }
            }}
          >
            Apply All
          </button>
        </div>
      </div>
    </div>
  );
}