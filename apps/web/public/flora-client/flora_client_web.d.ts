/* tslint:disable */
/* eslint-disable */

/**
 * Browser-side entry to the transport core for the `core` profile.
 *
 * Built with the web adapters over `flora_client::SignalsStream`. `core` is token-free
 * (`next-architecture.md` §8.1): it neither acquires nor refreshes credentials. The shell passes
 * the `Authorization` header value it already holds through [`Self::set_authorization`], because
 * `/api/auth/signals/stream` terminates on `flora-api` behind `Extension<CurrentUser>`.
 *
 * Not the production entry: `entry_abi_version`/`start`/`hydrate`/`on_sw_message`/
 * `on_browser_event`, the `apps/<App>/wasm-entry` cdylib and the export allowlist are Stage 2B
 * (P4), and the domain exports stay feature-gated until then.
 */
export class SignalsCore {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Build the core with the web adapters.
     *
     * # Errors
     *
     * Throws when there is no browser `Window` (see [`CoreInitError`]).
     */
    constructor();
    /**
     * Run exactly one signals-stream attempt.
     *
     * `onEvent(eventName, dataJson)` is called for every SSE event of the attempt, in stream
     * order. The promise resolves with the driver's next step as JSON when the attempt ends (the
     * server closed the body or the read failed): see `super::outcome`. Scheduling the wait and
     * looping belong to the driver (`flora_client::SignalsStream::run_attempt` returns the delay
     * instead of sleeping), so a long-lived stream keeps this promise pending by design.
     */
    runAttempt(on_event: Function): Promise<string>;
    /**
     * Complete `Authorization` header value of the next attempt, or `undefined` to send none.
     *
     * The shell writes the scheme (`Bearer <token>`); this crate never interprets it.
     */
    setAuthorization(authorization?: string | null): void;
    /**
     * Base URL prepended to the contract path, or `undefined` for same-origin.
     *
     * Applies to the next attempt; the shell passes the value of
     * `resolveRealtimeStreamApiRoot()` here.
     */
    setBaseUrl(base_url?: string | null): void;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_signalscore_free: (a: number, b: number) => void;
    readonly signalscore_new: () => [number, number, number];
    readonly signalscore_runAttempt: (a: number, b: any) => any;
    readonly signalscore_setAuthorization: (a: number, b: number, c: number) => void;
    readonly signalscore_setBaseUrl: (a: number, b: number, c: number) => void;
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___wasm_bindgen_3f09ff2c0132503b___JsValue__core_7d5f0a2ba6a62c33___result__Result_____wasm_bindgen_3f09ff2c0132503b___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3f09ff2c0132503b___convert__closures_____invoke___js_sys_522d0c86e3e17450___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined___js_sys_522d0c86e3e17450___Function_fn_wasm_bindgen_3f09ff2c0132503b___JsValue_____wasm_bindgen_3f09ff2c0132503b___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
