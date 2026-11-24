// Shell-origin `/messages` opener (`origin_bridge.md` §1–§3).
//
// This file is served by `social-web-server` with a fixed content hash: the
// page pins it with SRI and `Cache-Control: no-cache`, so the browser never
// reuses bytes that do not match the integrity attribute.
//
// The script owns exactly three things: request a one-time ticket from the
// same-origin shell endpoint with the double-submit CSRF header, hand it to the
// framed messaging origin with the exact `targetOrigin`, and repaint the
// shell-owned status node from the closed chat → shell message set. It keeps
// no token and no chat state, uses no string sinks (`innerHTML`, `eval`,
// `document.write`) and ignores every message whose origin or source is not the
// configured frame.
(() => {
  "use strict";

  const main = document.getElementById("flora-main");
  const frame = document.getElementById("flora-messaging-frame");
  const status = document.getElementById("flora-opener-status");
  if (!main || !frame || !status) return;

  const MAX_MESSAGE_BYTES = 512;
  const TICKET_PATTERN = /^[0-9a-f]{32}$/;
  const TICKET_MAX_AHEAD_SECONDS = 300;
  const SAME_ORIGIN_PATH = /^\/[A-Za-z0-9/_-]{1,128}$/;
  const HEADER_NAME = /^[a-z0-9-]{1,64}$/;

  const READY = "bridge:ready";
  const TICKET = "bridge:ticket";
  const RENEW = "bridge:renew";
  const LOCK = "bridge:lock";
  const CONNECTED = "bridge:connected";
  const FAILED = "bridge:error";

  const CONNECTED_STATE = "connected";
  const ERROR_STATE = "error";

  const messagingOrigin = normalizeOrigin(
    main.getAttribute("data-flora-messaging-origin") || "",
  );
  const ticketPath = main.getAttribute("data-flora-ticket-path") || "";
  const csrfHeader = main.getAttribute("data-flora-csrf-header") || "";
  const csrfToken = main.getAttribute("data-flora-csrf") || "";
  const connectedLabel = main.getAttribute("data-flora-label-connected") || "";
  const errorLabel = main.getAttribute("data-flora-label-error") || "";

  if (
    !messagingOrigin ||
    !SAME_ORIGIN_PATH.test(ticketPath) ||
    !HEADER_NAME.test(csrfHeader) ||
    !csrfToken
  ) {
    setState(ERROR_STATE, errorLabel);
    return;
  }

  let minting = false;

  function normalizeOrigin(value) {
    return String(value).trim().replace(/\/+$/, "").toLowerCase();
  }

  function setState(state, label) {
    main.setAttribute("data-flora-opener", state);
    status.textContent = label;
  }

  function parseMessage(data) {
    if (typeof data !== "string" || data.length > MAX_MESSAGE_BYTES)
      return null;
    let parsed;
    try {
      parsed = JSON.parse(data);
    } catch {
      return null;
    }
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
      return null;
    if (typeof parsed.type !== "string") return null;
    return parsed;
  }

  function isFrameWindow(source) {
    const window = frame.contentWindow;
    return Boolean(window) && Boolean(source) && window === source;
  }

  function validGrant(grant) {
    if (!grant || typeof grant !== "object") return false;
    if (
      typeof grant.ticket !== "string" ||
      !TICKET_PATTERN.test(grant.ticket)
    ) {
      return false;
    }
    if (!Number.isSafeInteger(grant.exp)) return false;
    const now = Math.floor(Date.now() / 1000);
    return grant.exp > now && grant.exp <= now + TICKET_MAX_AHEAD_SECONDS;
  }

  async function mint() {
    if (minting) return null;
    minting = true;
    try {
      const response = await fetch(ticketPath, {
        method: "POST",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { [csrfHeader]: csrfToken },
      });
      if (!response.ok) return null;
      const grant = await response.json();
      return validGrant(grant) ? grant : null;
    } catch {
      return null;
    } finally {
      minting = false;
    }
  }

  async function handTicket() {
    const grant = await mint();
    if (!grant) {
      // The shell could not vouch for this page: lock the surface instead of
      // leaving a token that the chat cannot renew.
      postToFrame(JSON.stringify({ type: LOCK }));
      setState(ERROR_STATE, errorLabel);
      return;
    }
    postToFrame(
      JSON.stringify({ type: TICKET, ticket: grant.ticket, exp: grant.exp }),
    );
  }

  function postToFrame(data) {
    const window = frame.contentWindow;
    if (window) window.postMessage(data, messagingOrigin);
  }

  window.addEventListener("message", (event) => {
    if (normalizeOrigin(event.origin) !== messagingOrigin) return;
    if (!isFrameWindow(event.source)) return;
    const message = parseMessage(event.data);
    if (!message) return;
    if (message.type === READY || message.type === RENEW) {
      // Control messages carry no fields; anything else is not ours.
      if (Object.keys(message).length !== 1) return;
      void handTicket();
      return;
    }
    if (message.type === CONNECTED) {
      setState(CONNECTED_STATE, connectedLabel);
      return;
    }
    if (message.type === FAILED) {
      setState(ERROR_STATE, errorLabel);
    }
  });
})();
