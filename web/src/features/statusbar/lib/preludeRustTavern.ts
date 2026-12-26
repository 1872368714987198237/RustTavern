/**
 * Injected into the statusbar iframe prelude: exposes `RustTavern` inside the
 * iframe, aliasing the host bridge when present and tracking state subscriptions
 * so the iframe unload cleanup can unsubscribe them.
 */

export const RUSTTAVERN_IFRAME_BRIDGE_SCRIPT = `
  var rustTavernStateUnsubscribers = [];
  function trackRustTavernUnsubscribe(stop) {
    var active = true;
    function unsubscribe() {
      if (!active) return;
      active = false;
      var index = rustTavernStateUnsubscribers.indexOf(unsubscribe);
      if (index >= 0) rustTavernStateUnsubscribers.splice(index, 1);
      if (typeof stop === 'function') {
        try { stop(); } catch (ignored) {}
      }
    }
    rustTavernStateUnsubscribers.push(unsubscribe);
    return unsubscribe;
  }
  function cleanupRustTavernSubscriptions() {
    while (rustTavernStateUnsubscribers.length > 0) {
      var stop = rustTavernStateUnsubscribers.pop();
      try { if (typeof stop === 'function') stop(); } catch (ignored) {}
    }
  }
  (function () {
    var hostRustTavern = parentWindow.RustTavern || null;
    var iframeRustTavern = {
      reportEvent: function (payload) {
        if (hostRustTavern && typeof hostRustTavern.reportEvent === 'function') {
          try { return hostRustTavern.reportEvent(payload); }
          catch (error) { return Promise.reject(error); }
        }
        return Promise.resolve(null);
      },
      getState: function () {
        try {
          var state = parentWindow.__RUSTTAVERN_STATE__;
          return state && typeof state === 'object' ? state : {};
        } catch (ignored) {
          return {};
        }
      },
      setReactionMode: function (mode) {
        if (hostRustTavern && typeof hostRustTavern.setReactionMode === 'function') {
          hostRustTavern.setReactionMode(mode);
          return;
        }
        try {
          if (typeof parentWindow.dispatchEvent === 'function' && typeof parentWindow.CustomEvent === 'function') {
            parentWindow.dispatchEvent(new parentWindow.CustomEvent('rusttavern:reaction-mode', { detail: { mode: mode } }));
          }
        } catch (ignored) {}
      },
      onStateChange: function (callback) {
        if (typeof callback !== 'function') return function () {};
        var stop = null;
        if (hostRustTavern && typeof hostRustTavern.onStateChange === 'function') {
          stop = hostRustTavern.onStateChange(callback);
        } else {
          var handler = function (event) {
            try {
              var detail = event && event.detail !== undefined ? event.detail : parentWindow.__RUSTTAVERN_STATE__;
              callback(detail && typeof detail === 'object' ? detail : {});
            } catch (ignored) {}
          };
          try {
            parentWindow.addEventListener('rusttavern:state-change', handler);
            stop = function () { parentWindow.removeEventListener('rusttavern:state-change', handler); };
          } catch (ignored) {}
        }
        return trackRustTavernUnsubscribe(stop);
      }
    };
    define('RustTavern', iframeRustTavern);
  })();
`;
