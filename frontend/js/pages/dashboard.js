import { ApiError, apiGet } from "../api.js";
import { el } from "../dom.js";
import { notice } from "../components/notice.js";

const SESSION_TYPES = { practice: "练习", review: "复习", exam: "考试" };
const SESSION_STATUS = {
  in_progress: "进行中",
  paused: "已暂停",
  finished: "已结束",
  cancelled: "已取消",
};
const TASK_TYPES = {
  document_parse: "文档解析",
  ocr: "OCR 识别",
  document_analysis: "文档分析",
  knowledge_extraction: "知识点提取",
  question_generation: "题目生成",
  question_import: "题目导入",
  question_export: "题目导出",
  text_grading: "文字阅卷",
  image_recognition: "图片识别",
  image_grading: "图片阅卷",
  backup: "数据备份",
  stats_rebuild: "统计重建",
};
const TASK_STATUS = {
  pending: "等待执行",
  running: "执行中",
  succeeded: "成功",
  partial: "部分成功",
  failed: "失败",
  cancelled: "已取消",
};

const dateFormatter = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
});

function formatTime(value) {
  if (!value) {
    return "—";
  }
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "—" : dateFormatter.format(date);
}

function describeError(error) {
  if (error instanceof ApiError) {
    const parts = [error.message];
    if (error.requestId) {
      parts.push(`请求 ID：${error.requestId}`);
    }
    return parts.join(" · ");
  }
  return error ? String(error.message || error) : "未知错误";
}

function sectionTitle(title, eyebrow) {
  return el("div", { class: "section-title" }, [
    el("h2", { text: title }),
    el("span", { class: "eyebrow", text: eyebrow }),
  ]);
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// OVERVIEW" }),
    el("h1", { class: "page-title", text: "总览" }),
    el("p", {
      class: "page-lede",
      text: "读取当前题库、资料、后台任务与学习记录的真实状态。",
    }),
  ]);
}

function renderQueue(counts) {
  const items = [
    {
      label: "待审核题目",
      value: counts.questions_pending_review,
      note: "AI 生成后等待人工审核",
    },
    {
      label: "待确认阅卷",
      value: counts.pending_confirmations,
      note: "确认前不计入正式成绩",
    },
    {
      label: "今日到期复习",
      value: counts.due_reviews,
      note: "间隔复习中已到期的题目",
    },
    {
      label: "解析中资料",
      value: counts.documents_parsing,
      note: "排队或正在解析的资料",
    },
  ];
  const value = (number) => Number(number ?? 0);

  return el("section", { class: "overview-section" }, [
    sectionTitle("待处理队列", "// QUEUE"),
    el(
      "div",
      { class: "queue-grid" },
      items.map((item) =>
        el(
          "article",
          {
            class: `stat${value(item.value) > 0 ? " is-attention" : ""}`,
            "aria-label": `${item.label} ${value(item.value)}`,
          },
          [
            el("span", { class: "stat-label", text: item.label }),
            el("strong", { class: "stat-value", text: String(value(item.value)) }),
            el("span", { class: "stat-note", text: item.note }),
          ],
        ),
      ),
    ),
  ]);
}

function renderTotals(counts) {
  const cells = [
    ["已审核题目", counts.questions_approved],
    ["未掌握错题", counts.wrong_active],
    ["待处理任务", counts.background_pending],
    ["24h 失败任务", counts.background_failed_24h],
  ];
  return el(
    "div",
    { class: "total-strip" },
    cells.map(([label, value]) =>
      el("div", { class: "total-cell" }, [
        el("strong", { text: String(Number(value ?? 0)) }),
        el("span", { text: label }),
      ]),
    ),
  );
}

function renderStudyStats(statistics) {
  if (!statistics) return null;
  const cells = [
    ["已确认练习", statistics.total_practice_sessions],
    ["已确认答题", statistics.total_confirmed_answers],
    ["正确率", `${Math.round(Number(statistics.accuracy || 0) * 1000) / 10}%`],
    ["得分率", `${Math.round(Number(statistics.score_rate || 0) * 1000) / 10}%`],
    ["已确认考试", statistics.confirmed_exam_count],
    ["待复习", statistics.due_review_count],
  ];
  return el("section", { class: "overview-section" }, [
    sectionTitle("学习概况", "// CONFIRMED ONLY"),
    el("p", {
      class: "small-print",
      text: "仅统计已确认成绩；待确认阅卷未计入正式学习数据。",
    }),
    el(
      "div",
      { class: "total-strip" },
      cells.map(([label, value]) =>
        el("div", { class: "total-cell" }, [
          el("strong", { text: String(value ?? 0) }),
          el("span", { text: label }),
        ]),
      ),
    ),
    el(
      "div",
      { class: "button-row" },
      [
        el("a", { class: "button button-primary", href: "/statistics", "data-link": "" }, ["查看完整统计"]),
      ],
    ),
  ]);
}

function recordRow(title, meta, side) {
  return el("div", { class: "record" }, [
    el("div", { class: "record-main" }, [
      el("span", { class: "record-title", text: title }),
      el("span", { class: "record-meta", text: meta }),
    ]),
    el("div", { class: "record-side" }, side),
  ]);
}

