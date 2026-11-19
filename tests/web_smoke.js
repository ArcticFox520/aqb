#!/usr/bin/env node
/**
 * Frontend smoke test: loads the SPA modules with a minimal DOM stub and a
 * mocked API, then renders every page once to catch runtime errors
 * (missing helpers, undefined variables, bad DOM usage).
 *
 * Run: node tests/web_smoke.js
 */
"use strict";
const fs = require("fs");
const path = require("path");

const ROOT = path.join(__dirname, "..");

/* ----------------------------- DOM stub ----------------------------- */
class ClassList {
  constructor(node) { this.node = node; this.set = new Set(); }
  add(...cs) { cs.forEach((c) => this.set.add(c)); }
  remove(...cs) { cs.forEach((c) => this.set.delete(c)); }
  toggle(c, force) {
    if (force === undefined) this.set.has(c) ? this.set.delete(c) : this.set.add(c);
    else if (force) this.set.add(c);
    else this.set.delete(c);
    return this.set.has(c);
  }
  contains(c) { return this.set.has(c); }
}

class Node {
  constructor(tag) {
    this.tagName = (tag || "").toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.classList = new ClassList(this);
    this.dataset = {};
    this.style = {};
    this.attributes = {};
    this._text = "";
    this.value = "";
    this.checked = false;
    this.hidden = false;
    this.disabled = false;
    this.files = [];
    this.listeners = {};
  }
  get className() { return Array.from(this.classList.set).join(" "); }
  set className(v) { this.classList.set = new Set(String(v).split(/\s+/).filter(Boolean)); }
  get firstChild() { return this.children[0] || null; }
  get textContent() { return this._text + this.children.map((c) => c.textContent).join(""); }
  set textContent(v) { this.children = []; this._text = String(v); }
  appendChild(child) {
    if (child == null) return child;
    if (!(child instanceof Node)) {
      throw new TypeError("appendChild: parameter 1 is not of type 'Node' (" + typeof child + ": " + String(child).slice(0, 80) + ")");
    }
    if (child.parentNode) child.parentNode.removeChild(child);
    this.children.push(child);
    child.parentNode = this;
    return child;
  }
  append(...nodes) { nodes.flat(Infinity).forEach((n) => n != null && this.appendChild(n)); }
  replaceChildren(...nodes) {
    this.children = [];
    this._text = "";
    nodes.flat(Infinity).forEach((n) => n != null && this.appendChild(n));
  }
  removeChild(child) {
    const i = this.children.indexOf(child);
    if (i >= 0) this.children.splice(i, 1);
    child.parentNode = null;
    return child;
  }
  remove() { if (this.parentNode) this.parentNode.removeChild(this); }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  getAttribute(k) { return this.attributes[k]; }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  removeEventListener() {}
  dispatchEvent(ev) { (this.listeners[ev.type] || []).forEach((fn) => fn(ev)); return true; }
  click() { this.dispatchEvent({ type: "click", target: this, stopPropagation() {} }); }
  focus() {}
  querySelector() { return null; }
  querySelectorAll() { return []; }
}

const byId = {};
function makeRoot(id) { const n = new Node("div"); n.id = id; byId[id] = n; return n; }
makeRoot("app");
makeRoot("toast-root");
makeRoot("modal-root");

const docListeners = {};
global.document = {
  documentElement: new Node("html"),
  body: new Node("body"),
  title: "qbank",
  createElement: (tag) => new Node(tag),
  createTextNode: (text) => { const n = new Node("#text"); n._text = String(text); return n; },
  getElementById: (id) => byId[id] || null,
  addEventListener(type, fn) { (docListeners[type] = docListeners[type] || []).push(fn); },
  removeEventListener() {},
  querySelector: () => null,
};
global.Node = Node;
global.window = global;
global.location = { hash: "#/" };
global.localStorage = {
  store: {},
  getItem(k) { return this.store[k] ?? null; },
  setItem(k, v) { this.store[k] = String(v); },
};
global.matchMedia = () => ({ matches: false, addEventListener() {} });
global.CustomEvent = class CustomEvent {
  constructor(type, opts) { this.type = type; Object.assign(this, opts || {}); }
};
const listeners = {};
global.addEventListener = (t, fn) => { (listeners[t] = listeners[t] || []).push(fn); };
global.removeEventListener = () => {};
global.dispatchEvent = (ev) => { (listeners[ev.type] || []).forEach((fn) => fn(ev)); return true; };
global.setTimeout = setTimeout;
global.clearTimeout = clearTimeout;
global.requestAnimationFrame = (fn) => setTimeout(fn, 0);

