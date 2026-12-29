import { el } from "../dom.js";

export function notice(message, detail = null) {
  return el("div", { class: "notice", role: "status" }, [
    el("span", { class: "notice-flag", "aria-hidden": "true" }),
    el("div", {}, [
      el("p", { text: message }),
      detail ? el("p", { class: "notice-detail", text: detail }) : null,
    ]),
  ]);
}
