/**
 * Builds the `<script>` prelude injected at document start of a same-origin,
 * non-sandboxed statusbar iframe. It mirrors Tavern-Helper's four setup steps:
 * copy host libraries, expose every TavernHelper member as a global, bind
 * event functions to this iframe with unload cleanup, define SillyTavern and
 * the iframe helpers, and report content height to the parent frame.
 */

export const STATUS_BAR_RESIZE_MESSAGE = 'rusttavern_statusbar_resize';
export const STATUS_BAR_RELOAD_MESSAGE = 'rusttavern_statusbar_reload';

export interface PreludeOptions {
  iframeName: string;
  messageId?: number | null;
  scriptId?: string | null;
}

function jsonLiteral(value: unknown): string {
  return JSON.stringify(value ?? null).replace(/</g, '\\u003c');
}

/** JavaScript source of the iframe prelude. */
export function buildPreludeScript(options: PreludeOptions): string {
  const iframeName = jsonLiteral(options.iframeName);
  const messageId = jsonLiteral(options.messageId ?? null);
  const scriptId = jsonLiteral(options.scriptId ?? null);
  return `(function () {
  var parentWindow = window.parent;
  if (!parentWindow || parentWindow === window) return;
  var iframeName = ${iframeName};
  var messageId = ${messageId};
  var scriptId = ${scriptId};
  var bridge = parentWindow.__RUSTTAVERN_STATUS_BAR__ || null;
  if (bridge && typeof bridge.registerIframe === 'function') {
    bridge.registerIframe(iframeName, { messageId: messageId, scriptId: scriptId });
  }
  function define(name, value) {
    try { Object.defineProperty(window, name, { value: value, writable: true, configurable: true, enumerable: true }); }
    catch (error) { try { window[name] = value; } catch (ignored) {} }
  }
  function defineGetter(name, getter) {
    try { Object.defineProperty(window, name, { get: getter, configurable: true, enumerable: true }); }
    catch (error) { try { var value = getter(); if (value !== undefined) window[name] = value; } catch (ignored) {} }
  }
  var libs = ['EjsTemplate', 'TavernHelper', 'YAML', 'showdown', 'toastr', 'z', '_'];
  for (var i = 0; i < libs.length; i++) {
    var libName = libs[i];
    if (parentWindow[libName] !== undefined) define(libName, parentWindow[libName]);
  }
  if (parentWindow.triggerSlash !== undefined) define('triggerSlash', parentWindow.triggerSlash);
  var helper = parentWindow.TavernHelper || {};
  function boundEvent(placement) {
    return function (eventType, listener) {
      if (!bridge) return { stop: function () {} };
      return bridge.eventOn(iframeName, eventType, listener, placement);
    };
  }
  define('eventOn', boundEvent('on'));
  define('eventMakeLast', boundEvent('last'));
  define('eventMakeFirst', boundEvent('first'));
  define('eventOnce', boundEvent('once'));
  if (typeof helper.eventEmit === 'function') define('eventEmit', helper.eventEmit);
  if (typeof helper.eventEmitAndWait === 'function') define('eventEmitAndWait', helper.eventEmitAndWait);
  define('eventOnButton', function (eventType, listener) {
    if (bridge) bridge.eventOn(iframeName, eventType, listener, 'on');
  });
  define('eventRemoveListener', function (eventType, listener) {
    if (bridge) bridge.eventRemoveListener(iframeName, eventType, listener);
  });
  define('eventClearEvent', function (eventType) {
    if (bridge) bridge.eventClearEvent(iframeName, eventType);
  });
  define('eventClearListener', function (listener) {
    if (bridge) bridge.eventClearListener(iframeName, listener);
  });
  define('eventClearAll', function () {
    if (bridge) bridge.eventClearAll(iframeName);
  });
  var reserved = {
    eventOn: 1, eventOnButton: 1, eventMakeLast: 1, eventMakeFirst: 1, eventOnce: 1,
    eventEmit: 1, eventEmitAndWait: 1, eventRemoveListener: 1, eventClearEvent: 1,
    eventClearListener: 1, eventClearAll: 1
  };
  Object.keys(helper).forEach(function (key) {
    if (reserved[key]) return;
    defineGetter(key, function () {
      var current = parentWindow.TavernHelper;
      return current ? current[key] : undefined;
    });
  });
  define('getIframeName', function () { return iframeName; });
  define('getCurrentMessageId', function () {
    if (messageId === null || messageId === undefined) throw new Error('getCurrentMessageId 只能在楼层消息 iframe 内使用');
    return messageId;
  });
  define('getScriptId', function () {
    if (scriptId === null || scriptId === undefined) throw new Error('getScriptId 只能在脚本内使用');
    return scriptId;
  });
  define('reloadIframe', function () { window.location.reload(); });
  define('getAllVariables', function () {
    if (bridge && typeof bridge.getAllVariables === 'function') return bridge.getAllVariables(messageId);
    var fn = parentWindow.TavernHelper && parentWindow.TavernHelper.getAllVariables;
    return fn ? fn() : {};
  });
  define('getScriptButtons', function () {
    return bridge ? bridge.getScriptButtons(iframeName) : [];
  });
  define('replaceScriptButtons', function (buttons) {
    if (bridge) bridge.replaceScriptButtons(iframeName, buttons);
  });
  define('updateScriptButtonsWith', function (updater) {
    return bridge ? bridge.updateScriptButtonsWith(iframeName, updater) : [];
  });
  define('appendInexistentScriptButtons', function (buttons) {
    if (bridge) bridge.appendInexistentScriptButtons(iframeName, buttons);
  });
  define('getButtonEvent', function (buttonName) {
    return bridge ? bridge.getButtonEvent(iframeName, buttonName) : 'tavern_helper_button_' + iframeName + '_' + buttonName;
  });
  define('getScriptName', function () {
    return bridge ? bridge.getScriptName(iframeName) : iframeName;
  });
  define('getScriptInfo', function () {
    return bridge ? bridge.getScriptInfo(iframeName) : '';
  });
  define('replaceScriptInfo', function (info) {
    if (bridge) bridge.replaceScriptInfo(iframeName, info);
  });
  define('getScriptWorldbookName', function () {
    return bridge ? bridge.getScriptWorldbookName(iframeName) : null;
  });
  if (parentWindow.SillyTavern !== undefined) define('SillyTavern', parentWindow.SillyTavern);
  var cleaned = false;
  function cleanup() {
    if (cleaned) return;
    cleaned = true;
    try { if (bridge && typeof bridge.disposeIframe === 'function') bridge.disposeIframe(iframeName); } catch (ignored) {}
  }
  window.addEventListener('beforeunload', cleanup);
  window.addEventListener('unload', cleanup);
  window.addEventListener('pagehide', cleanup);
  /* ── auto-resize reporter ─────────────────────────────────────────────── */
  var MESSAGE_TYPE = ${jsonLiteral(STATUS_BAR_RESIZE_MESSAGE)};
  var lastHeight = 0;
  function getHeight() {
    var root = document.documentElement;
    var body = document.body;
    return Math.max(
      root ? root.scrollHeight : 0, root ? root.offsetHeight : 0,
      body ? body.scrollHeight : 0, body ? body.offsetHeight : 0,
      body ? body.clientHeight : 0
    );
  }
  function postHeight(force) {
    var height = Math.max(1, Math.ceil(getHeight()));
    if (!force && Math.abs(height - lastHeight) < 1) return;
    lastHeight = height;
    try { parentWindow.postMessage({ type: MESSAGE_TYPE, iframeName: iframeName, height: height }, '*'); } catch (ignored) {}
  }
  var scheduleFrame = window.requestAnimationFrame
    ? function (fn) { return window.requestAnimationFrame(fn); }
    : function (fn) { return setTimeout(fn, 16); };
  var scheduled = false;
  function schedule() {
    if (scheduled) return;
    scheduled = true;
    scheduleFrame(function () { scheduled = false; postHeight(false); });
  }
  if (typeof ResizeObserver === 'function') {
    try {
      var observer = new ResizeObserver(schedule);
      if (document.documentElement) observer.observe(document.documentElement);
      if (document.body) observer.observe(document.body);
    } catch (ignored) {}
  }
  if (typeof MutationObserver === 'function') {
    try {
      var mutations = new MutationObserver(schedule);
      var target = document.documentElement || document;
      if (target) mutations.observe(target, { subtree: true, childList: true, attributes: true, characterData: true });
    } catch (ignored) {}
  }
  window.addEventListener('load', function () {
    postHeight(true);
    setTimeout(function () { postHeight(true); }, 50);
    setTimeout(function () { postHeight(true); }, 250);
  });
  window.addEventListener('resize', function () { postHeight(false); });
  postHeight(true);
})();`;
}

