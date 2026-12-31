import { apiGet } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, statusChip } from "../document-ui.js";
import { renderBarChart, renderLineChart } from "../charts.js";
import { questionTypeLabel } from "../question-ui.js";

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// STATISTICS" }),
    el("h1", { class: "page-title", text: "学习统计" }),
    el("p", {
      class: "page-lede",
      text: "仅统计已确认成绩；待确认、已驳回和非当前评分不会进入任何统计字段。",
    }),
  ]);
}

function percent(value) {
  if (value === null || value === undefined) return "—";
  return `${Math.round(Number(value) * 1000) / 10}%`;
}

function number(value) {
  if (value === null || value === undefined) return "—";
  return String(Number(value));
}

function stat(label, value) {
  return el("div", { class: "learning-stat" }, [
    el("span", { class: "small-print", text: label }),
    el("strong", { class: "learning-stat-value", text: value }),
  ]);
}

function table(headers, rows) {
  if (!rows.length) {
    return el("p", { class: "empty-panel", text: "当前没有已确认数据。" });
  }
  return el("div", { class: "statistics-table-wrap" }, [
    el("table", { class: "statistics-table" }, [
      el("thead", {}, [
        el("tr", {}, headers.map((header) => el("th", { text: header }))),
      ]),
      el("tbody", {}, rows.map((row) => el("tr", {}, row.map((cell) => el("td", { text: cell }))))),
    ]),
  ]);
}

