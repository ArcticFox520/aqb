export class ApiError extends Error {
  constructor(message, options = {}) {
    super(message);
    this.name = "ApiError";
    this.code = options.code ?? null;
    this.requestId = options.requestId ?? null;
    this.status = options.status ?? 0;
    this.data = options.data ?? null;
  }
}

async function requestJson(path, options = {}) {
  let response;
  try {
    response = await fetch(`/api/v1${path}`, {
      credentials: "same-origin",
      ...options,
      headers: {
        Accept: "application/json",
        ...(options.headers || {}),
      },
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
      data: payload?.data ?? null,
    });
  }
  return payload.data;
}

export async function apiGet(path) {
  return requestJson(path, { method: "GET" });
}

export async function apiPost(path, body) {
  const options = { method: "POST" };
  if (body !== undefined) {
    options.headers = { "Content-Type": "application/json" };
    options.body = JSON.stringify(body);
  }
  return requestJson(path, options);
}

export async function apiPut(path, body) {
  const options = { method: "PUT" };
  if (body !== undefined) {
    options.headers = { "Content-Type": "application/json" };
    options.body = JSON.stringify(body);
  }
  return requestJson(path, options);
}

export async function apiPatch(path, body) {
  const options = { method: "PATCH" };
  if (body !== undefined) {
    options.headers = { "Content-Type": "application/json" };
    options.body = JSON.stringify(body);
  }
  return requestJson(path, options);
}

export async function apiDelete(path) {
  return requestJson(path, { method: "DELETE" });
}

export async function apiUpload(path, formData) {
  return requestJson(path, {
    method: "POST",
    body: formData,
  });
}

export function uploadAnswerImages(answerId, files) {
  const form = new FormData();
  for (const file of files) {
    form.append("files", file, file.name);
  }
  return apiUpload(`/answers/${answerId}/attachments`, form);
}

export function uploadDocument(file, options = {}, onProgress = () => {}) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", "/api/v1/documents");
    xhr.withCredentials = true;
    xhr.setRequestHeader("Accept", "application/json");

    xhr.upload.addEventListener("progress", (event) => {
      if (!event.lengthComputable) {
        return;
      }
      onProgress({
        loaded: event.loaded,
        total: event.total,
        percent: Math.round((event.loaded / event.total) * 100),
      });
    });

    xhr.addEventListener("load", () => {
      let payload = null;
      try {
        payload = JSON.parse(xhr.responseText);
      } catch (error) {
        payload = null;
      }
      if (xhr.status >= 200 && xhr.status < 300 && payload?.code === 0) {
        resolve(payload.data);
        return;
      }
      reject(
        new ApiError(payload?.message || `请求失败（HTTP ${xhr.status}）`, {
          code: payload?.code ?? null,
          requestId: payload?.request_id ?? xhr.getResponseHeader("X-Request-ID"),
          status: xhr.status,
        }),
      );
    });

    xhr.addEventListener("error", () => {
      reject(new ApiError("无法连接服务器，请检查服务是否启动"));
    });
    xhr.addEventListener("timeout", () => {
      reject(new ApiError("上传超时，请检查网络或服务器状态"));
    });

    const form = new FormData();
    form.append("auto_parse", options.autoParse ? "true" : "false");
    if (options.title && options.title.trim()) {
      form.append("title", options.title.trim());
    }
    if (options.bankId) {
      form.append("bank_id", options.bankId);
    }
    form.append("file", file, file.name);
    xhr.send(form);
  });
}