/** Inject the prelude right after `<head>` (or at the start of a wrapped document). */
export function injectPrelude(html: string, options: PreludeOptions): string {
  const source = html.trim();
  const script = buildPreludeScript(options).replace(/<\/script/gi, '<\\/script');
  const tag = `<script>${script}</script>`;
  if (/<head(?:\s[^>]*)?>/i.test(source)) {
    return source.replace(/<head(?:\s[^>]*)?>/i, (match) => `${match}${tag}`);
  }
  if (/<html(?:\s[^>]*)?>/i.test(source)) {
    return source.replace(/<html(?:\s[^>]*)?>/i, (match) => `${match}<head>${tag}</head>`);
  }
  if (/<!doctype[^>]*>/i.test(source)) {
    return source.replace(/<!doctype[^>]*>/i, (match) => `${match}<html><head><meta charset="utf-8">${tag}</head><body>`)
      .replace(/<\/html>\s*$/i, '') + '</body></html>';
  }
  return [
    '<!DOCTYPE html>',
    '<html>',
    '<head>',
    '<meta charset="utf-8">',
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
    tag,
    '</head>',
    '<body>',
    source,
    '</body>',
    '</html>',
  ].join('\n');
}

export const buildSrcdoc = injectPrelude;

export function createStatusBarIframeName(messageId?: number | null, index = 0): string {
  return `TH-message--${messageId ?? 0}--${index}`;
}

export function createScriptIframeName(scriptName: string, scriptId: string): string {
  return `TH-script--${scriptName}--${scriptId}`;
}
