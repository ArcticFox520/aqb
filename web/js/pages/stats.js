/* qbank pages: statistics */
(function () {
  "use strict";
  const { el, icon, badge, fmtDate, emptyState, loadingSkeleton, TYPE_LABELS } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  function pct(v) { return v === null || v === undefined ? "—" : Math.round(v * 100) + "%"; }

  function statCard(value, label, hint) {
    return el("div", { class: "stat-card" },
      el("div", { class: "stat-value" }, String(value)),
      el("div", { class: "stat-label" }, label),
      hint ? el("div", { class: "xs faint" }, hint) : null);
  }

  function bars(rows, maxValue) {
    const max = Math.max(1, maxValue || Math.max(0, ...rows.map((r) => r.value)));
    return el("div", { class: "stack-sm" }, rows.map((r) =>
      el("div", { class: "bar-row" },
        el("span", { class: "clamp-2" }, r.label),
        el("div", { class: "bar" }, el("span", { style: { width: Math.round((r.value / max) * 100) + "%" } })),
        el("span", { class: "muted small", style: { textAlign: "right" } }, String(r.value)))));
  }

  Pages.stats = async function (container) {
    let days = 30;
    window.QB.setHeader("学习统计", "正确率分母为有效答题提交次数（不含 AI 评分失败的请求）",
      el("div", { class: "row" },
        el("select", { class: "select", style: { width: "130px" }, onchange: (e) => { days = Number(e.target.value); load(); } },
          [7, 30, 90].map((d) => el("option", { value: String(d), selected: d === days }, `最近 ${d} 天`)))));
    const host = el("div");
    container.replaceChildren(host);

    async function load() {
      host.replaceChildren(loadingSkeleton(3));
      const data = await API.get(`/api/stats?days=${days}`);
      host.replaceChildren();
      const s = data.summary;
      const summary = el("div", { class: "grid cols-4" },
        statCard(s.submissions, "答题提交次数", "每次有效提交计 1 次"),
        statCard(s.distinct_questions, "不同题目数", "实际练习过的题目"),
        statCard(pct(s.accuracy), "正确率", s.submissions ? `答对 ${s.correct} 次` : "暂无有效提交"),
        statCard(s.wrong_normal, "普通活跃错题", `已掌握 ${s.mastered_normal} 道`),
        statCard(s.wrong_derived, "衍生活跃错题", `掌握 ${s.mastered_derived_groups} 组原题`),
        statCard(s.threshold, "移出错题本阈值 N", "原题连续答对次数"),
        statCard(s.threshold * 2, "衍生题掌握阈值 2N", "关联衍生题累计答对"),
        statCard(data.exams.count, "模拟考试次数", data.exams.count ? `平均 ${Math.round(data.exams.avg_score)} 分` : "暂无考试"));
      host.appendChild(summary);

      const typeRows = (data.by_type || []).map((t) => ({ label: TYPE_LABELS[t.type] || t.type, value: t.wrong }));
      host.appendChild(el("div", { class: "grid cols-2", style: { marginTop: "16px" } },
        el("section", { class: "card stack" },
          el("h2", null, "按题型统计错题"),
          typeRows.length ? bars(typeRows) : el("p", { class: "muted small" }, "暂无错题数据")),
        el("section", { class: "card stack" },
          el("h2", null, "按知识点统计错题"),
          (data.by_knowledge || []).length
            ? bars(data.by_knowledge.map((k) => ({ label: k.name, value: k.wrong })))
            : el("p", { class: "muted small" }, "为题目添加知识点后可查看分布"))));

      const daily = data.daily || [];
      const maxSub = Math.max(1, ...daily.map((d) => d.submissions));
      host.appendChild(el("section", { class: "card stack", style: { marginTop: "16px" } },
        el("h2", null, "每日刷题量"),
        daily.length
          ? el("div", { class: "chart" }, daily.map((d) => el("div", { class: "chart-col" },
              el("div", { class: "chart-bar", title: `${d.date}：${d.submissions} 次，正确率 ${pct(d.accuracy)}`,
                style: { height: Math.max(3, Math.round((d.submissions / maxSub) * 120)) + "px" } }),
              el("div", { class: "chart-label" }, d.date.slice(5)))))
          : el("p", { class: "muted small" }, "所选时间内暂无答题记录")));

      host.appendChild(el("div", { class: "grid cols-2", style: { marginTop: "16px" } },
        el("section", { class: "card stack" },
          el("h2", null, "按题库统计"),
          (data.by_bank || []).length
            ? el("div", { class: "table-wrap" }, el("table", { class: "table" },
                el("thead", null, el("tr", null, ["题库", "提交", "正确", "活跃错题"].map((h) => el("th", null, h)))),
                el("tbody", null, data.by_bank.map((b) => el("tr", null,
                  el("td", null, b.name), el("td", null, String(b.submissions)),
                  el("td", null, String(b.correct)), el("td", null, String(b.wrong)))))))
            : el("p", { class: "muted small" }, "暂无数据")),
        el("section", { class: "card stack" },
          el("h2", null, "AI 衍生题统计"),
          el("div", { class: "row" },
            badge(`提交 ${data.derived.submissions}`, "badge-info"),
            badge(`正确率 ${pct(data.derived.accuracy)}`, "badge-success")),
          (data.derived.origin_banks || []).length
            ? el("div", { class: "stack-sm" }, data.derived.origin_banks.map((b) =>
                el("div", { class: "row between small" },
                  el("span", null, "原题所属题库：" + b.name),
                  el("span", { class: "muted" }, `${b.correct}/${b.submissions} 正确`))))
            : el("p", { class: "muted small" }, "暂无衍生题练习记录"))));

      host.appendChild(el("section", { class: "card stack", style: { marginTop: "16px" } },
        el("h2", null, "原题与衍生题掌握关联"),
        (data.origins || []).length
          ? el("div", { class: "table-wrap" }, el("table", { class: "table" },
              el("thead", null, el("tr", null, ["原题", "衍生题累计答对", "累计答错", "折算后原题错误", "状态"].map((h) => el("th", null, h)))),
              el("tbody", null, data.origins.map((o) => el("tr", null,
                el("td", null, el("div", { class: "clamp-3" }, o.stem)),
                el("td", null, `${o.correct_total} / ${o.threshold}`),
                el("td", null, String(o.wrong_total)),
                el("td", null, String(Math.floor(o.wrong_total / 2))),
                el("td", null, o.mastered ? badge("衍生题组已掌握", "badge-success") : badge("学习中", "badge-warning")))))))
          : el("p", { class: "muted small" }, "暂无衍生题掌握数据")));
    }

    await load();
  };
})();
