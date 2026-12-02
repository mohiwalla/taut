/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_TAUT_SERVER_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
