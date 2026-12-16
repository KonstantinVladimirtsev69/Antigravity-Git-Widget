export class ApiError extends Error {
  readonly status: number;
  readonly body?: unknown;

  constructor(status: number, message: string, body?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.body = body;
  }
}

const params = new URLSearchParams(window.location.search);
const SIDE_TOKEN = params.get('token') ?? '';
export const CONVERSATION_ID = params.get('conversationId') ?? '';

const DEFAULT_TIMEOUT_MS = 45_000;

export type RequestOptions = RequestInit & {
  timeoutMs?: number;
};

export async function request<T>(path: string, init?: RequestOptions): Promise<T> {
  const { timeoutMs = DEFAULT_TIMEOUT_MS, signal: externalSignal, ...fetchInit } = init ?? {};
  const headers = new Headers(fetchInit.headers);
  headers.set('Content-Type', 'application/json');
  if (SIDE_TOKEN) {
    headers.set('X-Sidecar-Token', SIDE_TOKEN);
  }

  const controller = new AbortController();
  let timedOut = false;
  const onExternalAbort = () => controller.abort();
  if (externalSignal) {
    if (externalSignal.aborted) controller.abort();
    else externalSignal.addEventListener('abort', onExternalAbort, { once: true });
  }
  const timer = timeoutMs > 0
    ? globalThis.setTimeout(() => {
        timedOut = true;
        controller.abort();
      }, timeoutMs)
    : undefined;

  let res: Response;
  try {
    res = await fetch(path, { ...fetchInit, headers, signal: controller.signal });
  } catch (err) {
    if (timedOut) {
      throw new ApiError(408, `Request timed out after ${Math.ceil(timeoutMs / 1000)}s`);
    }
    throw err;
  } finally {
    if (timer !== undefined) globalThis.clearTimeout(timer);
    if (externalSignal) externalSignal.removeEventListener('abort', onExternalAbort);
  }

  const text = await res.text();
  if (!res.ok) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch {
      // raw text
    }
    const msg = (parsed as { error?: string } | undefined)?.error || text || `HTTP ${res.status}`;
    throw new ApiError(res.status, msg, parsed);
  }
  return JSON.parse(text) as T;
}
