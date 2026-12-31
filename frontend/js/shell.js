import { el } from "./dom.js";
import { initThemeToggle } from "./theme.js";

const NAV_ITEMS = [
  { href: "/", index: "01", label: "总览" },
  { href: "/banks", index: "02", label: "题库", activePaths: ["/banks", "/questions"] },
  { href: "/documents", index: "03", label: "资料" },
  { href: "/generate", index: "04", label: "生成" },
  { href: "/generations", index: "05", label: "审核" },
  { href: "/ai", index: "06", label: "AI 配置" },
  { href: "/practice", index: "07", label: "练习" },
  { href: "/grading", index: "08", label: "阅卷" },
  { href: "/wrong", index: "09", label: "错题" },
  { href: "/favorites", index: "10", label: "收藏" },
  { href: "/review", index: "11", label: "复习" },
  { href: "/exams", index: "12", label: "考试" },
  { href: "/statistics", index: "13", label: "统计" },
  { href: "/settings", index: "14", label: "设置" },
  { href: "/backups", index: "15", label: "备份" },
];

function isActivePath(href, pathname) {
  if (href === "/") {
    return pathname === "/";
  }
  return pathname === href || pathname.startsWith(`${href}/`);
}

export function setActiveNav(pathname) {
  document.querySelectorAll(".nav-item[data-nav]").forEach((item) => {
    const href = item.getAttribute("href");
    const active =
      Boolean(href) &&
      (item.activePaths
        ? item.activePaths.some(
            (prefix) => pathname === prefix || pathname.startsWith(`${prefix}/`),
          )
        : isActivePath(href, pathname));
    item.classList.toggle("is-current", active);
    if (active) {
      item.setAttribute("aria-current", "page");
    } else {
      item.removeAttribute("aria-current");
    }
  });
}

export function renderShell(root) {
  root.replaceChildren();

  const brand = el("a", { class: "brand", href: "/", "data-link": "" }, [
    el("span", { class: "brand-mark", text: "AQB" }),
    el("span", { class: "brand-name", text: "AI 智能题库" }),
  ]);

  const nav = el(
    "nav",
    { class: "nav", "aria-label": "主导航" },
    NAV_ITEMS.map((item) =>
      el(
        "a",
        {
          class: "nav-item",
          href: item.href,
          "data-link": "",
          "data-nav": "",
        },
        [
          el("span", { class: "nav-index", text: item.index }),
          el("span", { class: "nav-label", text: item.label }),
        ],
      ),
    ),
  );

  const sideFoot = el("div", { class: "side-foot" }, [
    el("span", { class: "eyebrow", text: "// LAN" }),
    el("span", { text: "局域网部署 · 无账号" }),
  ]);

  const side = el("aside", { class: "side" }, [brand, nav, sideFoot]);

  const themeToggle = el("button", { class: "theme-toggle", type: "button" }, []);
  const topbar = el("header", { class: "topbar" }, [
    el("div", { class: "topbar-title" }, [
      el("strong", { text: "AI 智能题库" }),
      el("small", { text: "局域网 · 本地服务" }),
    ]),
    themeToggle,
  ]);

  const pageRoot = el("main", { class: "page-root", id: "page-root", tabindex: "-1" });
  const main = el("div", { class: "main" }, [topbar, pageRoot]);
  const shell = el("div", { class: "shell" }, [side, main]);

  root.append(shell);
  initThemeToggle(themeToggle);
  setActiveNav(window.location.pathname);
  return pageRoot;
}