export async function renderStatistics(container, _params, route) {
  let active = true;
  let loading = true;
  let feedback = "";
  let overview = null;
  let trends = null;
  let knowledge = null;
  let wrong = null;
  let banks = [];
  let from = "";
  let to = "";
  let bankId = "";
  let granularity = "day";

  route.registerCleanup(() => {
    active = false;
  });

  function queryString() {
    const params = new URLSearchParams();
    if (from) params.set("from", from);
    if (to) params.set("to", to);
    if (bankId) params.set("bank_id", bankId);
    return params.toString();
  }

  async function load() {
    loading = true;
    render();
    try {
      const suffix = queryString();
      const trendQuery = `${suffix ? `${suffix}&` : ""}granularity=${granularity}`;
      const [overviewData, trendData, knowledgeData, wrongData, bankData] =
        await Promise.all([
          apiGet(`/statistics/overview${suffix ? `?${suffix}` : ""}`),
          apiGet(`/statistics/trends?${trendQuery}`),
          apiGet(`/statistics/knowledge-points${suffix ? `?${suffix}` : ""}`),
          apiGet(`/statistics/wrong-questions${suffix ? `?${suffix}` : ""}`),
          apiGet("/banks"),
        ]);
      if (!active) return;
      overview = overviewData;
      trends = trendData;
      knowledge = knowledgeData;
      wrong = wrongData;
      banks = bankData.items || [];
    } catch (error) {
      if (active) feedback = `读取统计失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  function renderFilters() {
    return el("div", { class: "learning-filters" }, [
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "开始日期" }),
        (() => {
          const node = el("input", { class: "input", type: "date" });
          node.value = from;
          node.addEventListener("change", () => {
            from = node.value;
            void load();
          });
          return node;
        })(),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "结束日期" }),
        (() => {
          const node = el("input", { class: "input", type: "date" });
          node.value = to;
          node.addEventListener("change", () => {
            to = node.value;
            void load();
          });
          return node;
        })(),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "题库" }),
        (() => {
          const node = el("select", { class: "input" });
          node.append(el("option", { value: "", text: "全部题库" }));
          for (const bank of banks) {
            node.append(el("option", { value: bank.id, text: bank.name }));
          }
          node.value = bankId;
          node.addEventListener("change", () => {
            bankId = node.value;
            void load();
          });
          return node;
        })(),
      ]),
      el("label", { class: "learning-filter" }, [
        el("span", { class: "small-print", text: "趋势粒度" }),
        (() => {
          const node = el("select", { class: "input" });
          node.append(el("option", { value: "day", text: "按日" }));
          node.append(el("option", { value: "week", text: "按周" }));
          node.value = granularity;
          node.addEventListener("change", () => {
            granularity = node.value;
            void load();
          });
          return node;
        })(),
      ]),
    ]);
  }

  function renderOverview() {
    const byType = overview.by_type || [];
    return el("section", { class: "statistics-section" }, [
      el("div", { class: "section-title" }, [
        el("h2", { text: "总览" }),
        el("span", { class: "eyebrow", text: "// CONFIRMED ONLY" }),
      ]),
      el("p", { class: "small-print", text: "仅统计已确认成绩；待确认阅卷数量不在此处展示。" }),
      el("div", { class: "learning-stat-grid" }, [
        stat("已确认练习次数", number(overview.total_practice_sessions)),
        stat("已确认作答题数", number(overview.total_confirmed_answers)),
        stat("正确率", percent(overview.accuracy)),
        stat("得分率", percent(overview.score_rate)),
        stat("已确认得分", `${number(overview.confirmed_score_sum)} / ${number(overview.max_score_sum)}`),
        stat("错题 / 已掌握", `${number(overview.wrong_active_count)} / ${number(overview.mastered_count)}`),
        stat("已确认考试", number(overview.confirmed_exam_count)),
        stat("考试得分率", percent(overview.exam_score_rate)),
        stat("待复习", number(overview.due_review_count)),
      ]),
      table(
        ["题型", "答题数", "正确数", "正确率", "得分率"],
        byType.map((item) => [
          questionTypeLabel(item.type),
          number(item.answer_count),
          number(item.correct_count),
          percent(item.accuracy),
          percent(item.score_rate),
        ]),
      ),
    ]);
  }

  function renderCharts() {
    const daily = trends.daily || [];
    const dailyChart = el("div", { class: "statistics-chart", id: "statistics-trend-chart" });
    renderLineChart(dailyChart, {
      labels: daily.map((item) => item.date),
      values: daily.map((item) => item.answer_count),
      format: (value) => `${value} 题`,
      ariaLabel: "每日已确认答题量趋势",
    });
    const typeChart = el("div", { class: "statistics-chart", id: "statistics-type-chart" });
    renderBarChart(typeChart, {
      labels: (overview.by_type || []).map((item) => questionTypeLabel(item.type)),
      values: (overview.by_type || []).map((item) => item.accuracy),
      format: (value) => `${Math.round(value * 1000) / 10}%`,
      ariaLabel: "各题型已确认正确率",
    });
    const knowledgeItems = knowledge.items || [];
    const knowledgeChart = el("div", { class: "statistics-chart", id: "statistics-knowledge-chart" });
    renderBarChart(knowledgeChart, {
      labels: knowledgeItems.map((item) => item.name),
      values: knowledgeItems.map((item) => item.mastery_level ?? 0),
      format: (value) => `${value}/5`,
      ariaLabel: "知识点掌握度",
    });
    const wrongChart = el("div", { class: "statistics-chart", id: "statistics-wrong-chart" });
    renderBarChart(wrongChart, {
      labels: (wrong.by_type || []).map((item) => questionTypeLabel(item.type)),
      values: (wrong.by_type || []).map((item) => item.count),
      format: (value) => `${value} 题`,
      ariaLabel: "错题按题型分布",
    });
    const examItems = trends.exam_scores || [];
    const examChart = el("div", { class: "statistics-chart", id: "statistics-exam-chart" });
    renderLineChart(examChart, {
      labels: examItems.map((item) => item.date),
      values: examItems.map((item) => item.score_rate),
      format: (value) => `${Math.round(value * 1000) / 10}%`,
      ariaLabel: "已确认考试得分率趋势",
    });
    return el("section", { class: "statistics-section" }, [
      el("div", { class: "section-title" }, [
        el("h2", { text: "学习趋势" }),
        el("span", { class: "eyebrow", text: "// TRENDS" }),
      ]),
      el("div", { class: "statistics-grid" }, [
        el("article", { class: "panel statistics-card" }, [el("h3", { text: "每日答题量趋势" }), dailyChart]),
        el("article", { class: "panel statistics-card" }, [el("h3", { text: "各题型正确率" }), typeChart]),
        el("article", { class: "panel statistics-card" }, [el("h3", { text: "知识点掌握度" }), knowledgeChart]),
        el("article", { class: "panel statistics-card" }, [el("h3", { text: "错题分布" }), wrongChart]),
        el("article", { class: "panel statistics-card" }, [el("h3", { text: "考试得分趋势" }), examChart]),
      ]),
    ]);
  }

  function renderKnowledgeTable() {
    const items = knowledge.items || [];
    return el("section", { class: "statistics-section" }, [
      el("div", { class: "section-title" }, [
        el("h2", { text: "知识点掌握" }),
        el("span", { class: "eyebrow", text: "// KNOWLEDGE POINTS" }),
      ]),
      table(
        ["知识点", "答题数", "正确率", "得分率", "掌握度", "错题数"],
        items.map((item) => [
          item.name,
          number(item.answer_count),
          percent(item.accuracy),
          percent(item.score_rate),
          item.mastery_level === null || item.mastery_level === undefined
            ? "—"
            : `${item.mastery_level}/5`,
          number(item.wrong_count),
        ]),
      ),
    ]);
  }

  function renderWrong() {
    return el("section", { class: "statistics-section" }, [
      el("div", { class: "section-title" }, [
        el("h2", { text: "错题分布" }),
        el("span", { class: "eyebrow", text: "// WRONG QUESTIONS" }),
      ]),
      el("div", { class: "learning-stat-grid" }, [
        stat("未掌握错题", number(wrong.total_active)),
        stat("已掌握错题", number(wrong.mastered_count)),
      ]),
      table(
        ["知识点", "错题数"],
        (wrong.by_knowledge_point || []).map((item) => [item.name || item.knowledge_point_id, number(item.count)]),
      ),
      (wrong.top_questions || []).length
        ? el("div", { class: "statistics-top-wrong" }, [
            el("h3", { text: "错误次数最多" }),
            ...wrong.top_questions.map((item) =>
              el("p", { class: "small-print", text: `${item.stem} · 错误 ${item.wrong_count} 次` }),
            ),
          ])
        : null,
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("统计提示", feedback));
    container.append(renderFilters());
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取统计…" }));
      return;
    }
    if (!overview) return;
    const confirmed = overview.total_confirmed_answers + overview.confirmed_exam_count;
    if (confirmed === 0) {
      container.append(
        el("p", {
          class: "empty-panel",
          text: "当前筛选范围内没有已确认成绩。仅统计已确认成绩；请先完成并确认评分后再查看图表。",
        }),
      );
      return;
    }
    container.append(renderOverview(), renderCharts(), renderKnowledgeTable(), renderWrong());
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取统计…" }),
  );
  await load();
}
