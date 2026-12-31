import { apiGet, apiPatch, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { QUESTION_TYPES, questionTypeLabel } from "../question-ui.js";

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function select(options, value, onChange) {
  const node = el("select", { class: "input" });
  for (const [optionValue, optionLabel] of options) {
    node.append(el("option", { value: optionValue, text: optionLabel }));
  }
  node.value = value;
  node.addEventListener("change", () => onChange(node.value));
  return node;
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// WRONG QUESTIONS" }),
    el("h1", { class: "page-title", text: "错题本" }),
    el("p", {
      class: "page-lede",
      text: "错题只在评分确认后收集；待确认、判分失败和草稿不会计入。",
    }),
  ]);
}

export async function renderWrong(container, _params, route) {
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let items = [];
  let total = 0;
  let page = 1;
  const pageSize = 20;
  let points = [];
  let history = null;
  let historyFor = null;
  const filters = {
    type: "",
    knowledge_point_id: "",
    mastered: "false",
    sort: "last_wrong_at",
  };

  route.registerCleanup(() => {
    active = false;
  });

  function queryString() {
    const params = new URLSearchParams({
      page: String(page),
      page_size: String(pageSize),
      mastered: filters.mastered,
      sort: filters.sort,
    });
    if (filters.type) params.set("type", filters.type);
    if (filters.knowledge_point_id) {
      params.set("knowledge_point_id", filters.knowledge_point_id);
    }
    return params.toString();
  }

  async function load() {
    loading = true;
    render();
    try {
      const data = await apiGet(`/wrong-questions?${queryString()}`);
      if (!active) return;
      items = data.items || [];
      total = data.total || 0;
    } catch (error) {
      if (active) feedback = `读取错题失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  async function loadPoints() {
    try {
      const data = await apiGet("/knowledge-points?page_size=200");
      if (active) points = data.items || [];
    } catch (error) {
      if (active) feedback = `读取知识点失败：${describeError(error)}`;
    }
  }

  async function startPractice(item) {
    if (busy) return;
    busy = true;
    try {
      const session = await apiPost("/practice/start", {
        mode: "custom",
        bank_id: item.question.bank_id,
        question_ids: [item.question_id],
        title: "错题练习",
      });
      navigate(`/practice/sessions/${session.id}`);
    } catch (error) {
      feedback = `开始练习失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function startReview(item) {
    if (busy) return;
    busy = true;
    try {
      const session = await apiPost("/review/start", {
        mode: "manual",
        question_ids: [item.question_id],
        limit: 1,
      });
      navigate(`/practice/sessions/${session.id}`);
    } catch (error) {
      feedback = `开始复习失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function toggleMastered(item) {
    try {
      await apiPatch(`/wrong-questions/${item.id}`, {
        mastered: !item.mastered,
      });
      feedback = item.mastered ? "已取消掌握标记。" : "已标记为已掌握。";
      await load();
    } catch (error) {
      feedback = `更新失败：${describeError(error)}`;
      render();
    }
  }

  async function editNote(item) {
    const value = window.prompt("填写错题备注", item.user_note || "");
    if (value === null) return;
    try {
      await apiPatch(`/wrong-questions/${item.id}`, { user_note: value });
      feedback = "备注已保存。";
      await load();
    } catch (error) {
      feedback = `保存备注失败：${describeError(error)}`;
      render();
    }
  }

  async function openHistory(item) {
    historyFor = item.id;
    try {
      history = await apiGet(`/wrong-questions/${item.id}/history`);
    } catch (error) {
      history = null;
      feedback = `读取历史失败：${describeError(error)}`;
    }
    render();
  }

  function renderHistory() {
    if (!history || historyFor !== history.wrong_question?.id) return null;
    const rows = history.items || [];
    return el("section", { class: "panel learning-history" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "该题历史作答" }),
        el("span", { class: "eyebrow", text: `// ${rows.length} ATTEMPTS` }),
      ]),
      rows.length
        ? el(
            "div",
            { class: "learning-history-list" },
            rows.map((entry) =>
              el("div", { class: "learning-history-row" }, [
                el("div", { class: "chip-row" }, [
                  statusChip(`第 ${entry.attempt_no} 次`, "background"),
                  entry.current_grading
                    ? statusChip(
                        entry.current_grading.status === "confirmed"
                          ? "已确认"
                          : entry.current_grading.status === "pending_confirmation"
                            ? "待确认"
                            : entry.current_grading.status,
                        entry.current_grading.status === "confirmed" ? "ok" : "warn",
                      )
                    : statusChip("无评分", "idle"),
                ]),
                el("span", {
                  class: "small-print",
                  text: `${entry.session_type || "session"} · ${formatTime(entry.submitted_at)}`,
                }),
                el("div", {
                  class: "learning-history-answer",
                  text: entry.answer_text || "（无文本答案）",
                }),
              ]),
            ),
          )
        : el("p", { class: "empty-panel", text: "这道题还没有历史作答记录。" }),
    ]);
  }

  function renderFilters() {
    return el("div", { class: "learning-filters" }, [
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "题型" }),
        select([["", "全部题型"], ...QUESTION_TYPES], filters.type, (value) => {
          filters.type = value;
          page = 1;
          void load();
        }),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "知识点" }),
        select(
          [["", "全部知识点"], ...points.map((item) => [item.id, item.name])],
          filters.knowledge_point_id,
          (value) => {
            filters.knowledge_point_id = value;
            page = 1;
            void load();
          },
        ),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "掌握状态" }),
        select(
          [
            ["false", "未掌握"],
            ["true", "已掌握"],
          ],
          filters.mastered,
          (value) => {
            filters.mastered = value;
            page = 1;
            void load();
          },
        ),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "排序" }),
        select(
          [
            ["last_wrong_at", "最近出错"],
            ["wrong_count", "错误次数"],
            ["first_wrong_at", "首次出错"],
          ],
          filters.sort,
          (value) => {
            filters.sort = value;
            page = 1;
            void load();
          },
        ),
      ]),
    ]);
  }

  function renderCard(item) {
    const question = item.question || {};
    const actions = el("div", { class: "button-row" }, [
      el("button", {
        class: "button button-primary button-sm",
        type: "button",
        disabled: busy,
        on: { click: () => startPractice(item) },
        text: "重新练习",
      }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: busy,
        on: { click: () => startReview(item) },
        text: "开始复习",
      }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        on: { click: () => openHistory(item) },
        text: "历史",
      }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        on: { click: () => editNote(item) },
        text: "备注",
      }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: busy,
        on: { click: () => toggleMastered(item) },
        text: item.mastered ? "取消掌握" : "标记已掌握",
      }),
    ]);
    return el("article", { class: "learning-card panel" }, [
      el("div", { class: "learning-card-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(questionTypeLabel(question.type)),
          statusChip(`错误 ${item.wrong_count} 次`, "warn"),
          item.mastered ? statusChip("已掌握", "ok") : statusChip("未掌握", "idle"),
          ...(item.knowledge_points || []).map((point) =>
            statusChip(point.name, "background"),
          ),
        ]),
        el("span", {
          class: "small-print",
          text: `最近出错 ${formatTime(item.last_wrong_at)}`,
        }),
      ]),
      el("h3", { class: "learning-card-title", text: question.stem || "（无题干）" }),
      el("p", {
        class: "small-print",
        text: `错误原因：${item.wrong_reason || "—"} / 备注：${item.user_note || "—"}`,
      }),
      actions,
      historyFor === item.id ? renderHistory() : null,
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("错题本提示", feedback));
    container.append(renderFilters());
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取错题…" }));
      return;
    }
    if (!items.length) {
      container.append(
        el("p", {
          class: "empty-panel",
          text: "没有符合条件的错题。确认评分后答错的题才会自动进入这里。",
        }),
      );
      return;
    }
    container.append(
      el("p", {
        class: "small-print",
        text: `共 ${total} 条错题；可筛选知识点和题型，或直接重新练习/开始复习。`,
      }),
      el("div", { class: "learning-list" }, items.map(renderCard)),
    );
    if (total > pageSize) {
      container.append(
        el("div", { class: "button-row learning-pagination" }, [
          el("button", {
            class: "button button-ghost button-sm",
            type: "button",
            disabled: page <= 1,
            on: {
              click: () => {
                page -= 1;
                void load();
              },
            },
            text: "上一页",
          }),
          el("span", { class: "small-print", text: `第 ${page} 页` }),
          el("button", {
            class: "button button-ghost button-sm",
            type: "button",
            disabled: page * pageSize >= total,
            on: {
              click: () => {
                page += 1;
                void load();
              },
            },
            text: "下一页",
          }),
        ]),
      );
    }
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取错题…" }),
  );
  await loadPoints();
  await load();
}
