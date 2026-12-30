// Shell-origin `/messages` opener (`origin_bridge.md` §1–§3).
//
// This file is served by `social-web-server` with a fixed content hash: the
// page pins it with SRI and `Cache-Control: no-cache`, so the browser never
// reuses bytes that do not match the integrity attribute. The page is served
// with `COOP: same-origin-allow-popups`, so the separate-window topology can
// keep its opener reference.
//
// The script owns exactly four things: request a one-time ticket from the
// same-origin shell endpoint with the double-submit CSRF header, hand it to the
// trusted messaging document (the embedded frame or the separate window this
// page opened) with the exact `targetOrigin`, repaint the shell-owned status
// node from the closed chat → shell message set, and switch between the
// embedded frame and the separate window. It keeps no token and no chat state,
// uses no string sinks (`innerHTML`, `eval`, `document.write`), no storage and
// ignores every message whose origin or source is not one of those two windows.
(() => {
  "use strict";

  const main = document.getElementById("flora-main");
  const frame = document.getElementById("flora-messaging-frame");
  const status = document.getElementById("flora-opener-status");
  const popupButton = document.getElementById("flora-messaging-popup");
  const popupNote = document.getElementById("flora-messaging-popup-note");
  if (!main || !frame || !status || !popupButton || !popupNote) return;

  const MAX_MESSAGE_BYTES = 512;
  const TICKET_PATTERN = /^[0-9a-f]{32}$/;
  const USER_PATTERN =
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
  const TICKET_MAX_AHEAD_SECONDS = 300;
  const SAME_ORIGIN_PATH = /^\/[A-Za-z0-9/_-]{1,128}$/;
  const HEADER_NAME = /^[a-z0-9-]{1,64}$/;
  const POPUP_NAME = "flora-messaging";
  const POPUP_FEATURES = "popup=yes,width=1100,height=820";
  const POPUP_CHECK_MS = 1000;

  const READY = "bridge:ready";
  const TICKET = "bridge:ticket";
  const RENEW = "bridge:renew";
  const LOCK = "bridge:lock";
  const CONNECTED = "bridge:connected";
  const FAILED = "bridge:error";
  // Chat → shell modal visibility: the shell dims its sidebar while the chat
  // unlock modal covers the frame (Next modal backdrop covers the viewport).
  const CHAT_MODAL = "chat:modal";
  // Chat → shell acks (`origin_bridge.md` §5): the lock/logout reached the chat.
  const LOCKED = "bridge:locked";
  const LOGGED_OUT = "bridge:logged-out";
  const LOCK_ATTEMPTS = 3;
  const LOCK_RETRY_MS = 2000;

  const WAITING_STATE = "waiting";
  const POPUP_STATE = "popup";
  const CONNECTED_STATE = "connected";
  const ERROR_STATE = "error";

  const messagingOrigin = normalizeOrigin(
    main.getAttribute("data-flora-messaging-origin") || "",
  );
  const ticketPath = main.getAttribute("data-flora-ticket-path") || "";
  const csrfHeader = main.getAttribute("data-flora-csrf-header") || "";
  const csrfToken = main.getAttribute("data-flora-csrf") || "";
  // Signed-in account id: a local E2E key-namespace hint for the chat, never a
  // capability. The ticket is omitted when the shell cannot name the account.
  const userUuid = (main.getAttribute("data-flora-user") || "").toLowerCase();
  const hasUser = USER_PATTERN.test(userUuid);
  const connectedLabel = main.getAttribute("data-flora-label-connected") || "";
  const errorLabel = main.getAttribute("data-flora-label-error") || "";
  const popupLabel =
    popupNote.getAttribute("data-flora-label-popup-note") || "";
  const blockedLabel =
    popupNote.getAttribute("data-flora-label-popup-blocked") || "";
  // The initial server-rendered status is the waiting label; the popup switch
  // repaints the same node without a second contract attribute.
  const waitingLabel = (status.textContent || "").trim();

  let frameUrl = "";
  try {
    const candidate = new URL(
      frame.getAttribute("src") || "",
      document.baseURI,
    );
    if (candidate.origin === messagingOrigin) frameUrl = candidate.href;
  } catch {
    frameUrl = "";
  }

  if (
    !messagingOrigin ||
    !frameUrl ||
    !SAME_ORIGIN_PATH.test(ticketPath) ||
    !HEADER_NAME.test(csrfHeader) ||
    !csrfToken ||
    !popupLabel ||
    !blockedLabel
  ) {
    setState(ERROR_STATE, errorLabel);
    return;
  }

  let mintChain = Promise.resolve();
  let popup = null;
  let popupWatch = 0;
  // The embedded document is detached while the separate window owns the chat;
  // a late ticket/lock must not be posted into its about:blank replacement.
  let frameLive = true;
  // After a lock/logout ack or a mint failure the shell stops vouching for this
  // page: no further ticket is minted until the page is reloaded.
  let sealed = false;
  let lockTimer = 0;
  let lockAttempts = 0;

  function normalizeOrigin(value) {
    return String(value).trim().replace(/\/+$/, "").toLowerCase();
  }

  function setState(state, label) {
    main.setAttribute("data-flora-opener", state);
    status.textContent = label;
  }

  function isWindow(windowProxy, source) {
    return Boolean(windowProxy) && Boolean(source) && windowProxy === source;
  }

  function isTrustedSource(source) {
    return isWindow(frame.contentWindow, source) || isWindow(popup, source);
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
    }
  }

  // Mints run one after another: tickets are single-use, so two peers must never
  // share a grant, and a renewal that arrives while another mint is in flight
  // must not turn into a spurious lock.
  function handTicket(target) {
    if (sealed) return;
    mintChain = mintChain.then(() => deliverTicket(target));
  }

  async function deliverTicket(target) {
    if (sealed) return;
    const grant = await mint();
    if (!grant) {
      // The shell could not vouch for this page: lock every surface instead of
      // leaving a token that the chat cannot renew.
      setState(ERROR_STATE, errorLabel);
      requestLock();
      return;
    }
    post(
      target,
      JSON.stringify(
        hasUser
          ? { type: TICKET, ticket: grant.ticket, exp: grant.exp, userUuid }
          : { type: TICKET, ticket: grant.ticket, exp: grant.exp },
      ),
    );
  }

  // Lock is acknowledged by the chat (`bridge:locked`); until the ack arrives the
  // shell repeats it a bounded number of times instead of assuming delivery.
  function requestLock() {
    if (sealed || lockTimer) return;
    lockAttempts = 0;
    sendLock();
  }

  function sendLock() {
    lockAttempts += 1;
    postAll(JSON.stringify({ type: LOCK }));
    if (lockAttempts >= LOCK_ATTEMPTS) {
      setState(ERROR_STATE, errorLabel);
      return;
    }
    lockTimer = window.setTimeout(() => {
      lockTimer = 0;
      sendLock();
    }, LOCK_RETRY_MS);
  }

  function lockAcknowledged() {
    if (lockTimer) {
      window.clearTimeout(lockTimer);
      lockTimer = 0;
    }
    setState(ERROR_STATE, errorLabel);
  }

  function post(target, data) {
    if (!frameLive && isWindow(frame.contentWindow, target)) return;
    if (target && !target.closed && typeof target.postMessage === "function") {
      try {
        target.postMessage(data, messagingOrigin);
      } catch {
        // The peer navigated away between the handshake and the reply.
      }
    }
  }

  function postAll(data) {
    post(frame.contentWindow, data);
    post(popup, data);
  }

  function openPopup() {
    // A second click focuses the window this page already opened instead of
    // restarting the handshake.
    if (popup && !popup.closed) {
      popup.focus();
      return;
    }
    // Opening a chat surface is an explicit user action: it may start a fresh
    // handshake even after a lock ack sealed the previous one.
    sealed = false;
    document.body.classList.remove("flora-chat-modal-open");
    const opened = window.open(frameUrl, POPUP_NAME, POPUP_FEATURES);
    if (!opened) {
      popupNote.textContent = blockedLabel;
      popupNote.hidden = false;
      return;
    }
    popup = opened;
    popupNote.textContent = popupLabel;
    popupNote.hidden = false;
    // One chat surface at a time: the embedded document is detached so two
    // windows never hold a bridge token for the same page.
    frameLive = false;
    frame.hidden = true;
    frame.removeAttribute("src");
    setState(POPUP_STATE, waitingLabel);
    if (!popupWatch) {
      popupWatch = window.setInterval(() => {
        if (popup && !popup.closed) return;
        closePopupSurface();
      }, POPUP_CHECK_MS);
    }
  }

  // The user closed the separate window: bring the embedded surface back. It is
  // a fresh document, so the chat starts its handshake from scratch.
  function closePopupSurface() {
    if (popupWatch) {
      window.clearInterval(popupWatch);
      popupWatch = 0;
    }
    popup = null;
    popupNote.textContent = "";
    popupNote.hidden = true;
    document.body.classList.remove("flora-chat-modal-open");
    frame.hidden = false;
    sealed = false;
    if (!frame.getAttribute("src")) frame.setAttribute("src", frameUrl);
    frameLive = true;
    setState(WAITING_STATE, waitingLabel);
  }

  popupButton.addEventListener("click", (event) => {
    event.preventDefault();
    openPopup();
  });
  popupButton.hidden = false;

  window.addEventListener("message", (event) => {
    if (normalizeOrigin(event.origin) !== messagingOrigin) return;
    if (!isTrustedSource(event.source)) return;
    const message = parseMessage(event.data);
    if (!message) return;
    if (message.type === READY || message.type === RENEW) {
      // Control messages carry no fields; anything else is not ours.
      if (Object.keys(message).length !== 1) return;
      handTicket(event.source);
      return;
    }
    if (message.type === CONNECTED) {
      setState(CONNECTED_STATE, connectedLabel);
      return;
    }
    if (message.type === FAILED) {
      setState(ERROR_STATE, errorLabel);
      return;
    }
    if (message.type === CHAT_MODAL) {
      if (
        Object.keys(message).length !== 2 ||
        typeof message.open !== "boolean"
      )
        return;
      document.body.classList.toggle("flora-chat-modal-open", message.open);
      return;
    }
    if (message.type === LOCKED || message.type === LOGGED_OUT) {
      // Acks carry no fields; a payload is not the closed message.
      if (Object.keys(message).length !== 1) return;
      sealed = true;
      lockAcknowledged();
    }
  });
})();
