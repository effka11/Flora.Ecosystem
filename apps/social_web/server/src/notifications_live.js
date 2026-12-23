/**
 * `/notifications` live refresh (P6-2m).
 *
 * The shell renders the inbox server-side; the browser edge (`GET /api/events`)
 * only signals that the viewer's inbox moved. On `notification`,
 * `notification_removed` or `resync` this script refetches the shell data plane
 * (`GET /api/notifications`, same-origin cookie) and repaints the list in place.
 *
 * The DOM is built with `createElement`/`textContent` only: the shell CSP
 * requires Trusted Types for `script` and the upstream sentence is user data.
 * The ids and the row attributes below are the contract with the SSR markup.
 */
(function () {
  "use strict";

  var LIST_ID = "flora-notifications-list";
  var EMPTY_ID = "flora-notifications-empty";
  var UNREAD_ID = "flora-notifications-unread";
  var STATUS_ID = "flora-notifications-status";
  var EVENTS_PATH = "/api/events";
  var DATA_PATH = "/api/notifications";
  var REFRESH_DELAY_MS = 150;

  var list = document.getElementById(LIST_ID);
  var empty = document.getElementById(EMPTY_ID);
  var unread = document.getElementById(UNREAD_ID);
  var status = document.getElementById(STATUS_ID);
  if (!list) return;

  var unreadTemplate = unread
    ? unread.getAttribute("data-flora-unread-template") || "{count}"
    : "{count}";
  var errorLabel = list.getAttribute("data-flora-label-error") || "";
  var timer = null;
  var inflight = false;
  var queued = false;

  function schedule() {
    if (timer !== null) return;
    timer = window.setTimeout(function () {
      timer = null;
      refresh();
    }, REFRESH_DELAY_MS);
  }

  function refresh() {
    if (inflight) {
      queued = true;
      return;
    }
    inflight = true;
    window
      .fetch(DATA_PATH, {
        credentials: "same-origin",
        cache: "no-store",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) throw new Error("notifications refresh failed");
        return response.json();
      })
      .then(function (page) {
        if (!page) return;
        render(page);
      })
      .catch(function () {
        showStatus(errorLabel);
      })
      .then(function () {
        inflight = false;
        if (queued) {
          queued = false;
          schedule();
        }
      });
  }

  function render(page) {
    var items = Array.isArray(page.items) ? page.items : [];
    var rows = document.createDocumentFragment();
    var count = 0;
    for (var index = 0; index < items.length; index += 1) {
      var item = items[index];
      if (!item || typeof item.notificationUuid !== "string") continue;
      var isRead = item.isRead === true;
      if (!isRead) count += 1;
      var row = document.createElement("li");
      row.className = "flora-notifications__item";
      row.setAttribute("data-flora-notification", item.notificationUuid);
      row.setAttribute("data-flora-unread", isRead ? "false" : "true");
      var text = document.createElement("p");
      text.className = "flora-post__title";
      text.textContent = typeof item.text === "string" ? item.text : "";
      row.appendChild(text);
      rows.appendChild(row);
    }
    while (list.firstChild) list.removeChild(list.firstChild);
    list.appendChild(rows);
    if (empty) empty.hidden = items.length > 0;
    var total = typeof page.unreadCount === "number" ? page.unreadCount : count;
    if (unread) {
      unread.hidden = total === 0;
      unread.textContent = unreadTemplate.replace("{count}", String(total));
    }
    showStatus("");
  }

  function showStatus(message) {
    if (!status) return;
    status.textContent = message;
    status.hidden = message === "";
  }

  var source = new window.EventSource(EVENTS_PATH);
  source.addEventListener("notification", schedule);
  source.addEventListener("notification_removed", schedule);
  source.addEventListener("resync", schedule);
  window.addEventListener("pagehide", function () {
    source.close();
  });
})();
