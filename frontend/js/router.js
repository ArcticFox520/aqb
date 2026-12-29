export function startRouter(routes, pageRoot, fallback) {
  const render = async () => {
    pageRoot.replaceChildren();
    const path = window.location.pathname;
    const handler = routes[path];
    if (!handler) {
      fallback(pageRoot);
      return;
    }
    try {
      await handler(pageRoot);
    } catch (error) {
      fallback(pageRoot, error);
    }
  };

  document.addEventListener("click", (event) => {
    const target = event.target instanceof Element ? event.target.closest("a[data-link]") : null;
    if (!target) {
      return;
    }
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || target.target === "_blank") {
      return;
    }
    const href = target.getAttribute("href");
    if (!href || !href.startsWith("/")) {
      return;
    }
    event.preventDefault();
    if (window.location.pathname !== href) {
      window.history.pushState({}, "", href);
    }
    render();
  });

  window.addEventListener("popstate", render);
  render();
  return render;
}
