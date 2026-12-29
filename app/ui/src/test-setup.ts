// Test setup: what jsdom lacks and @xyflow/react (and TerminalView) use.
// Harmless in the node environment, where nothing reads these.

class ResizeObserverStub {
  constructor(private cb: (entries: { target: Element }[]) => void = () => {}) {}
  // React Flow draws an edge only once it has measured both nodes' handles,
  // which it does from here; the sizes come from the offset* stubs below.
  observe(target: Element) {
    queueMicrotask(() => this.cb([{ target }]));
  }
  unobserve() {}
  disconnect() {}
}

/** Just enough for React Flow: the scale of a CSS transform. */
class DOMMatrixReadOnlyStub {
  m22: number;
  constructor(transform?: string) {
    const scale = transform?.match(/scale\(([\d.]+)\)/)?.[1];
    this.m22 = scale !== undefined ? Number(scale) : 1;
  }
}

const g = globalThis as Record<string, unknown>;
g.ResizeObserver ??= ResizeObserverStub;
g.DOMMatrixReadOnly ??= DOMMatrixReadOnlyStub;

// jsdom lays nothing out: React Flow measures its container and nodes
// through these, so give elements their inline size (or 1 px).
if (typeof HTMLElement !== "undefined") {
  Object.defineProperties(HTMLElement.prototype, {
    offsetWidth: {
      get(this: HTMLElement) {
        return parseFloat(this.style.width) || 1;
      },
    },
    offsetHeight: {
      get(this: HTMLElement) {
        return parseFloat(this.style.height) || 1;
      },
    },
  });
}
