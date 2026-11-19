/* qbank pages: personal settings */
(function () {
  "use strict";
  const { el, icon, toast, badge } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  Pages.settings = async function (container) {
    const me = await API.loadMe();
    const settings = me.settings;
    window.QB.setHeader("个人设置", "错题阈值、AI 衍生开关、主题与密码",
      el("a", { class: "btn btn-sm btn-ghost", href: "#/ai/config" }, icon("key"), "AI 配置"));

    const threshold = el("input", { class: "input", type: "number", min: 1, max: 10, value: settings.wrong_threshold });
    const derived = el("input", { type: "checkbox", checked: settings.derived_enabled });
    const theme = el("select", { class: "select" },
      [["system", "跟随系统"], ["light", "亮色"], ["dark", "暗色"]].map(([v, label]) =>
        el("option", { value: v, selected: settings.theme === v }, label)));
    const saveHint = el("span", { class: "help" });

    const saveSettings = async () => {
      try {
        await API.patch("/api/me/settings", {
          wrong_threshold: Number(threshold.value),
          derived_enabled: derived.checked,
          theme: theme.value,
        });
        await API.loadMe();
        window.QB.applyTheme(theme.value);
        saveHint.textContent = "已保存";
        toast("设置已保存", "success");
      } catch (e) {
        saveHint.textContent = "";
        toast(e.message, "error");
      }
    };

    const oldPw = el("input", { class: "input", type: "password", autocomplete: "current-password" });
    const newPw = el("input", { class: "input", type: "password", autocomplete: "new-password" });
    const newPw2 = el("input", { class: "input", type: "password", autocomplete: "new-password" });
    const pwErr = el("div", { class: "error-text" });
    const changePw = el("button", { class: "btn btn-primary" }, "修改密码");
    changePw.addEventListener("click", async () => {
      pwErr.textContent = "";
      if (newPw.value.length < 8) { pwErr.textContent = "新密码至少 8 个字符"; return; }
      if (newPw.value !== newPw2.value) { pwErr.textContent = "两次输入的新密码不一致"; return; }
      changePw.disabled = true;
      try {
        await API.post("/api/auth/password", { old_password: oldPw.value, new_password: newPw.value });
        toast("密码已修改，其他设备已退出登录", "success");
        oldPw.value = newPw.value = newPw2.value = "";
      } catch (e) {
        pwErr.textContent = e.message;
      } finally {
        changePw.disabled = false;
      }
    });

    let appeals = [];
    try {
      appeals = (await API.get("/api/appeals?status=all"))["items"] || [];
    } catch (e) {
      appeals = [];
    }
    const appealCard = el("section", { class: "card stack" },
      el("h2", null, "我的申诉"),
      appeals.length
        ? el("div", { class: "table-wrap" }, el("table", { class: "table" },
            el("thead", null, el("tr", null, ["提交时间", "题目", "状态", "处理结果"].map((h) => el("th", null, h)))),
            el("tbody", null, appeals.map((a) => el("tr", null,
              el("td", null, window.UI.fmtDateTime(a.created_at)),
              el("td", null, el("div", { class: "clamp-2" }, a.question_stem || "（题目已删除）")),
              el("td", null, a.status === "pending" ? window.UI.badge("待处理", "badge-warning")
                : a.status === "accepted" ? window.UI.badge("已通过", "badge-success")
                : window.UI.badge("已驳回", "badge-danger")),
              el("td", null, a.resolution || "—"))))))
        : el("p", { class: "muted small" }, "暂无申诉记录。简答题 AI 评分不通过时可在练习结果页提交申诉。"));

    const accountSection = el("section", { class: "card stack" },
      el("h2", null, "账号信息"),
      el("div", { class: "row" },
        el("div", { class: "avatar", style: { width: "52px", height: "52px", fontSize: "20px" } }, (me.user.username || "?").slice(0, 1)),
        el("div", null,
          el("strong", null, me.user.username),
          el("div", { class: "muted small" }, me.user.role === "admin" ? "管理员" : "普通用户"))),
      el("div", { class: "divider" }),
      el("h3", null, "练习与错题"),
      el("div", { class: "field" },
        el("label", null, "移出活跃错题本的连续答对阈值 N（1-10）"), threshold),
      el("label", { class: "check" }, derived, "开启 AI 衍生题（默认关闭，开启后可在错题本生成衍生题）"),
      el("div", { class: "field" }, el("label", null, "界面主题"), theme),
      el("div", { class: "row between" }, saveHint,
        el("button", { class: "btn btn-primary", onclick: saveSettings }, "保存设置")),
      el("p", { class: "help" }, "阈值同时影响「原题连续答对 N 次移出」与「衍生题累计答对 2N 次掌握」：修改后立即生效。"));

    const passwordSection = el("section", { class: "card stack" },
      el("h2", null, "修改密码"),
      pwErr,
      el("div", { class: "field" }, el("label", null, "当前密码"), oldPw),
      el("div", { class: "field" }, el("label", null, "新密码（至少 8 位）"), newPw),
      el("div", { class: "field" }, el("label", null, "确认新密码"), newPw2),
      el("div", { class: "row end" }, changePw),
      el("div", { class: "panel" },
        el("div", { class: "row" }, icon("shield"), el("strong", null, "安全提示")),
        el("p", { class: "muted small", style: { marginBottom: 0 } },
          "忘记密码无法自助找回，请联系管理员重置。修改密码后其他设备的登录状态会失效。")));

    container.replaceChildren(
      el("div", { class: "grid cols-2" }, accountSection, passwordSection),
      appealCard);
  };
})();
