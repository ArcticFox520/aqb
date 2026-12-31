import { apiGet, apiPatch, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { questionTypeLabel } from "../question-ui.js";

const RECORD_STATUS = {
  active: ["待复习", "active"],
  paused: ["已暂停", "background"],
  mastered: ["已掌握", "ok"],
};

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// SPACED REVIEW" }),
    el("h1", { class: "page-title", text: "间隔复习" }),
    el("p", {
      class: "page-lede",
      text: "每次评分确认后按当前策略更新下一次到期；暂停和已掌握不会进入待复习队列。",
    }),
  ]);
}

export async function renderReview(container, _params, route) {
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let summary = null;
  let records = [];
  let history = [];

  route.registerCleanup(() => {
    active = false;
  });

  async function load() {
    loading = true;
    render();
    try {
      const [summaryData, recordData, historyData] = await Promise.all([
        apiGet("/review/summary"),
        apiGet("/review/records?page_size=100"),
        apiGet("/review/history?page_size=10"),
      ]);
      if (!active) return;
      summary = summaryData;
      records = recordData.items || [];
      history = historyData.items || [];
    } catch (error) {
      if (active) feedback = `读取复习失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  async function startDue() {
    if (busy) return;
    busy = true;
    try {
      const session = await apiPost("/review/start", {
        mode: "due",
        limit: 20,
        include_overdue: true,
      });
      navigate(`/practice/sessions/${session.id}`);
    } catch (error) {
      feedback = `开始复习失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function startSingle(record) {
    if (busy) return;
    busy = true;
    try {
      const session = await apiPost("/review/start", {
        mode: "manual",
        question_ids: [record.question_id],
        limit: 1,
      });
      navigate(`/practice/sessions/${session.id}`);
    } catch (error) {
      feedback = `开始复习失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function changeStatus(record, status) {
    try {
      await apiPatch(`/review/records/${record.id}`, { status });
      feedback = status === "paused" ? "已暂停该题复习。" : status === "mastered" ? "已标记为已掌握。" : "已恢复该题复习。";
      await load();
    } catch (error) {
      feedback = `更新复习状态失败：${describeError(error)}`;
      render();
    }
  }

  function statBlock(label, value) {
    return el("div", { class: "learning-stat" }, [
      el("span", { class: "small-print", text: label }),
      el("strong", { class: "learning-stat-value", text: String(value ?? 0) }),
    ]);
  }

  function renderSummary() {
    if (!summary) return null;
    const strategy = summary.strategy || {};
    return el("div", { class: "learning-summary" }, [
      el("div", { class: "learning-stat-grid" }, [
        statBlock("今日待复习", summary.due_today, "active"),
        statBlock("已逾期", summary.overdue, "warn"),
        statBlock("已暂停", summary.paused, "background"),
        statBlock("已掌握", summary.mastered, "ok"),
      ]),
      el("div", { class: "learning-strategy panel" }, [
        el("h3", { text: "当前策略" }),
        el("p", {
          class: "small-print",
          text: `策略 ${strategy.name || "—"} · 首次间隔 ${strategy.initial_interval_days ?? "—"} 天 · 初始难度 ${strategy.ease_default ?? "—"} · 最低难度 ${strategy.min_ease ?? "—"} · 掌握阈值 ${strategy.mastered_interval_days ?? "—"} 天 · 考试纳入复习：${strategy.include_exams ? "是" : "否"}`,
        }),
        el("p", {
          class: "small-print",
          text: summary.next_due_at
            ? `下一次到期时间：${formatTime(summary.next_due_at)}`
            : "当前没有未来到期的复习记录。",
        }),
      ]),
    ]);
  }

  function renderRecord(record) {
    const question = record.question || {};
    const status = RECORD_STATUS[record.status] || [record.status, "idle"];
    const actions = [];
    if (record.status !== "paused") {
      actions.push(
        el("button", {
          class: "button button-primary button-sm",
          type: "button",
          disabled: busy,
          on: { click: () => startSingle(record) },
          text: "开始这道题",
        }),
      );
    }
    if (record.status === "active") {
      actions.push(
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: { click: () => changeStatus(record, "paused") },
          text: "暂停",
        }),
      );
    } else {
      actions.push(
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: { click: () => changeStatus(record, "active") },
          text: "恢复",
        }),
      );
    }
    if (record.status !== "mastered") {
      actions.push(
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: { click: () => changeStatus(record, "mastered") },
          text: "标记已掌握",
        }),
      );
    }
    return el("article", { class: "learning-card panel" }, [
      el("div", { class: "learning-card-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(status[0], status[1]),
          statusChip(questionTypeLabel(question.type)),
          statusChip(`掌握度 ${record.mastery_level}/5`, "background"),
        ]),
        el("span", {
          class: "small-print",
          text: `到期 ${formatTime(record.due_at)}`,
        }),
      ]),
      el("h3", { class: "learning-card-title", text: question.stem || "（无题干）" }),
      el("p", {
        class: "small-print",
        text: `间隔 ${record.interval_days ?? 0} 天 · 难度系数 ${record.ease_factor ?? "—"} · 连续 ${record.repetitions ?? 0} 次 · 遗忘 ${record.lapses ?? 0} 次 · 上次质量分 ${record.last_quality ?? "—"}`,
      }),
      el("div", { class: "button-row" }, actions),
    ]);
  }

  function renderHistory() {
    if (!history.length) {
      return el("p", { class: "empty-panel", text: "还没有复习会话历史。" });
    }
    return el(
      "div",
      { class: "learning-history-list" },
      history.map((item) =>
        el("div", { class: "learning-history-row" }, [
          el("div", { class: "chip-row" }, [
            statusChip(item.status === "finished" ? "已结束" : item.status === "in_progress" ? "进行中" : item.status, item.status === "finished" ? "ok" : "background"),
            el("span", { class: "small-print", text: formatTime(item.started_at) }),
          ]),
          el("a", {
            class: "link-action",
            href: `/practice/sessions/${item.id}`,
            "data-link": "",
            text: `复习会话 · ${item.question_count} 题`,
          }),
        ]),
      ),
    );
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("复习提示", feedback));
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取复习计划…" }));
      return;
    }
    container.append(renderSummary());
    container.append(
      el("div", { class: "button-row learning-main-actions" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy,
          on: { click: startDue },
          text: "开始今日复习",
        }),
        el("span", {
          class: "small-print",
          text: "只取到期记录；没有到期题目时不会创建空会话。",
        }),
      ]),
    );
    if (!records.length) {
      container.append(
        el("p", {
          class: "empty-panel",
          text: "还没有可复习的题目。完成已确认的练习后，系统会按策略安排下一次到期。",
        }),
      );
    } else {
      container.append(
        el("div", { class: "learning-list" }, records.map(renderRecord)),
      );
    }
    container.append(
      el("section", { class: "panel learning-history" }, [
        el("div", { class: "panel-title" }, [
          el("h3", { text: "复习历史" }),
          el("span", { class: "eyebrow", text: "// RECENT SESSIONS" }),
        ]),
        renderHistory(),
      ]),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取复习计划…" }),
  );
  await load();
}
