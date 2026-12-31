import { ApiError } from "./api.js";
import { el } from "./dom.js";
import { notice } from "./components/notice.js";
import { renderDashboard } from "./pages/dashboard.js";
import { renderDocumentDetail } from "./pages/document-detail.js";
import { renderDocuments } from "./pages/documents.js";
import { renderBanks } from "./pages/banks.js";
import { renderQuestionDetail } from "./pages/question-detail.js";
import { renderAiConfig } from "./pages/ai-config.js";
import { renderGenerate } from "./pages/generate.js";
import { renderGenerationDetail } from "./pages/generation-detail.js";
import { renderGenerations } from "./pages/generations.js";
import { renderPractice } from "./pages/practice.js";
import { renderPracticeSession } from "./pages/practice-session.js";
import { renderAnswerImages } from "./pages/answer-images.js";
import { renderGrading } from "./pages/grading.js";
import { renderGradingDetail } from "./pages/grading-detail.js";
import { renderWrong } from "./pages/wrong.js";
import { renderFavorites } from "./pages/favorites.js";
import { renderReview } from "./pages/review.js";
import { renderExams } from "./pages/exams.js";
import { renderExamDetail } from "./pages/exam-detail.js";
import { renderExamAttempt } from "./pages/exam-attempt.js";
import { renderExamResult } from "./pages/exam-result.js";
import { renderStatistics } from "./pages/statistics.js";
import { renderSettings } from "./pages/settings.js";
import { renderBackups } from "./pages/backups.js";
import { startRouter } from "./router.js";
import { renderShell, setActiveNav } from "./shell.js";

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

async function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to the legacy selection path on LAN HTTP.
    }
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.append(area);
  area.select();
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } catch {
    copied = false;
  }
  area.remove();
  return copied;
}

function renderFallback(container, error) {
  const requestId = error instanceof ApiError ? error.requestId : null;
  container.append(
    el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// NOT FOUND" }),
      el("h1", {
        class: "page-title",
        text: error ? "页面加载失败" : "页面不存在",
      }),
      el("p", {
        class: "page-lede",
        text: error ? "这个页面暂时无法打开。" : "这个地址没有对应页面。",
      }),
    ]),
    error ? notice("页面加载失败", describeError(error)) : null,
    el("div", { class: "button-row" }, [
      error
        ? el("button", {
            class: "button button-primary",
            type: "button",
            on: { click: () => window.location.reload() },
            text: "重新加载",
          })
        : null,
      requestId
        ? el("button", {
            class: "button button-ghost",
            type: "button",
            on: {
              click: async () => {
                const status = container.querySelector("#fallback-copy-status");
                const copied = await copyText(requestId);
                if (status) {
                  status.textContent = copied
                    ? "已复制请求 ID"
                    : "复制失败，请手动选择请求 ID";
                }
              },
            },
            text: "复制请求 ID",
          })
        : null,
      el("a", { class: "link-action", href: "/", "data-link": "" }, ["返回总览"]),
    ]),
    requestId ? el("p", { id: "fallback-copy-status", class: "small-print" }) : null,
  );
}

const root = document.getElementById("app");
if (root) {
  const pageRoot = renderShell(root);
  startRouter(
    [
      { path: "/", handler: renderDashboard },
      { path: "/documents", handler: renderDocuments },
      { path: "/documents/:id", handler: renderDocumentDetail },
      { path: "/banks", handler: renderBanks },
      { path: "/questions/:id", handler: renderQuestionDetail },
      { path: "/ai", handler: renderAiConfig },
      { path: "/generate", handler: renderGenerate },
      { path: "/generations", handler: renderGenerations },
      { path: "/generations/:id", handler: renderGenerationDetail },
      { path: "/practice", handler: renderPractice },
      { path: "/practice/sessions/:id", handler: renderPracticeSession },
      { path: "/answers/:answerId/images", handler: renderAnswerImages },
      { path: "/grading", handler: renderGrading },
      { path: "/grading/:id", handler: renderGradingDetail },
      { path: "/wrong", handler: renderWrong },
      { path: "/favorites", handler: renderFavorites },
      { path: "/review", handler: renderReview },
      { path: "/exams", handler: renderExams },
      { path: "/exams/:id", handler: renderExamDetail },
      { path: "/exams/:id/attempt", handler: renderExamAttempt },
      { path: "/exams/:id/result", handler: renderExamResult },
      { path: "/statistics", handler: renderStatistics },
      { path: "/settings", handler: renderSettings },
      { path: "/backups", handler: renderBackups },
    ],
    pageRoot,
    renderFallback,
    { onRoute: setActiveNav },
  );
}