/* ----------------------------- fixtures ----------------------------- */
const bank = {
  id: 1, name: "示例题库", description: "desc", kind: "normal", owner: "admin",
  question_count: 2, wrong_count: 1, updated_at: 1795000000, created_at: 1795000000,
};
const question = {
  id: 10, bank_id: 1, bank_name: "示例题库", type: "single", stem: "示例题干",
  options: [{ key: "A", text: "甲" }, { key: "B", text: "乙" }],
  answer: { choice: "A" }, explanation: "解析", knowledge_points: ["kp"],
  source_type: "manual", origin_question_id: 0, origin_stem: null,
  grading_criteria: "", case_sensitive: false, created_at: 1795000000, updated_at: 1795000000,
  blank_count: 0, derived_count: 0,
};
const publicQuestion = {
  id: 10, bank_id: 1, type: "single", stem: "示例题干",
  options: question.options, knowledge_points: ["kp"], source_type: "manual",
  origin_question_id: 0, origin_stem: null, blank_count: 0,
};
const examMeta = {
  id: 5, bank_id: 1, bank_name: "示例题库", question_count: 2, duration_sec: 1800,
  started_at: 1795000000, ends_at: 1795001800, status: "in_progress",
  correct_count: 0, total: 2, submitted_at: null, auto_submitted: false,
};
const examItems = [
  {
    id: 1, type: "single", stem: "考试题", options: question.options,
    knowledge_points: [], source_type: "manual", origin_question_id: 0,
    origin_stem: null, blank_count: 0, answer: { choice: "A" },
  },
];
const task = {
  id: 3, kind: "text", status: "success", progress: 1, total: 1, confirmed: false,
  error: null, created_at: 1795000000, finished_at: 1795000100, bank_id: 1, bank_name: "",
  items: [{ ...question, options: question.options, answer: { choice: "A" } }],
};
const stats = {
  summary: {
    submissions: 10, correct: 6, distinct_questions: 4, accuracy: 0.6,
    wrong_normal: 2, wrong_derived: 1, mastered_normal: 1, mastered_derived_groups: 0,
    threshold: 3, days: 30,
  },
  by_type: [{ type: "single", submissions: 5, correct: 3, wrong: 2 }],
  by_knowledge: [{ name: "kp", wrong: 2 }],
  by_bank: [{ bank_id: 1, name: "示例题库", submissions: 10, correct: 6, wrong: 2 }],
  daily: [{ date: "2026-11-19", submissions: 10, correct: 6, accuracy: 0.6 }],
  derived: { submissions: 1, correct: 0, accuracy: 0, origin_banks: [{ bank_id: 1, name: "示例题库", submissions: 1, correct: 0 }] },
  origins: [{ origin_id: 10, stem: "原题", correct_total: 1, wrong_total: 2, mastered: false, threshold: 6 }],
  exams: { count: 1, avg_score: 50 },
};
const wrongEntry = {
  id: 7, question_id: 10, wrong_count: 2, last_wrong_at: 1795000000, streak_correct: 0,
  mastered: false, active: true, stem: "错题题干", type: "single", knowledge_points: ["kp"],
  source_type: "manual", origin_question_id: 0, origin_stem: null, bank_id: 1,
  derived_count: 0, derived_correct: 0, derived_mastered: false, threshold: 3, derived_threshold: 6,
};
const me = {
  user: { id: 1, username: "admin", role: "admin", status: "active", created_at: 1795000000 },
  settings: { wrong_threshold: 3, derived_enabled: true, theme: "system" },
  csrf_token: "csrf", ai_configured: true, active_exam: null,
};
const aiConfig = {
  configured: true, source: "user", base_url: "https://api.example.com/v1", model: "mock",
  enabled: true, key_mask: "sk-****", has_user_config: true, has_admin_config: false,
};

