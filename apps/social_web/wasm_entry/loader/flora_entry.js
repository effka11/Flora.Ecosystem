/*
 * `social.*` route-group loader (P5-3 / W7b1-hydrated / P4-1b router).
 *
 * First-party classic script, served by the shell from the same hashed build
 * directory as the wasm-bindgen glue and the single route-group `.wasm`.
 * The document emits exactly one `<script src="…" integrity="sha384-…" defer>`
 * tag; this file adds no tag, no inline script and no inline style.
 *
 * Responsibilities, deliberately narrow:
 *   1. pin the wasm bytes to the SHA-256 the server rendered into the tag,
 *   2. instantiate the entry and compare `entry_abi_version`,
 *   3. call `start()` (adopt the SSR `<main>`) and, on bfcache restore, `hydrate()`,
 *   4. forward the closed browser-event set to the entry,
 *   5. navigate same-origin GET links on the client: fetch the target document,
 *      parse it through the named `flora-router` Trusted Types policy (never a
 *      raw HTML string assignment), swap `<main>`, sync the
 *      title/canonical/OG/robots head tags, push history, move focus and let
 *      the entry hydrate the new root,
 *   6. leave `data-flora-hydrated` for tests/telemetry when the entry fails.
 *
 * Links stay real navigations: the router installs only after the entry boots
 * and only when the Trusted Types policy is available; it intercepts plain left
 * clicks only, and any fetch/parse problem falls back to `location.assign`.
 * The policy input is the same-origin SSR document the browser would otherwise
 * navigate to; `DOMParser` never executes it, and only `<main>` is imported.
 * There is no second cache here; `ClientCacheSnapshot` is the only app cache
 * (P6-1) and the browser HTTP cache is untouched.
 */
