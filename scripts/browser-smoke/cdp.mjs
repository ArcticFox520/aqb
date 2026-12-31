import fs from "node:fs";
import path from "node:path";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export class CDP {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
    this.consoleErrors = [];
    this.errors = [];
  }

  async connect() {
    this.ws = new WebSocket(this.wsUrl);
    await new Promise((resolve, reject) => {
      this.ws.addEventListener("open", resolve, { once: true });
      this.ws.addEventListener("error", reject, { once: true });
    });
    this.ws.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.id) {
        const entry = this.pending.get(message.id);
        this.pending.delete(message.id);
        if (!entry) return;
        if (message.error) entry.reject(new Error(JSON.stringify(message.error)));
        else entry.resolve(message.result);
        return;
      }
      if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error") {
        const text = (message.params.args || [])
          .map((item) => item.value ?? item.description ?? "")
          .join(" ");
        this.consoleErrors.push(text);
      }
      if (message.method === "Runtime.exceptionThrown") {
        this.consoleErrors.push(
          message.params.exceptionDetails?.text ||
            message.params.exceptionDetails?.exception?.description ||
            "exception",
        );
      }
      if (message.method === "Log.entryAdded" && message.params.entry.level === "error") {
        this.consoleErrors.push(message.params.entry.text);
      }
      for (const handler of this.listeners.get(message.method) || []) {
        handler(message.params);
      }
      for (const handler of this.listeners.get("*") || []) {
        handler(message);
      }
    });
    for (const method of ["Runtime.enable", "Page.enable", "DOM.enable", "Log.enable", "Network.enable"]) {
      await this.send(method);
    }
    await this.send("Network.setCacheDisabled", { cacheDisabled: true });
    this.on("Page.javascriptDialogOpening", () => { this.send("Page.handleJavaScriptDialog", { accept: true }).catch(() => {}); });
  }

  send(method, params = {}) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  on(method, handler) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(handler);
  }

  async evaluate(expression) {
    const result = await this.send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (result.exceptionDetails) {
      throw new Error(
        result.exceptionDetails.text ||
          result.exceptionDetails.exception?.description ||
          "evaluation failed",
      );
    }
    return result.result?.value;
  }

  async waitFor(expression, timeout = 20000) {
    const started = Date.now();
    while (Date.now() - started < timeout) {
      try {
        if (await this.evaluate(expression)) return true;
      } catch {
        // navigation can invalidate the context briefly
      }
      await sleep(250);
    }
    throw new Error(`waitFor timeout: ${expression}`);
  }

  async goto(url, timeout = 20000) {
    await this.send("Page.navigate", { url });
    await this.waitFor("document.readyState === 'complete'", timeout);
    await sleep(500);
  }

  async clickText(text, selector = "button") {
    const clicked = await this.evaluate(`(() => {
      const nodes = [...document.querySelectorAll(${JSON.stringify(selector)})];
      const node = nodes.find((item) => (item.textContent || "").trim().includes(${JSON.stringify(text)}));
      if (!node) return false;
      if (node.disabled) return false;
      node.scrollIntoView({ block: "center" });
      node.click();
      return true;
    })()`);
    if (!clicked) throw new Error(`click target not found: ${text}`);
    await sleep(400);
  }

  async setValue(selector, value, event = "input") {
    const ok = await this.evaluate(`(() => {
      const node = document.querySelector(${JSON.stringify(selector)});
      if (!node) return false;
      const setter = Object.getOwnPropertyDescriptor(
        node instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype :
        node instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype,
        "value",
      ).set;
      setter.call(node, ${JSON.stringify(value)});
      node.dispatchEvent(new Event(${JSON.stringify(event)}, { bubbles: true }));
      return true;
    })()`);
    if (!ok) throw new Error(`input not found: ${selector}`);
    await sleep(150);
  }

  async screenshot(filePath) {
    const result = await this.send("Page.captureScreenshot", {
      format: "png",
      captureBeyondViewport: false,
    });
    fs.mkdirSync(path.dirname(filePath), { recursive: true });
    fs.writeFileSync(filePath, Buffer.from(result.data, "base64"));
  }

  async setFile(selector, files) {
    const doc = await this.send("DOM.getDocument", { depth: 1 });
    const found = await this.send("DOM.querySelector", {
      nodeId: doc.root.nodeId,
      selector,
    });
    if (!found.nodeId) throw new Error(`file input not found: ${selector}`);
    await this.send("DOM.setFileInputFiles", { nodeId: found.nodeId, files });
    await sleep(800);
  }

  async close() {
    this.ws.close();
  }
}

export async function connectBrowser() {
  const port = process.env.AQB_CDP_PORT || "9222";
  const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
  const target =
    targets.find((item) => item.type === "page" && item.url === "about:blank") ||
    targets.find((item) => item.type === "page");
  if (!target) throw new Error("no page target");
  const cdp = new CDP(target.webSocketDebuggerUrl);
  await cdp.connect();
  return cdp;
}