const routes = [
  [/^\/api\/auth\/me$/, () => me],
  [/^\/api\/banks$/, () => [bank, { ...bank, id: 2, kind: "derived", name: "AI 衍生题库" }]],
  [/^\/api\/banks\/1$/, () => ({ ...bank, counts: { single: 1, multi: 0, judge: 0, fill: 0, short: 0 }, wrong: 1 })],
  [/^\/api\/banks\/1\/questions$/, () => ({ items: [question], total: 1, page: 1, page_size: 50 })],
  [/^\/api\/questions\/10$/, () => question],
  [/^\/api\/practice\/sessions$/, () => ({ id: 1, bank_id: 1, question_count: 1 })],
  [/^\/api\/practice\/sessions\/1\/questions/, () => ({ session_id: 1, bank_id: 1, items: [publicQuestion] })],
  [/^\/api\/practice\/submit$/, () => ({
    attempt_id: 1, correct: true, graded_by: "rule", correct_answer: { choice: "A" },
    explanation: "解析", question_type: "single", source_type: "manual",
  })],
  [/^\/api\/wrongbook\/origins/, () => ({ threshold: 3, items: [{ origin_id: 10, stem: "原题", correct_total: 1, wrong_total: 2, mastered: false, derived_count: 1, threshold: 6 }] })],
  [/^\/api\/wrongbook\/7$/, () => ({ ...wrongEntry, kind: "normal", question })],
  [/^\/api\/wrongbook/, () => ({ items: [wrongEntry], total: 1, threshold: 3 })],
  [/^\/api\/exams$/, () => ({ items: [examMeta] })],
  [/^\/api\/exams\/5$/, () => ({ ...examMeta, items: examItems })],
  [/^\/api\/exams\/6$/, () => ({
    ...examMeta, id: 6, status: "submitted", correct_count: 1, total: 2,
    submitted_at: 1795001000, auto_submitted: false,
    items: [
      { ...examItems[0], is_correct: true, correct_answer: { choice: "A" }, explanation: "解析", graded_by: "rule" },
      { ...examItems[0], id: 2, type: "short", is_correct: null, answer: { text: "答案" }, correct_answer: { reference: "参考" }, explanation: "解析", graded_by: "pending" },
    ],
  })],
  [/^\/api\/ai\/config$/, () => aiConfig],
  [/^\/api\/ai\/tasks\/3$/, () => task],
  [/^\/api\/ai\/tasks$/, () => ({ items: [task] })],
  [/^\/api\/stats/, () => stats],
  [/^\/api\/admin\/overview$/, () => ({ users: 2, active_users: 2, banks: 1, questions: 2, attempts: 3, pending_appeals: 0, tasks_running: 0, ai_failures_24h: 0, events_7d: 0 })],
  [/^\/api\/admin\/users$/, () => ({ total: 1, page: 1, items: [{ id: 1, username: "admin", role: "admin", status: "active", created_at: 1795000000, bank_count: 1, question_count: 2, attempt_count: 3, wrong_count: 1 }] })],
  [/^\/api\/admin\/appeals/, () => ({ pending_count: 0, items: [] })],
  [/^\/api\/admin\/ai-logs/, () => ({ items: [{ id: 1, user_id: 1, username: "admin", kind: "text_task", model: "m", duration_ms: 10, success: true, status_code: 200, error: null, created_at: 1795000000 }] })],
  [/^\/api\/admin\/ai-tasks/, () => ({ items: [{ id: 3, user_id: 1, username: "admin", kind: "text", status: "success", progress: 1, total: 1, error: null, created_at: 1795000000, finished_at: 1795000000, confirmed: false }] })],
  [/^\/api\/admin\/events/, () => ({ items: [] })],
  [/^\/api\/admin\/audit-logs/, () => ({ items: [] })],
  [/^\/api\/admin\/backups/, () => ({ items: [], policy: { interval_days: 7, keep: 4 } })],
];
global.fetch = async function (url) {
  const p = String(url).replace(/^https?:\/\/[^/]+/, "").split("?")[0];
  for (const [re, fn] of routes) {
    if (re.test(p)) return { ok: true, status: 200, headers: { get: () => "application/json" }, json: async () => ({ ok: true, data: fn() }) };
  }
  return { ok: true, status: 200, headers: { get: () => "application/json" }, json: async () => ({ ok: true, data: {} }) };
};
globalThis.window.API = undefined;

