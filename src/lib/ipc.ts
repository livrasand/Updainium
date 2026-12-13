import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type IpcRequestPayload = {
  id: string;
  command: string;
  args?: Record<string, unknown> | null;
};

export type IpcResponse = {
  ok: boolean;
  data?: unknown;
  code?: string;
  message?: string;
};

export type IpcHandler = (args: Record<string, unknown> | null) => Promise<unknown>;

const handlers = new Map<string, IpcHandler>();
let bridgeStarted = false;

/// Registers the handler the interface exposes for one IPC command. Handlers
/// throw plain `Error`s or objects shaped like `IpcResponse` failures.
export function registerIpcHandler(command: string, handler: IpcHandler): void {
  handlers.set(command, handler);
}

/// Starts listening for IPC requests coming from the Rust side. Requests for
/// commands without a registered handler answer with a usage error.
export function startIpcBridge(): void {
  if (bridgeStarted) return;
  bridgeStarted = true;
  void listen<IpcRequestPayload>("ipc://request", (event) => {
    void dispatch(event.payload);
  });
}

async function dispatch(request: IpcRequestPayload): Promise<void> {
  const handler = handlers.get(request.command);
  if (!handler) {
    await respond(request.id, {
      ok: false,
      code: "USAGE_ERROR",
      message: `Unknown command '${request.command}'.`,
    });
    return;
  }
  try {
    const data = await handler(request.args ?? null);
    await respond(request.id, { ok: true, data });
  } catch (error) {
    await respond(request.id, toErrorResponse(error));
  }
}

function toErrorResponse(error: unknown): IpcResponse {
  if (error && typeof error === "object") {
    const shaped = error as Partial<IpcResponse>;
    if (shaped.code) {
      return { ok: false, code: shaped.code, message: shaped.message ?? String(shaped.code) };
    }
  }
  return {
    ok: false,
    code: "OPERATION_FAILED",
    message: error instanceof Error ? error.message : String(error),
  };
}

async function respond(id: string, response: IpcResponse): Promise<void> {
  try {
    await invoke("ipc_respond", { id, response });
  } catch {
    // The instance is shutting down; there is nobody left to answer.
  }
}
