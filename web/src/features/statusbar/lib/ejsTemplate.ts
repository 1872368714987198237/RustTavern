/** `EjsTemplate` host global backed by the `ejs` package. */

import ejs from 'ejs';
import { getAllVariables } from './variablesApi';
import { getHostState } from '../model/hostContext';

export interface EjsTemplateFeatures {
  enabled: boolean;
  generate_enabled: boolean;
  generate_loader_enabled: boolean;
  inject_loader_enabled: boolean;
  render_enabled: boolean;
  render_loader_enabled: boolean;
  code_blocks_enabled: boolean;
  raw_message_evaluation_enabled: boolean;
  filter_message_enabled: boolean;
  depth_limit: number;
  autosave_enabled: boolean;
  preload_worldinfo_enabled: boolean;
  with_context_disabled: boolean;
  debug_enabled: boolean;
  invert_enabled: boolean;
  compile_workers: boolean;
  sandbox: boolean;
  cache_enabled: number;
  cache_size: number;
  cache_hasher: 'h32ToString' | 'h64ToString';
}

function defaultFeatures(): EjsTemplateFeatures {
  return {
    enabled: true,
    generate_enabled: false,
    generate_loader_enabled: false,
    inject_loader_enabled: false,
    render_enabled: false,
    render_loader_enabled: false,
    code_blocks_enabled: true,
    raw_message_evaluation_enabled: false,
    filter_message_enabled: false,
    depth_limit: -1,
    autosave_enabled: false,
    preload_worldinfo_enabled: false,
    with_context_disabled: false,
    debug_enabled: false,
    invert_enabled: false,
    compile_workers: false,
    sandbox: false,
    cache_enabled: 0,
    cache_size: 64,
    cache_hasher: 'h32ToString',
  };
}

let features = defaultFeatures();

function renderTemplate(code: string, context: Record<string, unknown> = {}, options: Record<string, unknown> = {}): string {
  return ejs.render(code, context, options);
}

export const EjsTemplate = {
  async evaltemplate(
    code: string,
    context: Record<string, unknown> = {},
    options: Record<string, unknown> = {},
  ): Promise<string> {
    if (typeof code !== 'string') throw new TypeError('EjsTemplate.evaltemplate: code 必须是字符串');
    return renderTemplate(code, context, options);
  },

  async prepareContext(
    additional_context: Record<string, unknown> = {},
    _last_message_id?: number,
  ): Promise<Record<string, unknown>> {
    const host = getHostState();
    return {
      ...getAllVariables(),
      user: host.userName,
      char: host.currentCharacter ?? '',
      ...additional_context,
    };
  },

  async getSyntaxErrorInfo(code: string): Promise<string> {
    try {
      ejs.compile(code);
      return '';
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  },

  allVariables(_end_message_id?: number): Record<string, unknown> {
    return getAllVariables(_end_message_id ?? null);
  },

  getFeatures(): EjsTemplateFeatures {
    return { ...features };
  },

  setFeatures(next: Partial<EjsTemplateFeatures>): void {
    features = { ...features, ...next };
  },

  resetFeatures(): void {
    features = defaultFeatures();
  },
};