/* ----------------------------- load modules ----------------------------- */
function load(rel) {
  const code = fs.readFileSync(path.join(ROOT, rel), "utf8");
  // eslint-disable-next-line no-new-func
  new Function(code).call(globalThis);
}

load("web/js/api.js");
load("web/js/ui.js");
load("web/js/answers.js");
load("web/js/pages/banks.js");
load("web/js/pages/practice.js");
load("web/js/pages/exams.js");
load("web/js/pages/wrongbook.js");
load("web/js/pages/ai.js");
load("web/js/pages/stats.js");
load("web/js/pages/settings.js");
load("web/js/pages/admin.js");
load("web/js/app.js");

const API = globalThis.window.API;

async function run(name, fn) {
  try {
    await fn();
    console.log("page ok:", name);
    return true;
  } catch (e) {
    console.error("page FAILED:", name, "-", e && e.stack ? e.stack.split("\n").slice(0, 5).join("\n") : e);
    return false;
  }
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  let ok = true;
  // boot the real app shell (uses the real setHeader / navigation code)
  ok = (await run("boot shell", async () => {
    for (const fn of docListeners["DOMContentLoaded"] || []) await fn();
    await sleep(60);
    if (!byId["app"].children.length) throw new Error("shell not rendered");
  })) && ok;

  const cases = [
    ["banks", "/"],
    ["bankDetail", "/banks/1"],
    ["questionEdit(new)", "/banks/1/questions/new"],
    ["questionEdit(edit)", "/questions/10/edit"],
    ["practice", "/practice/1"],
    ["exams", "/exams"],
    ["examNew", "/exams/new"],
    ["exam(in progress)", "/exams/5"],
    ["exam(result)", "/exams/6"],
    ["wrongbook", "/wrongbook"],
    ["wrongbook(derived)", "/derived"],
    ["aiGenerate", "/ai/generate"],
    ["aiTask", "/ai/tasks/3"],
    ["aiConfig", "/ai/config"],
    ["stats", "/stats"],
    ["settings", "/settings"],
    ["admin", "/admin"],
  ];
  function findButton(node, text) {
    if (!node) return null;
    if (node.tagName === "BUTTON" && node.textContent.includes(text)) return node;
    for (const child of node.children) {
      const found = findButton(child, text);
      if (found) return found;
    }
    return null;
  }

  ok = (await run("banks modal", async () => {
    globalThis.location.hash = "#/";
    await window.QB.route();
    const btn = findButton(byId["app"], "新建题库");
    if (!btn) throw new Error("create-bank button not found");
    btn.click();
    if (!byId["modal-root"].children.length) throw new Error("modal was not appended");
  })) && ok;

  for (const [name, path] of cases) {
    ok = (await run(name, async () => {
      globalThis.location.hash = "#" + path;
      await window.QB.route();
      await sleep(5);
    })) && ok;
  }
  console.log(ok ? "RESULT: PASS" : "RESULT: FAIL");
  process.exit(ok ? 0 : 1);
})();
