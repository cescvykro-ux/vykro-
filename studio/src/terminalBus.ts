type DataCallback = (bytes: Uint8Array) => void;
type ExitCallback = (exitCode: number) => void;

const dataSubs = new Map<number, Set<DataCallback>>();
const exitSubs = new Map<number, Set<ExitCallback>>();

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export const terminalBus = {
  emitData(ptyId: number, bytesBase64: string): void {
    const set = dataSubs.get(ptyId);
    if (!set) return;
    const bytes = base64ToBytes(bytesBase64);
    for (const cb of set) cb(bytes);
  },
  emitExit(ptyId: number, exitCode: number): void {
    const set = exitSubs.get(ptyId);
    if (!set) return;
    for (const cb of set) cb(exitCode);
  },
  onData(ptyId: number, cb: DataCallback): () => void {
    let set = dataSubs.get(ptyId);
    if (!set) {
      set = new Set();
      dataSubs.set(ptyId, set);
    }
    set.add(cb);
    return () => {
      set.delete(cb);
      if (set.size === 0) dataSubs.delete(ptyId);
    };
  },
  onExit(ptyId: number, cb: ExitCallback): () => void {
    let set = exitSubs.get(ptyId);
    if (!set) {
      set = new Set();
      exitSubs.set(ptyId, set);
    }
    set.add(cb);
    return () => {
      set.delete(cb);
      if (set.size === 0) exitSubs.delete(ptyId);
    };
  },
};
