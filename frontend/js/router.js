function matchPath(pattern, pathname) {
  const patternParts = pattern.split("/").filter(Boolean);
  const pathParts = pathname.split("/").filter(Boolean);
  if (patternParts.length !== pathParts.length) {
    return null;
  }
  const params = {};
  for (let index = 0; index < patternParts.length; index += 1) {
    const expected = patternParts[index];
    const actual = pathParts[index];
    if (expected.startsWith(":")) {
      try {
        params[expected.slice(1)] = decodeURIComponent(actual);
      } catch (error) {
        return null;
      }
    } else if (expected !== actual) {
      return null;
    }
  }
  return params;
}

function findRoute(routes, pathname) {
  for (const route of routes) {
    const params = matchPath(route.path, pathname);
    if (params) {
      return { route, params };
    }
  }
  return null;
}

export function startRouter(routes, pageRoot, fallback, options = {}) {
  const onRoute = options.onRoute ?? (() => {});
  let cleanups = [];
  let renderToken = 0;

  const runCleanups = () => {
    const current = cleanups;
    cleanups = [];
    for (const cleanup of current) {
      try {
        cleanup();
      } catch (error) {
        // A cleanup must not prevent the next page from rendering.
      }
    }
  };

  const render = async () => {
    const token = ++renderToken;
    runCleanups();
    pageRoot.replaceChildren();
    const pathname = window.location.pathname;
    onRoute(pathname);

    const matched = findRoute(routes, pathname);
    if (!matched) {
      await fallback(pageRoot);
      return;
    }

    const context = {
      isActive: () => token === renderToken,
      registerCleanup: (cleanup) => {
        if (typeof cleanup !== "function") {
          return;
        }
        if (token === renderToken) {
          cleanups.push(cleanup);
        } else {
          try {
            cleanup();
          } catch (error) {
            // ignore stale cleanup errors
          }
        }
      },
    };

    try {
      const result = await matched.route.handler(pageRoot, matched.params, context);
      if (typeof result === "function") {
        if (token === renderToken) {
          cleanups.push(result);
        } else {
          result();
        }
      }
    } catch (error) {
      if (token === renderToken) {
        await fallback(pageRoot, error);
      }
    }
  };

  document.addEventListener("click", (event) => {
    if (event.defaultPrevented) {
      return;
    }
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
