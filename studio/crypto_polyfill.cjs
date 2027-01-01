// Polyfill for Node.js v16 compatibility with Vite 6 (CJS version)
const nodeCrypto = require("node:crypto");
const webcrypto = nodeCrypto.webcrypto || nodeCrypto;
if (typeof globalThis.crypto === "undefined") {
  globalThis.crypto = {};
}
if (typeof globalThis.crypto.getRandomValues !== "function") {
  globalThis.crypto.getRandomValues = (buf) => {
    webcrypto.randomFillSync(buf);
    return buf;
  };
}
