/*
 * `social.*` route-group loader (P5-3 / W7b1-hydrated).
 *
 * First-party classic script, served by the shell from the same hashed build
 * directory as the wasm-bindgen glue and the single route-group `.wasm`.
 * The document emits exactly one `<script src="…" integrity="sha384-…" defer>`
 * tag; this file adds no tag, no inline script and no inline style.
 *
 * Responsibilities, deliberately narrow:
 *   1. pin the wasm bytes to the SHA-256 the server rendered into the tag,
 *   2. instantiate the entry and compare `entry_abi_version`,
 *   3. call `start()` (adopt the SSR DOM) and, on bfcache restore, `hydrate()`,
 *   4. forward the closed browser-event set to the entry,
 *   5. leave `data-flora-hydrated` for tests/telemetry when the entry fails.
 *
 * There is no router and no client-side cache here: links stay real
 * navigations and `ClientCacheSnapshot` is the only cache (P6-1).
 */
(function () {
  "use strict";

  var GLUE_FILE = "social_web_wasm_entry.js";
  var WASM_FILE = "social_web_wasm_entry_bg.wasm";
  var HYDRATED_ATTR = "data-flora-hydrated";
  var EVENTS = ["pageshow", "popstate", "online", "offline"];

  if (window.__floraEntryLoaded) return;
  window.__floraEntryLoaded = true;

  var script = document.currentScript;
  if (!script) {
    script = document.querySelector("script[data-flora-entry-abi]");
  }
  if (!script || !script.src) {
    report("entry script element not found");
    return;
  }

  var base = new URL(".", script.src);
  var expectedAbi = Number(script.getAttribute("data-flora-entry-abi"));
  var expectedSha = (script.getAttribute("data-flora-wasm-sha256") || "").toLowerCase();

  function report(message) {
    try {
      document.documentElement.setAttribute(HYDRATED_ATTR, "error");
    } catch (error) {
      /* the document element always exists once scripts run */
    }
    console.error("flora-entry-loader: " + message);
  }

  function toHex(buffer) {
    var bytes = new Uint8Array(buffer);
    var out = "";
    for (var index = 0; index < bytes.length; index += 1) {
      var chunk = bytes[index].toString(16);
      out += chunk.length === 1 ? "0" + chunk : chunk;
    }
    return out;
  }

  function verify(bytes) {
    if (!expectedSha) {
      return Promise.reject(new Error("wasm hash pin missing from the loader tag"));
    }
    if (!window.crypto || !window.crypto.subtle) {
      return Promise.reject(new Error("WebCrypto is required to verify the wasm hash pin"));
    }
    return window.crypto.subtle.digest("SHA-256", bytes).then(function (digest) {
      if (toHex(digest) !== expectedSha) {
        throw new Error("wasm artifact does not match the hash pin");
      }
    });
  }

  function boot() {
    if (!Number.isInteger(expectedAbi) || expectedAbi <= 0) {
      return Promise.reject(new Error("entry ABI missing from the loader tag"));
    }
    return import(new URL(GLUE_FILE, base).href)
      .then(function (glue) {
        return fetch(new URL(WASM_FILE, base).href, {
          credentials: "same-origin",
          cache: "force-cache",
        })
          .then(function (response) {
            if (!response.ok) {
              throw new Error("wasm request failed with " + response.status);
            }
            return response.arrayBuffer();
          })
          .then(function (bytes) {
            return verify(bytes).then(function () {
              // `module_or_path` is the documented wasm-bindgen init shape;
              // passing bytes avoids a second network fetch and keeps the hash
              // pin binding to the bytes that are actually instantiated.
              return glue.default({ module_or_path: new Uint8Array(bytes) }).then(function () {
                return glue;
              });
            });
          });
      })
      .then(function (glue) {
        var abi = glue.entry_abi_version();
        if (abi !== expectedAbi) {
          throw new Error("entry ABI " + abi + " does not match the page ABI " + expectedAbi);
        }
        glue.start();
        for (var index = 0; index < EVENTS.length; index += 1) {
          forward(glue, EVENTS[index]);
        }
        return glue;
      });
  }

  function forward(glue, name) {
    window.addEventListener(name, function () {
      try {
        if (name === "pageshow") {
          // bfcache restore: the entry is already running, `hydrate` is
          // idempotent and keeps a second adoption from starting.
          glue.hydrate();
        }
        glue.on_browser_event(name);
      } catch (error) {
        report(String(error));
      }
    });
  }

  boot().catch(function (error) {
    report(error && error.message ? error.message : String(error));
  });
})();
