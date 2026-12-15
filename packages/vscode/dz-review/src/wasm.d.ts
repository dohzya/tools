// Built by `task vscode:dz-review:wasm`; esbuild inlines `.wasm` imports as
// bytes (`--loader:.wasm=binary`).
declare module "*.wasm" {
  const bytes: Uint8Array;
  export default bytes;
}

// wasm-bindgen glue of crates/critique-wasm, generated without its own
// declarations: they require DOM types and shadow the bytes import above.
declare module "*/critique_wasm.js" {
  export function initSync(options: { module: Uint8Array }): unknown;
  export function reviewItems(
    file: string,
    text: string,
    mapJson: string | null,
    summarySource: string,
    summaryWidth: number,
    now?: number,
    ttlDays?: number,
  ): string;
  export function stateDir(base: string | null, configured: string[]): string;
  export function parseTimestamp(value: string): string | undefined;
  export function encodeTimestamp(
    unixSeconds: number,
    offsetMinutes: number,
    format: string,
  ): string;
  export function convertTimestamps(text: string, format: string): string;
  export function timestampSpans(text: string): string;
  export function referenceTargets(text: string): string;
  export function referenceTargetFile(
    cwd: string,
    source: string,
    path: string,
    gitRoot?: string,
  ): string;
  export function referenceExcerpt(
    text: string,
    start: number,
    end: number,
    maxLines: number,
  ): string;
  export function layout(
    text: string,
    conversations?: boolean,
    annotations?: boolean,
  ): string;
  export function conversationAt(text: string, at: number): string;
  export function decorations(text: string): string;
  export function diagnostics(text: string): string;
  export function editText(text: string, request: string): string;
}
