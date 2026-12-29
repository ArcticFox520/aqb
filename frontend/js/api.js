export class ApiError extends Error {
  constructor(message, options = {}) {
    super(message);
    this.name = "ApiError";
    this.code = options.code ?? null;
    this.requestId = options.requestId ?? null;
    this.status = options.status ?? 0;
  }
}

export async function apiGet(path) {
  let response;
  try {
    response = await fetch(`/api/v1${path}`, {
      method: "GET",
      credentials: "same-origin",
      headers: { Accept: "application/json" },
    });
  } catch (error) {
    throw new ApiError("无法连接服务器，请检查服务是否启动");
  }

  let payload = null;
  try {
    payload = await response.json();
  } catch (error) {
    payload = null;
  }

  if (!response.ok || !payload || payload.code !== 0) {
    throw new ApiError(payload?.message || `请求失败（HTTP ${response.status}）`, {
      code: payload?.code ?? null,
      requestId: payload?.request_id ?? response.headers.get("X-Request-ID"),
      status: response.status,
    });
  }
  return payload.data;
}