function renderSessions(dashboard) {
  const sessions = dashboard?.recent_sessions ?? [];
  const body = sessions.length
    ? el(
        "div",
        { class: "record-list" },
        sessions.map((session) =>
          recordRow(
            session.title || SESSION_TYPES[session.session_type] || session.session_type,
            `${formatTime(session.started_at)} · ${SESSION_TYPES[session.session_type] || session.session_type} · ${
              SESSION_STATUS[session.status] || session.status
            }`,
            [
              el("strong", { text: String(session.confirmed_count ?? 0) }),
              ` / ${Number(session.answer_count ?? 0)} 已确认`,
            ],
          ),
        ),
      )
    : el("p", {
        class: "empty-panel",
        text: "还没有练习或考试记录。这里会显示最近的学习会话。",
      });

  return el("section", { class: "panel" }, [
    el("div", { class: "panel-title" }, [
      el("h3", { text: "最近学习" }),
      el("span", { class: "eyebrow", text: "// SESSIONS" }),
    ]),
    body,
  ]);
}

function renderTasks(dashboard) {
  const tasks = dashboard?.recent_tasks ?? [];
  const body = tasks.length
    ? el(
        "div",
        { class: "record-list" },
        tasks.map((task) =>
          recordRow(
            TASK_TYPES[task.task_type] || task.task_type,
            `${formatTime(task.created_at)} · ${TASK_STATUS[task.status] || task.status}`,
            [`${Number(task.progress ?? 0)}%`],
          ),
        ),
      )
    : el("p", { class: "empty-panel", text: "暂无后台任务。" });

  return el("section", { class: "panel" }, [
    el("div", { class: "panel-title" }, [
      el("h3", { text: "后台任务" }),
      el("span", { class: "eyebrow", text: "// TASKS" }),
    ]),
    body,
  ]);
}

function healthRow(label, ok, value) {
  return el("div", { class: "health-row" }, [
    el("span", { class: "health-label", text: label }),
    el("span", { class: `health-value${ok ? "" : " is-warn"}`, text: value }),
  ]);
}

function renderHealth(health) {
  const checks = health.checks || {};
  const database = checks.database || {};
  const worker = checks.worker || {};
  const ocr = checks.ocr || {};
  const migrations = checks.migrations || {};
  const storage = checks.storage || {};
  const migrationsOk =
    Boolean(migrations.current) &&
    Boolean(migrations.head) &&
    migrations.current === migrations.head;
  const storageOk = Boolean(storage.uploads_writable) && Boolean(storage.backups_writable);

  const rows = [
    healthRow("数据库", Boolean(database.ok), database.ok ? "正常" : "不可用"),
    healthRow(
      "Worker",
      Boolean(worker.ok),
      worker.ok
        ? `运行中 · 心跳 ${formatTime(worker.last_heartbeat_at)}`
        : "未运行或心跳超时",
    ),
    healthRow(
      "OCR",
      Boolean(ocr.ok),
      ocr.ok ? `可用${ocr.version ? ` · ${ocr.version}` : ""}` : ocr.message || "不可用",
    ),
    healthRow(
      "数据库迁移",
      migrationsOk,
      migrationsOk
        ? `已是最新（${migrations.head}）`
        : `未完成：当前 ${migrations.current || "未初始化"} / 目标 ${migrations.head || "—"}`,
    ),
    healthRow("存储", storageOk, storageOk ? "可写" : "不可写"),
  ];

  return el("section", { class: "overview-section" }, [
    sectionTitle(
      `系统状态（${health.status === "ok" ? "正常" : "降级"}）`,
      "// HEALTH",
    ),
    el("div", { class: "panel" }, [
      el("div", { class: "health-list" }, rows),
    ]),
  ]);
}

export async function renderDashboard(container) {
  container.append(el("p", { class: "loading", text: "正在读取总览…" }));

  const [dashboardResult, healthResult, statisticsResult] = await Promise.allSettled([
    apiGet("/dashboard"),
    apiGet("/system/health"),
    apiGet("/statistics/overview"),
  ]);
  container.replaceChildren();
  container.append(pageHeading());

  const dashboard = dashboardResult.status === "fulfilled" ? dashboardResult.value : null;
  const health = healthResult.status === "fulfilled" ? healthResult.value : null;
  const statistics = statisticsResult.status === "fulfilled" ? statisticsResult.value : null;

  if (!dashboard) {
    container.append(notice("无法读取总览数据", describeError(dashboardResult.reason)));
  }

  if (dashboard) {
    container.append(renderQueue(dashboard.counts || {}));
    container.append(renderTotals(dashboard.counts || {}));
    container.append(renderStudyStats(statistics));
    container.append(
      el("div", { class: "overview-section overview-split" }, [
        renderSessions(dashboard),
        renderTasks(dashboard),
      ]),
    );
  }

  if (health) {
    container.append(renderHealth(health));
  } else {
    container.append(notice("无法读取系统状态", describeError(healthResult.reason)));
  }

  container.append(
    notice(
      "待确认阅卷与未审核题目不会进入正式题库或正式成绩。",
      "正式统计只使用已确认的成绩。",
    ),
  );
}