(function () {
  "use strict";

  var GLUE_FILE = "social_web_wasm_entry.js";
  var WASM_FILE = "social_web_wasm_entry_bg.wasm";
  var HYDRATED_ATTR = "data-flora-hydrated";
  var MAIN_ID = "flora-main";
  var PAYLOAD_ATTR = "data-flora-payload";
  var EVENTS = ["pageshow", "popstate", "online", "offline"];
  var HEAD_SELECTORS = [
    'link[rel="canonical"]',
    'meta[name="description"]',
    'meta[name="robots"]',
    'meta[property="og:url"]',
    'meta[property="og:title"]',
    'meta[property="og:type"]',
    'meta[property="og:description"]',
    'meta[property="og:locale"]',
  ];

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
  var expectedSha = (
    script.getAttribute("data-flora-wasm-sha256") || ""
  ).toLowerCase();
  // One navigation at a time: a newer click aborts the in-flight request and
  // wins the DOM, so a slow response can never overwrite a newer route.
  var navigation = {
    sequence: 0,
    controller: null,
    enabled: false,
    parse: null,
  };

  function report(message) {
    try {
      document.documentElement.setAttribute(HYDRATED_ATTR, "error");
    } catch (error) {
      /* the document element always exists once scripts run */
    }
    console.error("flora-entry-loader: " + message);
  }

  function warn(message) {
    console.warn("flora-entry-loader: " + message);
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
      return Promise.reject(
        new Error("wasm hash pin missing from the loader tag"),
      );
    }
    if (!window.crypto || !window.crypto.subtle) {
      return Promise.reject(
        new Error("WebCrypto is required to verify the wasm hash pin"),
      );
    }
    return window.crypto.subtle
      .digest("SHA-256", bytes)
      .then(function (digest) {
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
              return glue
                .default({ module_or_path: new Uint8Array(bytes) })
                .then(function () {
                  return glue;
                });
            });
          });
      })
      .then(function (glue) {
        var abi = glue.entry_abi_version();
        if (abi !== expectedAbi) {
          throw new Error(
            "entry ABI " + abi + " does not match the page ABI " + expectedAbi,
          );
        }
        glue.start();
        for (var index = 0; index < EVENTS.length; index += 1) {
          forward(glue, EVENTS[index]);
        }
        // The router is an enhancement: it installs only after the entry
        // adopted the page and only when the parser policy exists. Otherwise
        // links keep their server navigations.
        enableRouter(glue);
        return glue;
      });
  }

  function forward(glue, name) {
    window.addEventListener(name, function () {
      try {
        if (name === "pageshow") {
          // bfcache restore: hydration is idempotent per root, so the restored
          // document is not adopted a second time.
          glue.hydrate();
        }
        glue.on_browser_event(name);
      } catch (error) {
        report(String(error));
      }
    });
  }

  // Inert HTML parsing goes through the one policy the CSP allows
  // (`trusted-types flora-router`). Without Trusted Types the platform accepts
  // a plain string; with Trusted Types but no usable policy the router stays
  // off, so a stricter CSP can only degrade to server navigations.
  function createParser() {
    if (!window.trustedTypes) {
      return function (html) {
        return html;
      };
    }
    var policy;
    try {
      policy = window.trustedTypes.createPolicy("flora-router", {
        createHTML: function (html) {
          if (
            html.indexOf("<!DOCTYPE html>") !== 0 ||
            html.indexOf('id="' + MAIN_ID + '"') === -1
          ) {
            throw new Error("unexpected navigation document");
          }
          return html;
        },
      });
    } catch (error) {
      warn("Trusted Types policy flora-router unavailable: " + String(error));
      return null;
    }
    return function (html) {
      return policy.createHTML(html);
    };
  }

  function enableRouter(glue) {
    var parse = createParser();
    if (!parse) return;
    navigation.enabled = true;
    navigation.parse = parse;
    rememberScroll();
    document.addEventListener(
      "click",
      function (event) {
        onClick(event, glue);
      },
      false,
    );
    window.addEventListener(
      "popstate",
      function (event) {
        onPopState(event, glue);
      },
      false,
    );
  }

  function onClick(event, glue) {
    if (!navigation.enabled || event.defaultPrevented || event.button !== 0)
      return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
      return;
    var target = event.target;
    var anchor = target && target.closest ? target.closest("a[href]") : null;
    if (!anchor) return;
    var anchorTarget = anchor.getAttribute("target");
    if (anchorTarget && anchorTarget !== "_self") return;
    if (anchor.hasAttribute("download")) return;
    var rel = (anchor.getAttribute("rel") || "").toLowerCase().split(/\s+/);
    if (rel.indexOf("external") !== -1) return;
    var href = anchor.getAttribute("href");
    // In-page anchors and non-HTTP schemes stay native.
    if (!href || href.charAt(0) === "#") return;
    var url;
    try {
      url = new URL(anchor.href, document.baseURI);
    } catch (error) {
      return;
    }
    if (url.origin !== window.location.origin) return;
    if (url.protocol !== "http:" && url.protocol !== "https:") return;
    if (
      url.pathname === window.location.pathname &&
      url.search === window.location.search
    ) {
      return;
    }
    event.preventDefault();
    navigate(glue, url, { push: true, scrollY: 0 });
  }

  function onPopState(event, glue) {
    if (!navigation.enabled) return;
    var state = event.state;
    var scrollY =
      state && typeof state.scrollY === "number" ? state.scrollY : 0;
    // No app cache: back/forward fetches the document again (P6-1 owns any
    // snapshot/prefetch policy). Only the scroll position comes from history.
    navigate(glue, new URL(window.location.href), {
      push: false,
      scrollY: scrollY,
    });
  }

  function navigate(glue, url, options) {
    var sequence = ++navigation.sequence;
    if (navigation.controller) navigation.controller.abort();
    var controller =
      typeof AbortController === "function" ? new AbortController() : null;
    navigation.controller = controller;
    var target = url.href;
    var request = {
      credentials: "same-origin",
      headers: { Accept: "text/html" },
      redirect: "follow",
    };
    if (controller) request.signal = controller.signal;
    fetch(target, request)
      .then(function (response) {
        var finalUrl = new URL(response.url || target, window.location.href);
        return response.text().then(function (html) {
          return { html: html, finalUrl: finalUrl };
        });
      })
      .then(function (page) {
        if (sequence !== navigation.sequence) return;
        if (page.finalUrl.origin !== window.location.origin) {
          throw fallback(page.finalUrl, "cross-origin redirect");
        }
        var parsed = new DOMParser().parseFromString(
          navigation.parse(page.html),
          "text/html",
        );
        var nextMain = parsed.getElementById(MAIN_ID);
        var currentMain = document.getElementById(MAIN_ID);
        if (!nextMain || !currentMain) {
          throw fallback(page.finalUrl, "document has no #" + MAIN_ID);
        }
        if (!nextMain.hasAttribute(PAYLOAD_ATTR)) {
          throw fallback(
            page.finalUrl,
            "target document carries no hydration payload",
          );
        }
        if (options.push) {
          rememberScroll();
          history.pushState(
            { flora: true, scrollY: 0 },
            "",
            page.finalUrl.href,
          );
        }
        // `importNode` copies the parsed subtree; the live document is never
        // built from a string, so no string-to-DOM sink is involved here.
        currentMain.replaceWith(document.importNode(nextMain, true));
        syncHead(parsed);
        // Focus first (preventScroll), then restore the scroll position: a
        // route transition starts at the top, back/forward at its saved offset.
        var focusTarget = document.getElementById(MAIN_ID);
        if (focusTarget) {
          try {
            focusTarget.focus({ preventScroll: true });
          } catch (error) {
            focusTarget.focus();
          }
        }
        window.scrollTo(0, options.scrollY || 0);
        try {
          // Hydrates the swapped root; the entry owns the adopted/rendered/error
          // marker and the `aria-current` patch on the static header.
          glue.hydrate();
        } catch (error) {
          // The server markup stays readable; the entry reported the mismatch.
          report(String(error));
        }
      })
      .catch(function (error) {
        if (error && error.name === "AbortError") return;
        if (sequence !== navigation.sequence) return;
        var fallbackUrl =
          error && error.fallbackUrl ? error.fallbackUrl : target;
        window.location.assign(fallbackUrl);
      });
  }

  function fallback(url, message) {
    var error = new Error(message);
    error.fallbackUrl = url.href;
    return error;
  }

  function syncHead(source) {
    document.title = source.title;
    var lang = source.documentElement.getAttribute("lang");
    var dir = source.documentElement.getAttribute("dir");
    if (lang) document.documentElement.setAttribute("lang", lang);
    if (dir) document.documentElement.setAttribute("dir", dir);
    for (var index = 0; index < HEAD_SELECTORS.length; index += 1) {
      replaceHead(source, HEAD_SELECTORS[index]);
    }
  }

  function replaceHead(source, selector) {
    var next = source.querySelector(selector);
    var current = document.head.querySelector(selector);
    if (!next) {
      if (current && current.parentNode)
        current.parentNode.removeChild(current);
      return;
    }
    var node = document.importNode(next, true);
    if (current && current.parentNode)
      current.parentNode.replaceChild(node, current);
    else document.head.appendChild(node);
  }

  function rememberScroll() {
    try {
      var state =
        history.state && typeof history.state === "object" ? history.state : {};
      state.flora = true;
      state.scrollY = window.scrollY || window.pageYOffset || 0;
      history.replaceState(state, "");
    } catch (error) {
      /* history may be unavailable in a sandboxed frame */
    }
  }

  boot().catch(function (error) {
    report(error && error.message ? error.message : String(error));
  });
})();
