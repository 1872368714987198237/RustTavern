import type { StatusBarBridge } from './installHostGlobals';
import type { EjsTemplate as EjsTemplateApi } from './ejsTemplate';
import type { RustTavernGlobal } from './rustTavernGlobal';
import type { SillyTavern as SillyTavernApi } from './sillyTavern';
import type { toastr as ToastrApi } from './toastr';

declare global {
  interface Window {
    TavernHelper?: Record<string, unknown> & { triggerSlash: (command: string) => Promise<string> };
    triggerSlash?: (command: string) => Promise<string>;
    SillyTavern?: typeof SillyTavernApi;
    toastr?: typeof ToastrApi;
    EjsTemplate?: typeof EjsTemplateApi;
    _?: unknown;
    YAML?: unknown;
    z?: unknown;
    showdown?: unknown;
    RustTavern?: RustTavernGlobal;
    __RUSTTAVERN_STATE__?: Record<string, unknown>;
    __RUSTTAVERN_STATUS_BAR__?: StatusBarBridge;
  }
}

export {};
