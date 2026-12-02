import { useMemo } from "react";
import {
  HttpWsTransport,
  MockTransport,
  TauriIpcTransport,
  isTauriRuntime,
  type TautTransport,
} from "@taut/transport";
import { TautApp } from "@taut/ui";

function resolveServerUrl(): string | null {
  if (typeof window !== "undefined") {
    const queryServer = new URLSearchParams(window.location.search).get("server")?.trim();
    if (queryServer) return queryServer;
  }
  const envServer = import.meta.env.VITE_TAUT_SERVER_URL?.trim();
  return envServer || null;
}

function createTransport(): TautTransport {
  if (isTauriRuntime()) {
    return new TauriIpcTransport();
  }
  const serverUrl = resolveServerUrl();
  if (serverUrl) {
    return new HttpWsTransport(serverUrl);
  }
  return new MockTransport();
}

export function App() {
  const transport = useMemo(() => createTransport(), []);
  return <TautApp transport={transport} />;
}

export default App;
