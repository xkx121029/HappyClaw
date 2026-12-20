/// <reference types="vite/client" />

declare const __HC_FAST__: boolean;

interface ImportMetaEnv {
  readonly VITE_API_PORT?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
