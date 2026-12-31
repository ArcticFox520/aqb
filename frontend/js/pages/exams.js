import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { DIFFICULTIES, QUESTION_TYPES, questionTypeLabel } from "../question-ui.js";

const PAPER_STATUS = {
  draft: ["草稿", "idle"],
  published: ["已发布", "active"],
  archived: ["已归档", "background"],
};

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// MOCK EXAMS" }),
    el("h1", { class: "page-title", text: "模拟考试" }),
    el("p", {
      class: "page-lede",
      text: "手动选题或按分组随机组卷；考试提交后仍需逐题确认评分，只有全部确认才显示正式成绩。",
    }),
  ]);
}

function multiSelect(options, values, onChange) {
  const node = el("select", { class: "input", multiple: true });
  for (const [value, label] of options) {
    const option = el("option", { value, text: label });
    option.selected = values.includes(value);
    node.append(option);
  }
  node.addEventListener("change", () =>
    onChange(Array.from(node.selectedOptions).map((item) => item.value)),
  );
  return node;
}

export async function renderExams(container, _params, route) {
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let papers = [];
  let banks = [];
  let points = [];
  let questions = [];
  let showCreate = false;
  let mode = "manual";
  let title = "";
  let description = "";
  let duration = 60;
  let publish = true;
  let manualScore = 5;
  let selectedQuestions = new Set();
  let groups = [];
  const pageSize = 100;

  route.registerCleanup(() => {
    active = false;
  });

  async function load() {
    loading = true;
    render();
    try {
      const [paperData, bankData, pointData, questionData] = await Promise.all([
        apiGet(`/exams?page_size=${pageSize}`),
        apiGet("/banks"),
        apiGet("/knowledge-points?page_size=200"),
        apiGet("/questions?review_status=approved&status=active&page_size=200"),
      ]);
      if (!active) return;
      papers = paperData.items || [];
      banks = bankData.items || [];
      points = pointData.items || [];
      questions = questionData.items || [];
    } catch (error) {
      if (active) feedback = `读取考试失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  function totalScore() {
    if (mode === "manual") {
      return selectedQuestions.size * Number(manualScore || 0);
    }
    return groups.reduce(
      (total, group) => total + Number(group.count || 0) * Number(group.score_each || 0),
      0,
    );
  }

  function updateTotal() {
    const node = container.querySelector("#exam-total-preview");
    if (node) node.textContent = `当前总分：${totalScore()}`;
    const button = container.querySelector("#exam-create-button");
    if (button) {
      button.disabled = busy || !title.trim() || totalScore() <= 0;
    }
  }

  function addGroup() {
    groups.push({
      count: 1,
      score_each: 5,
      bank_ids: [],
      category_ids: [],
      knowledge_point_ids: [],
      types: [],
      difficulties: [],
    });
    render();
  }

  function renderGroup(group, index) {
    const bankOptions = banks.map((item) => [item.id, item.name]);
    const pointOptions = points.map((item) => [item.id, item.name]);
    return el("div", { class: "exam-group" }, [
      el("div", { class: "exam-group-head" }, [
        el("strong", { text: `分组 ${index + 1}` }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: {
            click: () => {
              groups.splice(index, 1);
              render();
            },
          },
          text: "移除分组",
        }),
      ]),
      el("div", { class: "learning-filters exam-group-grid" }, [
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "题目数" }),
          (() => {
            const node = el("input", { class: "input", type: "number", min: "1", value: String(group.count) });
            node.addEventListener("input", () => {
              group.count = Number(node.value || 0);
              updateTotal();
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "每题分值" }),
          (() => {
            const node = el("input", { class: "input", type: "number", min: "0.1", step: "0.1", value: String(group.score_each) });
            node.addEventListener("input", () => {
              group.score_each = Number(node.value || 0);
              updateTotal();
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "题库" }),
          multiSelect(bankOptions, group.bank_ids, (values) => {
            group.bank_ids = values;
          }),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "题型" }),
          multiSelect(QUESTION_TYPES, group.types, (values) => {
            group.types = values;
          }),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "知识点" }),
          multiSelect(pointOptions, group.knowledge_point_ids, (values) => {
            group.knowledge_point_ids = values;
          }),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "难度" }),
          multiSelect(DIFFICULTIES, group.difficulties, (values) => {
            group.difficulties = values;
          }),
        ]),
      ]),
    ]);
  }

  function renderCreateForm() {
    return el("form", {
      class: "panel exam-create-form",
      on: {
        submit: async (event) => {
          event.preventDefault();
          if (busy) return;
          busy = true;
          try {
            const body = {
              title,
              description,
              publish,
              duration_minutes: Number(duration || 60),
              total_score: totalScore(),
              bank_ids: [],
            };
            if (mode === "manual") {
              body.questions = Array.from(selectedQuestions).map((questionId) => ({
                question_id: questionId,
                score: Number(manualScore || 0),
              }));
            } else {
              body.groups = groups;
            }
            const paper = await apiPost("/exams", body);
            navigate(`/exams/${paper.id}`);
          } catch (error) {
            const groups = error?.data?.groups;
            const detail = Array.isArray(groups) && groups.length
              ? `；${groups
                  .map(
                    (group) =>
                      `分组 ${String((group.group_index ?? 0) + 1)} 需要 ${group.requested} 题，可用 ${group.available} 题`,
                  )
                  .join("；")}`
              : "";
            feedback = `创建试卷失败：${describeError(error)}${detail}`;
            busy = false;
            render();
          }
        },
      },
    }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "新建试卷" }),
        el("span", { class: "eyebrow", text: "// NEW PAPER" }),
      ]),
      el("div", { class: "learning-filters" }, [
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "试卷名称" }),
          (() => {
            const node = el("input", { class: "input", required: true });
            node.value = title;
            node.addEventListener("input", () => {
              title = node.value;
              updateTotal();
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "说明" }),
          (() => {
            const node = el("input", { class: "input" });
            node.value = description;
            node.addEventListener("input", () => {
              description = node.value;
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "时长（分钟）" }),
          (() => {
            const node = el("input", { class: "input", type: "number", min: "1", max: "1440" });
            node.value = String(duration);
            node.addEventListener("input", () => {
              duration = Number(node.value || 60);
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "发布状态" }),
          (() => {
            const node = el("select", { class: "input" });
            node.append(el("option", { value: "true", text: "发布" }));
            node.append(el("option", { value: "false", text: "草稿" }));
            node.value = publish ? "true" : "false";
            node.addEventListener("change", () => {
              publish = node.value === "true";
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "组卷方式" }),
          (() => {
            const node = el("select", { class: "input" });
            node.append(el("option", { value: "manual", text: "手动选题" }));
            node.append(el("option", { value: "random", text: "随机分组" }));
            node.value = mode;
            node.addEventListener("change", () => {
              mode = node.value;
              render();
            });
            return node;
          })(),
        ]),
      ]),
      mode === "manual"
        ? el("div", { class: "exam-manual" }, [
            el("div", { class: "learning-filters" }, [
              el("label", { class: "learning-filter" }, [
                el("span", { class: "small-print", text: "每题分值" }),
                (() => {
                  const node = el("input", { class: "input", type: "number", min: "0.1", step: "0.1" });
                  node.value = String(manualScore);
                  node.addEventListener("input", () => {
                    manualScore = Number(node.value || 0);
                    updateTotal();
                  });
                  return node;
                })(),
              ]),
              el("div", { class: "learning-filter" }, [
                el("span", { class: "small-print", text: "当前总分" }),
                el("strong", { id: "exam-total-preview", text: `当前总分：${totalScore()}` }),
              ]),
            ]),
            questions.length
              ? el(
                  "div",
                  { class: "exam-question-picker" },
                  questions.map((question) => {
                    const checkbox = el("input", { type: "checkbox" });
                    checkbox.checked = selectedQuestions.has(question.id);
                    checkbox.addEventListener("change", () => {
                      if (checkbox.checked) selectedQuestions.add(question.id);
                      else selectedQuestions.delete(question.id);
                      updateTotal();
                    });
                    return el("label", { class: "exam-pick-row" }, [
                      checkbox,
                      el("span", { text: `${questionTypeLabel(question.type)} · ${question.stem}` }),
                    ]);
                  }),
                )
              : el("p", { class: "empty-panel", text: "当前没有已审核且有效的题目，无法手动组卷。" }),
          ])
        : el("div", { class: "exam-random" }, [
            el("div", { class: "button-row" }, [
              el("button", {
                class: "button button-ghost button-sm",
                type: "button",
                on: { click: addGroup },
                text: "添加分组",
              }),
              el("strong", { id: "exam-total-preview", text: `当前总分：${totalScore()}` }),
            ]),
            groups.length
              ? groups.map(renderGroup)
              : el("p", { class: "empty-panel", text: "还没有分组。每个分组会随机抽取指定数量的题目。" }),
          ]),
      el("div", { class: "button-row" }, [
        el("button", {
          id: "exam-create-button",
          class: "button button-primary",
          type: "submit",
          disabled: busy || !title.trim() || totalScore() <= 0,
          text: "创建试卷",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: {
            click: () => {
              showCreate = false;
              render();
            },
          },
          text: "取消",
        }),
      ]),
    ]);
  }

  function renderPaper(paper) {
    const status = PAPER_STATUS[paper.status] || [paper.status, "idle"];
    const latest = paper.latest_record;
    return el("article", { class: "learning-card panel" }, [
      el("div", { class: "learning-card-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(status[0], status[1]),
          statusChip(paper.assembly_mode === "random" ? "随机组卷" : "手动组卷", "background"),
          statusChip(`${paper.question_count} 题`, "background"),
        ]),
        el("span", { class: "small-print", text: `${paper.duration_minutes} 分钟 / ${paper.total_score} 分` }),
      ]),
      el("h3", { class: "learning-card-title" }, [
        el("a", { class: "link-action", href: `/exams/${paper.id}`, "data-link": "" }, [paper.title]),
      ]),
      el("p", {
        class: "small-print",
        text: latest
          ? `最近尝试：${latest.status}${latest.confirmed_score !== null ? ` / ${latest.confirmed_score} 分` : ""}`
          : "还没有考试记录。",
      }),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("模拟考试提示", feedback));
    container.append(
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          on: {
            click: () => {
              showCreate = true;
              render();
            },
          },
          text: "新建试卷",
        }),
      ]),
    );
    if (showCreate) container.append(renderCreateForm());
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取试卷…" }));
      return;
    }
    if (!papers.length) {
      container.append(
        el("p", {
          class: "empty-panel",
          text: "还没有试卷。点击新建试卷，选择题目或按条件随机组卷。",
        }),
      );
      return;
    }
    container.append(
      el("p", { class: "small-print", text: `共 ${papers.length} 套试卷。` }),
      el("div", { class: "learning-list" }, papers.map(renderPaper)),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取试卷…" }),
  );
  await load();
}
