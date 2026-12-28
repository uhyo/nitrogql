/**
 * A source that breaks the loader when it is converted.
 */
export const breakingSource = "# break the loader";

/**
 * Makes instances of the loader's WebAssembly module break on `breakingSource`:
 * the call that receives it traps, and so does every later one, as after a panic
 * in the Rust code. No real source is known to do so.
 * This has to be called before the loader is created.
 * @returns the instances in order of creation, and a function to undo this
 */
export function makeLoaderBreakable() {
  /** @type {WebAssembly.Instance[]} */
  const instances = [];
  const OriginalInstance = WebAssembly.Instance;
  WebAssembly.Instance = class extends OriginalInstance {
    constructor(...args) {
      super(...args);
      if ("initiate_task" in this.exports) {
        const exports = makeBreakable(this.exports);
        Object.defineProperty(this, "exports", { value: exports });
        instances.push(this);
      }
    }
  };
  return {
    instances,
    restore() {
      WebAssembly.Instance = OriginalInstance;
    },
  };
}

/**
 * @param {WebAssembly.Exports} exports
 */
function makeBreakable(exports) {
  let isBroken = false;
  const wrapped = { ...exports };
  for (const [name, fn] of Object.entries(exports)) {
    if (typeof fn !== "function") {
      continue;
    }
    wrapped[name] = (...args) => {
      if (name === "initiate_task") {
        const [, , ptr, size] = args;
        const source = new Uint8Array(exports.memory.buffer, ptr, size);
        isBroken ||= new TextDecoder().decode(source) === breakingSource;
      }
      if (isBroken) {
        throw new WebAssembly.RuntimeError("unreachable");
      }
      return fn(...args);
    };
  }
  return wrapped;
}
