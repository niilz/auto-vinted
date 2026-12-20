declare function GM_getValue<T>(name: string, defaultValue?: T): T;
declare function GM_setValue(name: string, value: unknown): void;
declare function GM_deleteValue(name: string): void;
declare function GM_registerMenuCommand(
  caption: string,
  onClick: () => void,
): void;

interface GmXhrResponse {
  status: number;
  responseText: string;
  responseHeaders?: string;
}

interface GmXhrRequest {
  method: string;
  url: string;
  headers?: Record<string, string>;
  data?: string;
  timeout?: number;
  anonymous?: boolean;
  redirect?: string;
  onload?: (response: GmXhrResponse) => void;
  onerror?: (error: unknown) => void;
  ontimeout?: () => void;
}

declare function GM_xmlhttpRequest(details: GmXhrRequest): void;
