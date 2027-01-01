import { useEffect, useState } from "react";
import { useStudioState, setState } from "./store";
import {
  openFile,
  deleteWorkspaceEntry,
  renameWorkspaceEntry,
  refreshTree,
} from "./actions";
import type { FileNode } from "./types";

export function ExplorerView() {
  const { workspace, tree, treeError, hasManifest, openFiles, activePath } = useStudioState();

  useEffect(() => {
    if (workspace && tree.length === 0) {
      void refreshTree();
    }
  }, [workspace]);

  const handleOpen = (path: string) => {
    void openFile(path);
  };

  const handleNewFile = () => {
    const parent = workspace?.root ?? "";
    setState({ modal: { kind: "new_entry", parent, isDir: false } });
  };

  const handleNewFolder = () => {
    const parent = workspace?.root ?? "";
    setState({ modal: { kind: "new_entry", parent, isDir: true } });
  };

  return (
    <div className="view explorer">
      <div className="toolbar">
        <button className="btn btn-sm" title="New File" onClick={handleNewFile}>📄</button>
        <button className="btn btn-sm" title="New Folder" onClick={handleNewFolder}>📁</button>
        <button className="btn btn-sm" title="Refresh" onClick={() => void refreshTree()}>↻</button>
      </div>
      {treeError && <div className="error">{treeError}</div>}
      <ul className="tree">
        {tree.map((node) => (
          <TreeNode key={node.path} node={node} onOpen={handleOpen} openFiles={openFiles} activePath={activePath} />
        ))}
      </ul>
      {hasManifest && <div className="hint">VPM manifest (vykro.toml) detected.</div>}
      {!hasManifest && workspace && <div className="hint">No vykro.toml manifest — create one to use VPM.</div>}
    </div>
  );
}

function TreeNode({
  node,
  onOpen,
  openFiles,
  activePath,
}: {
  node: FileNode;
  onOpen: (path: string) => void;
  openFiles: { path: string; name: string }[];
  activePath: string | null;
}) {
  const [expanded, setExpanded] = useState(node.isDir);
  const [editName, setEditName] = useState<string | null>(null);

  const isActive = activePath === node.path;
  const isOpen = openFiles.some((f) => f.path === node.path);

  const handleClick = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (node.isDir) {
      setExpanded(!expanded);
    } else {
      onOpen(node.path);
    }
  };

  const handleRename = () => setEditName(node.name);
  const handleDelete = async () => {
    await deleteWorkspaceEntry(node.path);
  };

  if (editName) {
    return (
      <li className="tree-item editing">
        <input
          defaultValue={node.name}
          autoFocus
          onBlur={(e) => {
            const value = e.currentTarget.value.trim();
            if (!value) { setEditName(null); return; }
            void renameWorkspaceEntry(node.path, value).then(() => setEditName(null));
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              const value = (e.currentTarget as HTMLInputElement).value.trim();
              if (!value) { setEditName(null); return; }
              void renameWorkspaceEntry(node.path, value).then(() => setEditName(null));
            }
            if (e.key === "Escape") setEditName(null);
          }}
        />
      </li>
    );
  }

  return (
    <li className="tree-item">
      <div
        className="tree-label"
        onClick={handleClick}
        style={{ fontWeight: isActive ? 600 : 400, opacity: isOpen ? 1 : 0.85 }}
      >
        {node.isDir ? (
          <>
            <span className="toggle" onClick={(e) => { e.stopPropagation(); setExpanded(!expanded); }}>
              {expanded ? "▾" : "▸"}
            </span>
            <span className="icon">📁</span> {node.name}
          </>
        ) : (
          <>
            <span className="icon">{node.name.endsWith(".vyk") ? "📄" : "📝"}</span> {node.name}
          </>
        )}
        <div className="tree-actions">
          <button className="btn-icon" title="Rename" onClick={handleRename}>✎</button>
          <button className="btn-icon danger" title="Delete" onClick={handleDelete}>🗑</button>
        </div>
      </div>
      {node.isDir && expanded && node.children && (
        <ul className="tree-children">
          {node.children.map((child) => (
            <TreeNode
              key={child.path}
              node={child}
              onOpen={onOpen}
              openFiles={openFiles}
              activePath={activePath}
            />
          ))}
        </ul>
      )}
    </li>
  );
}