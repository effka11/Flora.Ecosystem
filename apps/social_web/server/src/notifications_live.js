/**
 * Shell live plane: `/notifications` inbox refresh and actions (P6-2m) plus the
 * sidebar unread badges on every signed-in dashboard page.
 *
 * The shell renders both surfaces server-side; the browser edge
 * (`GET /api/events`) only signals that the viewer's data moved. On
 * `notification`, `notification_removed` or `resync` this script refetches the
 * shell data plane (`GET /api/notifications`, same-origin cookie) and repaints
 * the list in place. Tabs (`category`) and the search field narrow the refetch;
 * a row click marks one row read, the clear button deletes the inbox and the
 * first load marks the inbox read, matching the Next page's open-inbox
 * semantics. Mutations are same-origin POST/DELETE carrying the session-bound
 * double-submit CSRF header taken from `data-flora-csrf`.
 *
 * On `notification`, `notification_removed`, `resync`, `message`, `read` and
 * `connected` it refetches `GET /api/unread` and repaints the sidebar badges,
 * with a slow periodic resync matching the Next dashboard.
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
  var READ_ALL_PATH = "/api/notifications/read-all";
  var CLEAR_ALL_PATH = "/api/notifications/all";
  var UNREAD_PATH = "/api/unread";
  var BADGE_ATTR = "data-flora-nav-badge";
  var ICON_ATTR = "data-flora-nav-icon";
  var CSRF_ATTR = "data-flora-csrf";
  var CSRF_HEADER = "x-flora-csrf";
  var TAB_ATTR = "data-flora-tab";
  var CREATED_AT_ATTR = "data-flora-created-at";
  var TAB_STORAGE_KEY = "flora.notifications.activeTab";
  var REFRESH_DELAY_MS = 150;
  var SEARCH_DELAY_MS = 250;
  var BADGE_REFRESH_MS = 120000;
  var SVG_NS = "http://www.w3.org/2000/svg";
  var EMPTY_SEARCH = "Ничего не найдено. Измените запрос в поиске.";
  var EMPTY_SOCIAL =
    "Пока нет социальных уведомлений. Подпишитесь на людей во вкладке «Люди».";
  var EMPTY_DEVELOPER =
    "Пока нет уведомлений от разработчика. Здесь будут новости и обновления Flora.";
  var CLEAR_CONFIRM = "Удалить все уведомления? Это действие нельзя отменить.";
  var ICON_PATHS = {
    like: "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z",
    reply:
      "M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1.5-1.4-3-1.9-4.3-1.9-1.1 0-2 .2-2.7.6V17c-1.2-.8-2.5-1.2-3.8-1.2-3.4 0-6.2 2.8-6.2 6.2 0 1.2.3 2.3.9 3.3L5 17.4c-.6-1.1-.9-2.3-.9-3.6 0-4 3.2-7.2 7.2-7.2 1.9 0 3.6.7 4.9 1.9l.9-.9z",
    developer:
      "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2v1.93zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39z",
    default:
      "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z",
  };

  function kindFor(type) {
    if (type === "like") return "like";
    if (type === "reply" || type === "follow") return "reply";
    if (type === "developer") return "developer";
    return "default";
  }

  function formatTimeAgo(iso) {
    if (typeof iso !== "string") return "";
    var t = Date.parse(iso);
    if (Number.isNaN(t)) return "";
    var mins = Math.floor((Date.now() - t) / 60000);
    if (mins < 1) return "сейчас";
    if (mins < 60) return mins + " мин назад";
    var hrs = Math.floor(mins / 60);
    if (hrs < 24) return hrs + " ч назад";
    var days = Math.floor(hrs / 24);
    if (days === 1) return "вчера";
    if (days < 7) return days + " д назад";
    return new Date(t).toLocaleDateString("ru-RU", {
      day: "numeric",
      month: "short",
    });
  }

  function buildIcon(kind) {
    var icon = document.createElement("span");
    icon.className =
      "flora-notifications__icon flora-notifications__icon--" + kind;
    icon.setAttribute("aria-hidden", "true");
    var svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("fill", "currentColor");
    svg.setAttribute("aria-hidden", "true");
    var path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", ICON_PATHS[kind] || ICON_PATHS.default);
    svg.appendChild(path);
    icon.appendChild(svg);
    return icon;
  }

  var list = document.getElementById(LIST_ID);
  var empty = document.getElementById(EMPTY_ID);
  var unread = document.getElementById(UNREAD_ID);
  var status = document.getElementById(STATUS_ID);
  var badgeWraps = {
    messages: document.querySelector("[" + ICON_ATTR + '="messages"]'),
    notifications: document.querySelector(
      "[" + ICON_ATTR + '="notifications"]',
    ),
  };
  var hasBadges = !!(badgeWraps.messages || badgeWraps.notifications);
  if (!list && !hasBadges) return;

  var csrfToken = list ? list.getAttribute(CSRF_ATTR) || "" : "";
  var searchInput = list
    ? document.querySelector(".flora-notifications__searchInput")
    : null;
  var tabElements = list ? document.querySelectorAll("[" + TAB_ATTR + "]") : [];
  var indicator = list
    ? document.querySelector(".flora-notifications__tabIndicator")
    : null;
  var clearButton = list
    ? document.querySelector(".flora-notifications__clearBtn")
    : null;
  var unreadTemplate = unread
    ? unread.getAttribute("data-flora-unread-template") || "{count}"
    : "{count}";
  var errorLabel = list
    ? list.getAttribute("data-flora-label-error") || ""
    : "";
  var emptyDefault = empty ? empty.textContent || "" : "";
  var activeTab = 0;
  var searchValue = "";
  var unreadTotal = 0;
  var searchTimer = null;
  var initialMarkDone = false;
  var timer = null;
  var inflight = false;
  var queued = false;
  var badgeTimer = null;
  var badgeInflight = false;
  var badgeQueued = false;

  function categoryForTab(index) {
    if (index === 1) return "social";
    if (index === 2) return "developer";
    return "all";
  }

  function withQuery(path) {
    var params = [];
    var category = categoryForTab(activeTab);
    if (category !== "all") {
      params.push("category=" + encodeURIComponent(category));
    }
    var search = searchValue.trim();
    if (search !== "") {
      params.push("search=" + encodeURIComponent(search));
    }
    return params.length > 0 ? path + "?" + params.join("&") : path;
  }

  function schedule() {
    if (!list) return;
    if (timer !== null) return;
    timer = window.setTimeout(function () {
      timer = null;
      refresh();
    }, REFRESH_DELAY_MS);
  }

  function refresh() {
    if (!list) return;
    if (inflight) {
      queued = true;
      return;
    }
    inflight = true;
    window
      .fetch(withQuery(DATA_PATH), {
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

  function mutate(path, method) {
    var headers = { accept: "application/json" };
    if (csrfToken) headers[CSRF_HEADER] = csrfToken;
    return window
      .fetch(path, {
        method: method,
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: headers,
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return false;
        }
        if (!response.ok) throw new Error("notifications mutation failed");
        return true;
      });
  }

  function emptyMessage() {
    if (searchValue.trim() !== "") return EMPTY_SEARCH;
    var category = categoryForTab(activeTab);
    if (category === "social") return EMPTY_SOCIAL;
    if (category === "developer") return EMPTY_DEVELOPER;
    return emptyDefault;
  }

  function applyUnread(total) {
    if (unread) {
      unread.hidden = total === 0;
      unread.textContent = unreadTemplate.replace("{count}", String(total));
    }
    setBadge("notifications", total);
  }

  function render(page) {
    if (!list) return;
    var items = Array.isArray(page.items) ? page.items : [];
    var rows = document.createDocumentFragment();
    var count = 0;
    for (var index = 0; index < items.length; index += 1) {
      var item = items[index];
      if (!item || typeof item.notificationUuid !== "string") continue;
      var isRead = item.isRead === true;
      if (!isRead) count += 1;
      var kind = kindFor(typeof item.type === "string" ? item.type : "");
      var createdAt = typeof item.createdAt === "string" ? item.createdAt : "";
      var row = document.createElement("li");
      row.className =
        "flora-notifications__item flora-trellis-web-notifications-notification";
      row.setAttribute("data-flora-notification", item.notificationUuid);
      row.setAttribute("data-flora-unread", isRead ? "false" : "true");
      if (createdAt !== "") row.setAttribute(CREATED_AT_ATTR, createdAt);
      row.appendChild(buildIcon(kind));
      var body = document.createElement("div");
      body.className = "flora-notifications__body";
      var text = document.createElement("p");
      text.className = "flora-notifications__text";
      text.textContent = typeof item.text === "string" ? item.text : "";
      body.appendChild(text);
      var time = document.createElement("span");
      time.className = "flora-notifications__time";
      time.textContent = formatTimeAgo(createdAt);
      body.appendChild(time);
      row.appendChild(body);
      rows.appendChild(row);
    }
    while (list.firstChild) list.removeChild(list.firstChild);
    list.appendChild(rows);
    if (empty) {
      empty.textContent = emptyMessage();
      empty.hidden = items.length > 0;
    }
    var total = typeof page.unreadCount === "number" ? page.unreadCount : count;
    unreadTotal = total;
    applyUnread(total);
    showStatus("");
  }

  function showStatus(message) {
    if (!status) return;
    status.textContent = message;
    status.hidden = message === "";
  }

  function syncTabs() {
    for (var index = 0; index < tabElements.length; index += 1) {
      var tab = tabElements[index];
      var active = index === activeTab;
      if (tab.classList) {
        tab.classList.toggle("flora-notifications__tab--active", active);
      }
      tab.setAttribute("aria-pressed", active ? "true" : "false");
    }
  }

  function syncIndicator() {
    if (!indicator) return;
    var active = tabElements[activeTab];
    if (!active) return;
    try {
      indicator.style.left = active.offsetLeft + "px";
      indicator.style.width = active.offsetWidth + "px";
    } catch (e) {
      /* a static indicator is the no-style fallback */
    }
  }

  function fillSsrTimes() {
    if (!list) return;
    var rows = list.querySelectorAll("li[" + CREATED_AT_ATTR + "]");
    for (var index = 0; index < rows.length; index += 1) {
      var row = rows[index];
      var time = row.querySelector(".flora-notifications__time");
      if (time && time.textContent === "") {
        time.textContent = formatTimeAgo(row.getAttribute(CREATED_AT_ATTR));
      }
    }
  }

  function restoreTab() {
    try {
      var saved = window.localStorage.getItem(TAB_STORAGE_KEY);
      if (saved === "0" || saved === "1" || saved === "2") {
        activeTab = Number(saved);
      }
    } catch (e) {
      /* storage can be unavailable; the all tab stays active */
    }
    if (searchInput) searchValue = searchInput.value || "";
    syncTabs();
    syncIndicator();
  }

  function markRowRead(row, uuid) {
    if (row.getAttribute("data-flora-unread") !== "true") return;
    row.setAttribute("data-flora-unread", "false");
    if (unreadTotal > 0) {
      unreadTotal -= 1;
      applyUnread(unreadTotal);
    }
    mutate("/api/notifications/" + encodeURIComponent(uuid) + "/read", "POST")
      .then(function (ok) {
        if (ok) scheduleBadges();
      })
      .catch(function () {
        showStatus(errorLabel);
        schedule();
      });
  }

  function bindTab(index) {
    var tab = tabElements[index];
    if (!tab) return;
    tab.addEventListener("click", function () {
      if (index === activeTab) return;
      activeTab = index;
      try {
        window.localStorage.setItem(TAB_STORAGE_KEY, String(index));
      } catch (e) {
        /* storage is a preference, not a requirement */
      }
      syncTabs();
      syncIndicator();
      refresh();
    });
  }

  function bindList() {
    if (!list) return;
    list.addEventListener("click", function (event) {
      var target = event.target;
      var row =
        target && target.closest
          ? target.closest("li[data-flora-notification]")
          : null;
      if (!row || !list.contains(row)) return;
      markRowRead(row, row.getAttribute("data-flora-notification"));
    });
    if (searchInput) {
      searchInput.addEventListener("input", function () {
        if (searchTimer !== null) window.clearTimeout(searchTimer);
        searchTimer = window.setTimeout(function () {
          searchTimer = null;
          searchValue = searchInput.value || "";
          refresh();
        }, SEARCH_DELAY_MS);
      });
    }
    for (var index = 0; index < tabElements.length; index += 1) {
      bindTab(index);
    }
    if (clearButton) {
      clearButton.addEventListener("click", function () {
        if (clearButton.disabled) return;
        if (!window.confirm(CLEAR_CONFIRM)) return;
        clearButton.disabled = true;
        mutate(CLEAR_ALL_PATH, "DELETE")
          .then(function (ok) {
            if (!ok) return;
            render({ items: [], unreadCount: 0 });
            refreshBadges();
          })
          .catch(function () {
            showStatus(errorLabel);
            schedule();
          })
          .then(function () {
            clearButton.disabled = false;
          });
      });
    }
  }

  function initialLoad() {
    if (!list) return;
    var hasUnread =
      (unread && unread.hidden === false) ||
      !!list.querySelector('[data-flora-unread="true"]');
    if (initialMarkDone || !hasUnread) {
      refresh();
      return;
    }
    initialMarkDone = true;
    mutate(READ_ALL_PATH, "POST")
      .then(function (ok) {
        if (ok) refresh();
      })
      .catch(function () {
        refresh();
      });
  }

  function badgeLabel(count) {
    if (typeof count !== "number" || !isFinite(count) || count <= 0) return "";
    if (count > 99) return "99+";
    return String(Math.floor(count));
  }

  function setBadge(kind, count) {
    var wrap = badgeWraps[kind];
    if (!wrap) return;
    var label = badgeLabel(count);
    var badge = wrap.querySelector("[" + BADGE_ATTR + '="' + kind + '"]');
    if (label === "") {
      if (badge && badge.remove) badge.remove();
      return;
    }
    if (!badge) {
      badge = document.createElement("span");
      badge.className = "flora-dash-nav__badge";
      badge.setAttribute(BADGE_ATTR, kind);
      wrap.appendChild(badge);
    }
    badge.textContent = label;
    badge.setAttribute(
      "aria-label",
      "Непрочитанных: " + String(Math.floor(count)),
    );
  }

  function scheduleBadges() {
    if (!hasBadges) return;
    if (badgeTimer !== null) return;
    badgeTimer = window.setTimeout(function () {
      badgeTimer = null;
      refreshBadges();
    }, REFRESH_DELAY_MS);
  }

  function refreshBadges() {
    if (!hasBadges) return;
    if (badgeInflight) {
      badgeQueued = true;
      return;
    }
    badgeInflight = true;
    window
      .fetch(UNREAD_PATH, {
        credentials: "same-origin",
        cache: "no-store",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          setBadge("messages", 0);
          setBadge("notifications", 0);
          return null;
        }
        if (!response.ok) throw new Error("unread refresh failed");
        return response.json();
      })
      .then(function (counts) {
        if (!counts) return;
        setBadge("messages", counts.messages);
        setBadge("notifications", counts.notifications);
      })
      .catch(function () {})
      .then(function () {
        badgeInflight = false;
        if (badgeQueued) {
          badgeQueued = false;
          scheduleBadges();
        }
      });
  }

  function sendPeopleRequest(method, path, payload, csrf) {
    if (!csrf) return Promise.resolve(false);
    var headers = {
      accept: "application/json",
      "x-flora-csrf": csrf,
    };
    var init = {
      method: method,
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: headers,
    };
    if (payload !== null && payload !== undefined) {
      headers["content-type"] = "application/json";
      init.body = JSON.stringify(payload);
    }
    return window
      .fetch(path, init)
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return false;
        }
        return response.ok;
      })
      .catch(function () {
        return false;
      });
  }

  function sendPeopleAction(path, payload, csrf) {
    return sendPeopleRequest("POST", path, payload, csrf);
  }

  function pollVideoStatus(postUuid, attempt) {
    if (attempt >= 150) return;
    window.setTimeout(function () {
      window
        .fetch("/api/posts/" + encodeURIComponent(postUuid) + "/video/status", {
          credentials: "same-origin",
          cache: "no-store",
          redirect: "error",
          headers: { accept: "application/json" },
        })
        .then(function (response) {
          if (response.status === 401) {
            window.location.replace("/login");
            return;
          }
          if (response.status === 404) return;
          if (!response.ok) {
            pollVideoStatus(postUuid, attempt + 1);
            return;
          }
          return response
            .json()
            .then(function (payload) {
              var status = payload && payload.status;
              if (status === "ready" || status === "failed") {
                window.location.reload();
                return;
              }
              pollVideoStatus(postUuid, attempt + 1);
            })
            .catch(function () {
              pollVideoStatus(postUuid, attempt + 1);
            });
        })
        .catch(function () {
          pollVideoStatus(postUuid, attempt + 1);
        });
    }, 4000);
  }

  function bindVideoStatusPolling() {
    var nodes = document.querySelectorAll("[data-flora-video-poll]");
    for (var i = 0; i < nodes.length; i += 1) {
      var postUuid = nodes[i].getAttribute("data-flora-video-poll") || "";
      if (!postUuid) continue;
      pollVideoStatus(postUuid, 0);
    }
  }

  function commentNode(tag, className, text) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = text;
    return node;
  }

  function clearNode(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  function commentRequest(method, path, payload, csrf) {
    if (!csrf) return Promise.resolve(null);
    var headers = {
      accept: "application/json",
      "x-flora-csrf": csrf,
    };
    var init = {
      method: method,
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: headers,
    };
    if (payload !== null && payload !== undefined) {
      headers["content-type"] = "application/json";
      init.body = JSON.stringify(payload);
    }
    return window
      .fetch(path, init)
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return null;
        if (response.status === 204) return {};
        return response.json().catch(function () {
          return {};
        });
      })
      .catch(function () {
        return null;
      });
  }

  function commentsStateFor(node) {
    if (!node || !node.closest) return null;
    var region = node.closest("[data-flora-comments-region]");
    if (!region) return null;
    return region.__floraComments || null;
  }

  function commentsBasePath(state) {
    return "/api/posts/" + encodeURIComponent(state.postUuid) + "/comments";
  }

  function adjustPostCommentCount(state, delta) {
    if (!state.button || !delta) return;
    var count = state.button.querySelector("[data-flora-mono-text]");
    if (!count) return;
    var current = parseInt(count.textContent || "0", 10);
    if (isNaN(current)) return;
    count.textContent = String(Math.max(0, current + delta));
  }

  function setCommentsStatus(state, text) {
    if (!state.status) return;
    state.status.textContent = text || "";
    state.status.hidden = !text;
  }

  function ensureCommentsShell(state) {
    if (state.section) return;
    clearNode(state.region);
    var section = commentNode("section", "flora-comments");
    section.setAttribute("aria-label", "Комментарии к посту");

    var status = commentNode("p", "flora-comments__status");
    status.setAttribute("aria-live", "polite");
    status.hidden = true;
    section.appendChild(status);

    var list = commentNode("ul", "flora-comments__list");
    section.appendChild(list);

    var composer = commentNode("div", "flora-comments__composer");
    var hint = commentNode("p", "flora-comments__reply-hint");
    hint.hidden = true;
    hint.appendChild(
      commentNode("span", "flora-comments__reply-hint-text", ""),
    );
    var cancel = commentNode(
      "button",
      "flora-comments__reply-cancel",
      "Отмена",
    );
    cancel.setAttribute("type", "button");
    cancel.setAttribute("data-flora-comment-reply-cancel", "true");
    hint.appendChild(cancel);
    composer.appendChild(hint);

    var input = commentNode("textarea", "flora-comments__input");
    input.setAttribute("maxlength", "1000");
    input.setAttribute("rows", "1");
    input.setAttribute("placeholder", "Написать комментарий…");
    input.setAttribute("aria-label", "Текст комментария");
    composer.appendChild(input);

    var send = commentNode("button", "flora-comments__send", "Отправить");
    send.setAttribute("type", "button");
    send.setAttribute("data-flora-comment-send", "true");
    composer.appendChild(send);

    var error = commentNode("p", "flora-comments__composer-error");
    error.setAttribute("role", "alert");
    composer.appendChild(error);

    section.appendChild(composer);
    state.region.appendChild(section);

    state.section = section;
    state.status = status;
    state.list = list;
    state.hint = hint;
    state.input = input;
    state.send = send;
    state.composerError = error;

    input.addEventListener("keydown", function (event) {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        submitComment(state);
      }
    });
  }

  function setReplyTarget(state, rootUuid, username) {
    state.replyTo = { uuid: rootUuid, username: username || "" };
    if (state.hint) {
      var hintText = state.hint.querySelector(
        ".flora-comments__reply-hint-text",
      );
      if (hintText) {
        hintText.textContent = username
          ? "Ответ пользователю @" + username
          : "Ответ на комментарий";
      }
      state.hint.hidden = false;
    }
    if (state.input) {
      state.input.setAttribute("placeholder", "Написать ответ…");
      state.input.focus();
    }
  }

  function clearReplyTarget(state) {
    state.replyTo = null;
    if (state.hint) state.hint.hidden = true;
    if (state.input)
      state.input.setAttribute("placeholder", "Написать комментарий…");
  }

  function paintCommentLike(button, liked, count) {
    button.setAttribute("aria-pressed", liked ? "true" : "false");
    button.setAttribute(
      "aria-label",
      liked ? "Убрать лайк" : "Лайкнуть комментарий",
    );
    button.className = liked
      ? "flora-comments__like flora-comments__like--on"
      : "flora-comments__like";
    var heart = button.querySelector(".flora-comments__heart");
    if (heart) heart.textContent = liked ? "♥" : "♡";
    var countNode = button.querySelector(".flora-comments__like-count");
    if (countNode) countNode.textContent = String(Math.max(0, count));
  }

  function buildCommentCard(state, comment, isReply) {
    var uuid = comment.commentUuid || "";
    var li = commentNode(
      "li",
      isReply
        ? "flora-comments__item flora-comments__item--reply"
        : "flora-comments__item",
    );
    if (uuid) li.setAttribute("data-flora-comment", uuid);

    var head = commentNode("div", "flora-comments__meta");
    var username = (comment.authorUsername || "").trim().replace(/^@/, "");
    var displayName = (comment.authorDisplayName || "").trim() || username;
    if (username) {
      var link = commentNode("a", "flora-comments__author-link");
      link.setAttribute("href", "/profile/" + encodeURIComponent(username));
      link.appendChild(
        commentNode("span", "flora-comments__author", displayName),
      );
      link.appendChild(
        commentNode("span", "flora-comments__handle", "@" + username),
      );
      head.appendChild(link);
    } else {
      head.appendChild(
        commentNode(
          "span",
          "flora-comments__author",
          displayName || "Пользователь",
        ),
      );
    }
    if (
      state.viewer &&
      username &&
      username.toLowerCase() === state.viewer &&
      uuid
    ) {
      var remove = commentNode("button", "flora-comments__delete", "Удалить");
      remove.setAttribute("type", "button");
      remove.setAttribute("data-flora-comment-delete", uuid);
      remove.setAttribute("data-flora-csrf", state.csrf);
      head.appendChild(remove);
    }
    li.appendChild(head);

    li.appendChild(
      commentNode("p", "flora-comments__body", comment.content || ""),
    );

    var actions = commentNode("div", "flora-comments__actions");
    var likeState = state.likes[uuid] || {
      count: typeof comment.likesCount === "number" ? comment.likesCount : 0,
      liked: comment.liked === true,
    };
    state.likes[uuid] = likeState;
    var like = commentNode(
      "button",
      likeState.liked
        ? "flora-comments__like flora-comments__like--on"
        : "flora-comments__like",
    );
    like.setAttribute("type", "button");
    like.setAttribute("data-flora-comment-like", uuid);
    like.setAttribute("aria-pressed", likeState.liked ? "true" : "false");
    like.setAttribute(
      "aria-label",
      likeState.liked ? "Убрать лайк" : "Лайкнуть комментарий",
    );
    like.appendChild(
      commentNode("span", "flora-comments__heart", likeState.liked ? "♥" : "♡"),
    );
    like.appendChild(
      commentNode(
        "span",
        "flora-comments__like-count",
        String(likeState.count),
      ),
    );
    actions.appendChild(like);

    var reply = commentNode("button", "flora-comments__reply", "Ответить");
    reply.setAttribute("type", "button");
    reply.setAttribute("data-flora-comment-reply", uuid);
    reply.setAttribute("data-flora-comment-reply-user", username);
    reply.setAttribute(
      "data-flora-comment-root",
      isReply ? state.rootOf[uuid] || uuid : uuid,
    );
    actions.appendChild(reply);

    if (!isReply) {
      var included = Array.isArray(comment.replies)
        ? comment.replies.length
        : 0;
      var replyCount = Math.max(
        typeof comment.repliesCount === "number" ? comment.repliesCount : 0,
        included,
      );
      var repliesToggle = commentNode(
        "button",
        "flora-comments__replies-toggle",
        "Ответы " + String(replyCount),
      );
      repliesToggle.setAttribute("type", "button");
      repliesToggle.setAttribute("data-flora-comment-replies", uuid);
      repliesToggle.setAttribute("aria-expanded", "false");
      actions.appendChild(repliesToggle);
    }

    var time = commentNode(
      "time",
      "flora-comments__time",
      formatTimeAgo(comment.createdAt || ""),
    );
    if (comment.createdAt) time.setAttribute("datetime", comment.createdAt);
    actions.appendChild(time);
    li.appendChild(actions);

    if (!isReply && uuid) {
      var panel = commentNode("div", "flora-comments__replies-panel");
      panel.hidden = true;
      panel.setAttribute("data-flora-comment-replies-panel", uuid);
      li.appendChild(panel);
      state.panels[uuid] = panel;
    }
    return li;
  }

  function renderComments(state) {
    ensureCommentsShell(state);
    clearNode(state.list);
    state.panels = {};
    state.replyViews = {};
    state.byUuid = {};
    state.rootOf = {};
    if (!state.items.length) {
      setCommentsStatus(state, "Пока нет комментариев. Напишите первым.");
      return;
    }
    setCommentsStatus(state, "");
    for (var i = 0; i < state.items.length; i += 1) {
      var comment = state.items[i] || {};
      var uuid = comment.commentUuid || "";
      if (uuid) state.byUuid[uuid] = comment;
      state.list.appendChild(buildCommentCard(state, comment, false));
      var replies = Array.isArray(comment.replies) ? comment.replies : [];
      for (var r = 0; r < replies.length; r += 1) {
        var reply = replies[r] || {};
        if (reply.commentUuid) {
          state.byUuid[reply.commentUuid] = reply;
          state.rootOf[reply.commentUuid] = uuid;
        }
      }
    }
  }

  function loadComments(state) {
    if (state.loading) return;
    state.loading = true;
    ensureCommentsShell(state);
    setCommentsStatus(state, "Загрузка комментариев…");
    window
      .fetch(commentsBasePath(state) + "?skip=0&take=50&includeReplies=true", {
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (response.status === 404) {
          return { error: "Пост не найден." };
        }
        if (!response.ok) {
          return { error: "Не удалось загрузить комментарии." };
        }
        return response.json().then(function (list) {
          return { list: Array.isArray(list) ? list : [] };
        });
      })
      .then(function (result) {
        state.loading = false;
        if (!result) return;
        if (result.error) {
          setCommentsStatus(state, result.error);
          return;
        }
        state.loaded = true;
        state.items = result.list;
        renderComments(state);
      })
      .catch(function () {
        state.loading = false;
        setCommentsStatus(state, "Не удалось загрузить комментарии.");
      });
  }

  function reloadComments(state) {
    state.loaded = false;
    state.loading = false;
    loadComments(state);
  }

  function renderRepliesInto(state, uuid, panel, list) {
    clearNode(panel);
    if (list === null) {
      panel.appendChild(
        commentNode("p", "flora-comments__empty", "Загрузка ответов…"),
      );
      return;
    }
    state.replyViews[uuid] = true;
    if (!list.length) {
      panel.appendChild(
        commentNode("p", "flora-comments__empty", "Ответов пока нет."),
      );
      return;
    }
    var ul = commentNode("ul", "flora-comments__replies-list");
    for (var i = 0; i < list.length; i += 1) {
      var reply = list[i] || {};
      if (reply.commentUuid) {
        state.byUuid[reply.commentUuid] = reply;
        state.rootOf[reply.commentUuid] = uuid;
      }
      ul.appendChild(buildCommentCard(state, reply, true));
    }
    panel.appendChild(ul);
  }

  function toggleCommentReplies(state, button) {
    var uuid = button.getAttribute("data-flora-comment-replies") || "";
    if (!uuid) return;
    var panel = state.panels[uuid];
    if (!panel) return;
    var opening = panel.hidden;
    panel.hidden = !opening;
    button.setAttribute("aria-expanded", opening ? "true" : "false");
    if (!opening || state.replyViews[uuid]) return;
    var root = state.byUuid[uuid] || {};
    var included = Array.isArray(root.replies) ? root.replies : [];
    if (included.length > 0) {
      renderRepliesInto(state, uuid, panel, included);
      return;
    }
    if ((root.repliesCount || 0) <= 0) {
      renderRepliesInto(state, uuid, panel, []);
      return;
    }
    renderRepliesInto(state, uuid, panel, null);
    window
      .fetch(
        commentsBasePath(state) + "/" + encodeURIComponent(uuid) + "/replies",
        {
          credentials: "same-origin",
          cache: "no-store",
          redirect: "error",
          headers: { accept: "application/json" },
        },
      )
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json().then(function (list) {
          return Array.isArray(list) ? list : [];
        });
      })
      .then(function (result) {
        if (!result || result.error) {
          renderRepliesInto(state, uuid, panel, []);
          return;
        }
        renderRepliesInto(state, uuid, panel, result);
      })
      .catch(function () {
        renderRepliesInto(state, uuid, panel, []);
      });
  }

  function submitComment(state) {
    if (!state.input || state.submitting) return;
    var text = (state.input.value || "").trim();
    if (!text) return;
    state.submitting = true;
    if (state.composerError) state.composerError.textContent = "";
    if (state.send) state.send.setAttribute("data-flora-busy", "true");
    var payload = { content: text };
    if (state.replyTo && state.replyTo.uuid) {
      payload.parentCommentUuid = state.replyTo.uuid;
    }
    commentRequest("POST", commentsBasePath(state), payload, state.csrf).then(
      function (result) {
        state.submitting = false;
        if (state.send) state.send.removeAttribute("data-flora-busy");
        if (!result) {
          if (state.composerError) {
            state.composerError.textContent =
              "Не удалось отправить комментарий.";
          }
          return;
        }
        if (state.input) state.input.value = "";
        clearReplyTarget(state);
        adjustPostCommentCount(state, 1);
        reloadComments(state);
      },
    );
  }

  function findRepliesToggle(state, uuid) {
    if (!state.list) return null;
    var nodes = state.list.querySelectorAll("[data-flora-comment-replies]");
    for (var i = 0; i < nodes.length; i += 1) {
      if (nodes[i].getAttribute("data-flora-comment-replies") === uuid) {
        return nodes[i];
      }
    }
    return null;
  }

  function deleteComment(state, button) {
    if (button.getAttribute("data-flora-busy") === "true") return;
    var uuid = button.getAttribute("data-flora-comment-delete") || "";
    if (!uuid) return;
    button.setAttribute("data-flora-busy", "true");
    commentRequest(
      "DELETE",
      commentsBasePath(state) + "/" + encodeURIComponent(uuid),
      null,
      state.csrf,
    ).then(function (result) {
      button.removeAttribute("data-flora-busy");
      if (!result) return;
      var comment = state.byUuid[uuid] || {};
      var rootUuid = state.rootOf[uuid] || "";
      var row = button.closest("li");
      if (row && row.remove) row.remove();
      if (rootUuid) {
        var root = state.byUuid[rootUuid];
        if (root) {
          var count =
            typeof root.repliesCount === "number" ? root.repliesCount : 0;
          root.repliesCount = Math.max(0, count - 1);
          var toggle = findRepliesToggle(state, rootUuid);
          if (toggle)
            toggle.textContent = "Ответы " + String(root.repliesCount);
        }
        adjustPostCommentCount(state, -1);
      } else {
        var included = Array.isArray(comment.replies)
          ? comment.replies.length
          : 0;
        var replies = Math.max(
          typeof comment.repliesCount === "number" ? comment.repliesCount : 0,
          included,
        );
        adjustPostCommentCount(state, -(1 + replies));
        delete state.panels[uuid];
      }
      delete state.byUuid[uuid];
      if (state.list && state.list.children.length === 0) {
        setCommentsStatus(state, "Пока нет комментариев. Напишите первым.");
      }
    });
  }

  function toggleCommentLike(state, button) {
    if (button.getAttribute("data-flora-busy") === "true") return;
    var uuid = button.getAttribute("data-flora-comment-like") || "";
    if (!uuid) return;
    var current = state.likes[uuid] || {
      count: 0,
      liked: button.getAttribute("aria-pressed") === "true",
    };
    var next = !current.liked;
    button.setAttribute("data-flora-busy", "true");
    commentRequest(
      next ? "POST" : "DELETE",
      commentsBasePath(state) + "/" + encodeURIComponent(uuid) + "/like",
      next ? {} : null,
      state.csrf,
    ).then(function (result) {
      button.removeAttribute("data-flora-busy");
      if (!result) return;
      var liked = result.liked === true;
      var count =
        typeof result.likesCount === "number"
          ? result.likesCount
          : current.count;
      state.likes[uuid] = { liked: liked, count: count };
      paintCommentLike(button, liked, count);
    });
  }

  function bindPostComments() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var toggle = target.closest("[data-flora-post-comments]");
      if (toggle) {
        var postUuid = toggle.getAttribute("data-flora-post-comments") || "";
        var csrf = toggle.getAttribute("data-flora-csrf") || "";
        if (!postUuid || !csrf) return;
        var host = toggle.closest("li");
        var region = host
          ? host.querySelector("[data-flora-comments-region]")
          : null;
        if (!region) return;
        var state = region.__floraComments;
        if (!state) {
          state = {
            postUuid: postUuid,
            csrf: csrf,
            viewer: (
              toggle.getAttribute("data-flora-viewer") || ""
            ).toLowerCase(),
            button: toggle,
            region: region,
            items: [],
            likes: {},
            byUuid: {},
            rootOf: {},
            panels: {},
            replyViews: {},
            replyTo: null,
            loading: false,
            loaded: false,
            submitting: false,
          };
          region.__floraComments = state;
        }
        var opening = toggle.getAttribute("aria-expanded") !== "true";
        toggle.setAttribute("aria-expanded", opening ? "true" : "false");
        region.hidden = !opening;
        if (opening && !state.loaded && !state.loading) {
          loadComments(state);
        }
        return;
      }
      var send = target.closest("[data-flora-comment-send]");
      if (send) {
        var sendState = commentsStateFor(send);
        if (sendState) submitComment(sendState);
        return;
      }
      var cancelReply = target.closest("[data-flora-comment-reply-cancel]");
      if (cancelReply) {
        var cancelState = commentsStateFor(cancelReply);
        if (cancelState) clearReplyTarget(cancelState);
        return;
      }
      var deleteButton = target.closest("[data-flora-comment-delete]");
      if (deleteButton) {
        var deleteState = commentsStateFor(deleteButton);
        if (deleteState) deleteComment(deleteState, deleteButton);
        return;
      }
      var likeButton = target.closest("[data-flora-comment-like]");
      if (likeButton) {
        var likeState = commentsStateFor(likeButton);
        if (likeState) toggleCommentLike(likeState, likeButton);
        return;
      }
      var replyButton = target.closest("[data-flora-comment-reply]");
      if (replyButton) {
        var replyState = commentsStateFor(replyButton);
        if (replyState) {
          var rootUuid =
            replyButton.getAttribute("data-flora-comment-root") || "";
          if (rootUuid) {
            setReplyTarget(
              replyState,
              rootUuid,
              replyButton.getAttribute("data-flora-comment-reply-user") || "",
            );
          }
        }
        return;
      }
      var repliesButton = target.closest("[data-flora-comment-replies]");
      if (repliesButton) {
        var repliesState = commentsStateFor(repliesButton);
        if (repliesState) toggleCommentReplies(repliesState, repliesButton);
      }
    });
  }

  var PRIVACY_ENDPOINT = "/api/auth/me/privacy";
  var BLOCKS_ENDPOINT = "/api/auth/me/blocks";

  function privacySelects() {
    return document.querySelectorAll("[data-flora-privacy-field]");
  }

  function setPrivacyStatus(text, isError) {
    var node = document.querySelector("[data-flora-privacy-status]");
    if (!node) return;
    node.textContent = text || "";
    if (isError) node.setAttribute("data-flora-error", "true");
    else node.removeAttribute("data-flora-error");
  }

  function applyPrivacyValues(payload) {
    if (!payload || typeof payload !== "object") return;
    var selects = privacySelects();
    for (var i = 0; i < selects.length; i += 1) {
      var field = selects[i].getAttribute("data-flora-privacy-field") || "";
      if (!field) continue;
      var value = payload[field];
      if (typeof value !== "string" || !value) continue;
      var options = selects[i].options || [];
      for (var o = 0; o < options.length; o += 1) {
        if (options[o].value === value) {
          selects[i].value = value;
          break;
        }
      }
    }
  }

  function loadPrivacy() {
    if (privacySelects().length === 0) return;
    window
      .fetch(PRIVACY_ENDPOINT, {
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json();
      })
      .then(function (payload) {
        if (!payload) return;
        if (payload.error) {
          setPrivacyStatus("Не удалось загрузить настройки приватности.", true);
          return;
        }
        applyPrivacyValues(payload);
      })
      .catch(function () {
        setPrivacyStatus("Не удалось загрузить настройки приватности.", true);
      });
  }

  function savePrivacy(button) {
    if (!button || button.getAttribute("data-flora-busy") === "true") return;
    var csrf = button.getAttribute("data-flora-csrf") || "";
    if (!csrf) return;
    var payload = {};
    var selects = privacySelects();
    for (var i = 0; i < selects.length; i += 1) {
      var field = selects[i].getAttribute("data-flora-privacy-field") || "";
      if (!field) continue;
      payload[field] = selects[i].value;
    }
    button.setAttribute("data-flora-busy", "true");
    setPrivacyStatus("Сохранение…", false);
    window
      .fetch(PRIVACY_ENDPOINT, {
        method: "PATCH",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: {
          accept: "application/json",
          "content-type": "application/json",
          "x-flora-csrf": csrf,
        },
        body: JSON.stringify(payload),
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json().catch(function () {
          return {};
        });
      })
      .then(function (result) {
        button.removeAttribute("data-flora-busy");
        if (!result) return;
        if (result.error) {
          setPrivacyStatus("Не удалось сохранить настройки.", true);
          return;
        }
        applyPrivacyValues(result);
        setPrivacyStatus("Сохранено.", false);
      })
      .catch(function () {
        button.removeAttribute("data-flora-busy");
        setPrivacyStatus("Не удалось сохранить настройки.", true);
      });
  }

  function blocklistElements() {
    return {
      list: document.querySelector("[data-flora-blocklist-list]"),
      empty: document.querySelector("[data-flora-blocklist-empty]"),
      error: document.querySelector("[data-flora-blocklist-error]"),
      input: document.querySelector("[data-flora-blocklist-input]"),
      add: document.querySelector("[data-flora-blocklist-add]"),
    };
  }

  function currentBlocklistCsrf(nodes) {
    return nodes.add ? nodes.add.getAttribute("data-flora-csrf") || "" : "";
  }

  function setBlocklistError(text) {
    var nodes = blocklistElements();
    if (nodes.error) nodes.error.textContent = text || "";
  }

  function renderBlocklist(entries, csrf) {
    var nodes = blocklistElements();
    if (!nodes.list) return;
    clearNode(nodes.list);
    if (!entries.length) {
      nodes.list.hidden = true;
      if (nodes.empty) {
        nodes.empty.textContent = "Список пуст.";
        nodes.empty.hidden = false;
      }
      return;
    }
    if (nodes.empty) nodes.empty.hidden = true;
    for (var i = 0; i < entries.length; i += 1) {
      var entry = entries[i] || {};
      var username = (entry.username || "").trim();
      var display = (entry.displayName || "").trim();
      var li = commentNode("li", "flora-settings__blocklist-item");
      var info = commentNode("div", "flora-settings__blocklist-info");
      info.appendChild(
        commentNode(
          "span",
          "flora-settings__blocklist-name",
          display || (username ? "@" + username : "Пользователь"),
        ),
      );
      if (username) {
        info.appendChild(
          commentNode(
            "span",
            "flora-settings__blocklist-handle",
            "@" + username,
          ),
        );
      }
      li.appendChild(info);
      if (username) {
        var remove = commentNode(
          "button",
          "flora-settings__btn flora-settings__btn--ghost",
          "Разблокировать",
        );
        remove.setAttribute("type", "button");
        remove.setAttribute("data-flora-blocklist-remove", username);
        remove.setAttribute("data-flora-csrf", csrf);
        li.appendChild(remove);
      }
      nodes.list.appendChild(li);
    }
    nodes.list.hidden = false;
  }

  function loadBlocklist(csrf, showLoading) {
    var nodes = blocklistElements();
    if (!nodes.list) return;
    if (showLoading && nodes.empty) {
      nodes.empty.textContent = "Загрузка…";
      nodes.empty.hidden = false;
      nodes.list.hidden = true;
    }
    setBlocklistError("");
    window
      .fetch(BLOCKS_ENDPOINT, {
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json().then(function (list) {
          return Array.isArray(list) ? list : [];
        });
      })
      .then(function (result) {
        if (result === null) return;
        if (result.error) {
          setBlocklistError("Не удалось загрузить чёрный список.");
          return;
        }
        renderBlocklist(result, csrf);
      })
      .catch(function () {
        setBlocklistError("Не удалось загрузить чёрный список.");
      });
  }

  function addBlock(nodes) {
    if (!nodes.add || nodes.add.getAttribute("data-flora-busy") === "true")
      return;
    var csrf = currentBlocklistCsrf(nodes);
    var username = ((nodes.input && nodes.input.value) || "")
      .trim()
      .replace(/^@+/, "");
    if (!username) {
      setBlocklistError("Укажите юзернейм.");
      return;
    }
    if (!csrf) return;
    nodes.add.setAttribute("data-flora-busy", "true");
    setBlocklistError("");
    window
      .fetch(BLOCKS_ENDPOINT + "/" + encodeURIComponent(username), {
        method: "POST",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json", "x-flora-csrf": csrf },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (response.status === 404)
          return { error: "Пользователь не найден." };
        if (response.status === 400) {
          return { error: "Нельзя заблокировать этого пользователя." };
        }
        if (!response.ok) {
          return { error: "Не удалось заблокировать пользователя." };
        }
        return {};
      })
      .then(function (result) {
        nodes.add.removeAttribute("data-flora-busy");
        if (!result) return;
        if (result.error) {
          setBlocklistError(result.error);
          return;
        }
        if (nodes.input) nodes.input.value = "";
        loadBlocklist(csrf, false);
      })
      .catch(function () {
        nodes.add.removeAttribute("data-flora-busy");
        setBlocklistError("Не удалось заблокировать пользователя.");
      });
  }

  function removeBlock(nodes, button) {
    if (button.getAttribute("data-flora-busy") === "true") return;
    var username = button.getAttribute("data-flora-blocklist-remove") || "";
    var csrf =
      button.getAttribute("data-flora-csrf") || currentBlocklistCsrf(nodes);
    if (!username || !csrf) return;
    button.setAttribute("data-flora-busy", "true");
    setBlocklistError("");
    window
      .fetch(BLOCKS_ENDPOINT + "/" + encodeURIComponent(username), {
        method: "DELETE",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json", "x-flora-csrf": csrf },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return {};
      })
      .then(function (result) {
        button.removeAttribute("data-flora-busy");
        if (!result) return;
        if (result.error) {
          setBlocklistError("Не удалось разблокировать пользователя.");
          return;
        }
        loadBlocklist(csrf, false);
      })
      .catch(function () {
        button.removeAttribute("data-flora-busy");
        setBlocklistError("Не удалось разблокировать пользователя.");
      });
  }

  function bindSettingsPrivacy() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var save = target.closest("[data-flora-privacy-save]");
      if (save) {
        savePrivacy(save);
        return;
      }
      var add = target.closest("[data-flora-blocklist-add]");
      if (add) {
        addBlock(blocklistElements());
        return;
      }
      var remove = target.closest("[data-flora-blocklist-remove]");
      if (remove) {
        removeBlock(blocklistElements(), remove);
      }
    });
    document.addEventListener("change", function (event) {
      var target = event.target;
      if (!target || target.id !== "flora-settings-modal-blocklist") return;
      if (!target.checked) return;
      var nodes = blocklistElements();
      loadBlocklist(currentBlocklistCsrf(nodes), true);
    });
    document.addEventListener("keydown", function (event) {
      var target = event.target;
      if (
        !target ||
        !target.matches ||
        !target.matches("[data-flora-blocklist-input]")
      ) {
        return;
      }
      if (event.key === "Enter") {
        event.preventDefault();
        addBlock(blocklistElements());
      }
    });
    loadPrivacy();
  }

  var FEED_SETTINGS_ENDPOINT = "/api/auth/me/feed-settings";
  var FEED_NOT_INTERESTED_ENDPOINT = "/api/auth/me/feed/not-interested";
  var FEED_HIDDEN_AUTHORS_ENDPOINT = "/api/auth/me/feed/hidden-authors";
  var FEED_DISMISSED_ENDPOINT = "/api/auth/me/feed/dismissed-communities";

  function setFeedStatus(text, isError) {
    var node = document.querySelector("[data-flora-feed-status]");
    if (!node) return;
    node.textContent = text || "";
    if (isError) node.setAttribute("data-flora-error", "true");
    else node.removeAttribute("data-flora-error");
  }

  function feedSelects() {
    return document.querySelectorAll("[data-flora-feed-field]");
  }

  function feedToggles() {
    return document.querySelectorAll("[data-flora-feed-toggle]");
  }

  function applyFeedValues(payload) {
    if (!payload || typeof payload !== "object") return;
    var selects = feedSelects();
    for (var i = 0; i < selects.length; i += 1) {
      var field = selects[i].getAttribute("data-flora-feed-field") || "";
      if (!field) continue;
      var value = payload[field];
      if (typeof value !== "string" || !value) continue;
      var options = selects[i].options || [];
      for (var o = 0; o < options.length; o += 1) {
        if (options[o].value === value) {
          selects[i].value = value;
          break;
        }
      }
    }
    var toggles = feedToggles();
    for (var t = 0; t < toggles.length; t += 1) {
      var toggleField = toggles[t].getAttribute("data-flora-feed-toggle") || "";
      if (!toggleField) continue;
      if (typeof payload[toggleField] === "boolean") {
        toggles[t].checked = payload[toggleField];
      }
    }
  }

  function loadFeedSettings() {
    if (feedSelects().length === 0 && feedToggles().length === 0) return;
    window
      .fetch(FEED_SETTINGS_ENDPOINT, {
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json" },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json();
      })
      .then(function (payload) {
        if (!payload) return;
        if (payload.error) {
          setFeedStatus("Не удалось загрузить настройки ленты.", true);
          return;
        }
        applyFeedValues(payload);
      })
      .catch(function () {
        setFeedStatus("Не удалось загрузить настройки ленты.", true);
      });
  }

  function saveFeedSettings(button) {
    if (!button || button.getAttribute("data-flora-busy") === "true") return;
    var csrf = button.getAttribute("data-flora-csrf") || "";
    if (!csrf) return;
    var payload = {};
    var selects = feedSelects();
    for (var i = 0; i < selects.length; i += 1) {
      var field = selects[i].getAttribute("data-flora-feed-field") || "";
      if (!field) continue;
      payload[field] = selects[i].value;
    }
    var toggles = feedToggles();
    for (var t = 0; t < toggles.length; t += 1) {
      var toggleField = toggles[t].getAttribute("data-flora-feed-toggle") || "";
      if (!toggleField) continue;
      payload[toggleField] = toggles[t].checked;
    }
    button.setAttribute("data-flora-busy", "true");
    setFeedStatus("Сохранение…", false);
    window
      .fetch(FEED_SETTINGS_ENDPOINT, {
        method: "PATCH",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: {
          accept: "application/json",
          "content-type": "application/json",
          "x-flora-csrf": csrf,
        },
        body: JSON.stringify(payload),
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return response.json().catch(function () {
          return {};
        });
      })
      .then(function (result) {
        button.removeAttribute("data-flora-busy");
        if (!result) return;
        if (result.error) {
          setFeedStatus("Не удалось сохранить настройки ленты.", true);
          return;
        }
        applyFeedValues(result);
        setFeedStatus("Сохранено.", false);
      })
      .catch(function () {
        button.removeAttribute("data-flora-busy");
        setFeedStatus("Не удалось сохранить настройки ленты.", true);
      });
  }

  function feedCsrf() {
    var save = document.querySelector("[data-flora-feed-save]");
    if (save) {
      var csrf = save.getAttribute("data-flora-csrf");
      if (csrf) return csrf;
    }
    var clear = document.querySelector("[data-flora-feed-clear]");
    return clear ? clear.getAttribute("data-flora-csrf") || "" : "";
  }

  function clearFeedNotInterested(button) {
    if (!button || button.getAttribute("data-flora-busy") === "true") return;
    var csrf = button.getAttribute("data-flora-csrf") || "";
    if (!csrf) return;
    button.setAttribute("data-flora-busy", "true");
    window
      .fetch(FEED_NOT_INTERESTED_ENDPOINT, {
        method: "DELETE",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json", "x-flora-csrf": csrf },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return null;
        }
        if (!response.ok) return { error: true };
        return {};
      })
      .then(function (result) {
        button.removeAttribute("data-flora-busy");
        if (!result) return;
        if (result.error) {
          setFeedStatus("Не удалось сбросить отметки", true);
          return;
        }
        setFeedStatus("", false);
        button.textContent = "Отметки сброшены";
      })
      .catch(function () {
        button.removeAttribute("data-flora-busy");
        setFeedStatus("Не удалось сбросить отметки", true);
      });
  }

  function hiddenListNodes() {
    return {
      authors: document.querySelector("[data-flora-hidden-authors-list]"),
      authorsEmpty: document.querySelector("[data-flora-hidden-authors-empty]"),
      communities: document.querySelector(
        "[data-flora-dismissed-communities-list]",
      ),
      communitiesEmpty: document.querySelector(
        "[data-flora-dismissed-communities-empty]",
      ),
      error: document.querySelector("[data-flora-hidden-error]"),
    };
  }

  function setHiddenError(text) {
    var nodes = hiddenListNodes();
    if (nodes.error) nodes.error.textContent = text || "";
  }

  function renderHiddenList(listNode, emptyNode, entries, kind, csrf) {
    if (!listNode || !emptyNode) return;
    clearNode(listNode);
    if (!entries.length) {
      listNode.hidden = true;
      emptyNode.hidden = false;
      return;
    }
    emptyNode.hidden = true;
    for (var i = 0; i < entries.length; i += 1) {
      var item = entries[i] || {};
      var li = commentNode("li", "flora-settings__blocklist-item");
      var info = commentNode("div", "flora-settings__blocklist-info");
      var title = "";
      var handle = "";
      var id = "";
      var attr = "";
      if (kind === "author") {
        var username = (item.username || "").trim();
        var display = (item.displayName || "").trim();
        title = display || (username ? "@" + username : "Пользователь");
        handle = username ? "@" + username : "";
        id = item.userUuid || "";
        attr = "data-flora-unhide-author";
      } else {
        var name = (item.name || "").trim();
        var slug = (item.slug || "").trim();
        title = name || "Сообщество";
        handle = slug ? "@" + slug : "";
        id = item.communityId || "";
        attr = "data-flora-undismiss-community";
      }
      info.appendChild(
        commentNode("span", "flora-settings__blocklist-name", title),
      );
      if (handle) {
        info.appendChild(
          commentNode("span", "flora-settings__blocklist-handle", handle),
        );
      }
      li.appendChild(info);
      if (id) {
        var button = commentNode(
          "button",
          "flora-settings__btn flora-settings__btn--ghost",
          "Вернуть",
        );
        button.setAttribute("type", "button");
        button.setAttribute(attr, id);
        button.setAttribute("data-flora-csrf", csrf);
        li.appendChild(button);
      }
      listNode.appendChild(li);
    }
    listNode.hidden = false;
  }

  function loadHiddenFeedLists() {
    var nodes = hiddenListNodes();
    if (!nodes.authors || !nodes.communities) return;
    var csrf = feedCsrf();
    setHiddenError("");
    if (nodes.authorsEmpty) {
      nodes.authorsEmpty.textContent = "Загрузка…";
      nodes.authorsEmpty.hidden = false;
    }
    if (nodes.communitiesEmpty) {
      nodes.communitiesEmpty.textContent = "Загрузка…";
      nodes.communitiesEmpty.hidden = false;
    }
    nodes.authors.hidden = true;
    nodes.communities.hidden = true;
    var loadOne = function (url) {
      return window
        .fetch(url, {
          credentials: "same-origin",
          cache: "no-store",
          redirect: "error",
          headers: { accept: "application/json" },
        })
        .then(function (response) {
          if (response.status === 401) {
            window.location.replace("/login");
            return null;
          }
          if (!response.ok) return { error: true };
          return response.json().then(function (payload) {
            return payload && Array.isArray(payload.items)
              ? payload.items
              : { error: true };
          });
        })
        .catch(function () {
          return { error: true };
        });
    };
    Promise.all([
      loadOne(FEED_HIDDEN_AUTHORS_ENDPOINT),
      loadOne(FEED_DISMISSED_ENDPOINT),
    ]).then(function (results) {
      var authors = Array.isArray(results[0]) ? results[0] : [];
      var communities = Array.isArray(results[1]) ? results[1] : [];
      if (!Array.isArray(results[0]) || !Array.isArray(results[1])) {
        setHiddenError("Не удалось загрузить список");
      }
      if (nodes.authorsEmpty) {
        nodes.authorsEmpty.textContent = "Нет скрытых авторов.";
      }
      if (nodes.communitiesEmpty) {
        nodes.communitiesEmpty.textContent = "Нет скрытых сообществ.";
      }
      renderHiddenList(
        nodes.authors,
        nodes.authorsEmpty,
        authors,
        "author",
        csrf,
      );
      renderHiddenList(
        nodes.communities,
        nodes.communitiesEmpty,
        communities,
        "community",
        csrf,
      );
    });
  }

  function restoreHiddenItem(
    button,
    attr,
    endpointFor,
    emptyNode,
    listNode,
    emptyText,
  ) {
    if (button.getAttribute("data-flora-busy") === "true") return;
    var id = button.getAttribute(attr) || "";
    var csrf = button.getAttribute("data-flora-csrf") || feedCsrf();
    if (!id || !csrf) return;
    button.setAttribute("data-flora-busy", "true");
    setHiddenError("");
    window
      .fetch(endpointFor(id), {
        method: "DELETE",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        headers: { accept: "application/json", "x-flora-csrf": csrf },
      })
      .then(function (response) {
        if (response.status === 401) {
          window.location.replace("/login");
          return false;
        }
        return response.ok;
      })
      .then(function (ok) {
        button.removeAttribute("data-flora-busy");
        if (ok !== true) {
          setHiddenError("Не удалось вернуть элемент");
          return;
        }
        var row = button.closest("li");
        if (row && row.remove) row.remove();
        if (listNode && listNode.children.length === 0) {
          listNode.hidden = true;
          if (emptyNode) {
            emptyNode.textContent = emptyText;
            emptyNode.hidden = false;
          }
        }
      })
      .catch(function () {
        button.removeAttribute("data-flora-busy");
        setHiddenError("Не удалось вернуть элемент");
      });
  }

  function bindFeedSettings() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var save = target.closest("[data-flora-feed-save]");
      if (save) {
        saveFeedSettings(save);
        return;
      }
      var clear = target.closest("[data-flora-feed-clear]");
      if (clear) {
        clearFeedNotInterested(clear);
        return;
      }
      var unhide = target.closest("[data-flora-unhide-author]");
      if (unhide) {
        var authorNodes = hiddenListNodes();
        restoreHiddenItem(
          unhide,
          "data-flora-unhide-author",
          function (id) {
            return "/api/feed/authors/" + encodeURIComponent(id) + "/hide";
          },
          authorNodes.authorsEmpty,
          authorNodes.authors,
          "Нет скрытых авторов.",
        );
        return;
      }
      var undismiss = target.closest("[data-flora-undismiss-community]");
      if (undismiss) {
        var communityNodes = hiddenListNodes();
        restoreHiddenItem(
          undismiss,
          "data-flora-undismiss-community",
          function (id) {
            return "/api/communities/" + encodeURIComponent(id) + "/dismiss";
          },
          communityNodes.communitiesEmpty,
          communityNodes.communities,
          "Нет скрытых сообществ.",
        );
      }
    });
    document.addEventListener("change", function (event) {
      var target = event.target;
      if (!target || target.id !== "flora-settings-modal-feed-hidden") return;
      if (!target.checked) return;
      loadHiddenFeedLists();
    });
    loadFeedSettings();
  }

  function bindPeopleActions() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var followButton = target.closest("[data-flora-follow]");
      if (followButton) {
        if (followButton.getAttribute("data-flora-busy") === "true") return;
        var username = followButton.getAttribute("data-flora-follow") || "";
        var csrf = followButton.getAttribute("data-flora-csrf") || "";
        if (!username || !csrf) return;
        var following =
          followButton.getAttribute("data-flora-following") === "true";
        var next = !following;
        followButton.setAttribute("data-flora-busy", "true");
        sendPeopleAction(
          "/api/people/follow",
          { username: username, follow: next },
          csrf,
        ).then(function (ok) {
          followButton.removeAttribute("data-flora-busy");
          if (!ok) return;
          followButton.setAttribute(
            "data-flora-following",
            next ? "true" : "false",
          );
          followButton.setAttribute("aria-pressed", next ? "true" : "false");
          if (followButton.getAttribute("data-flora-follow-icon") === "true") {
            // The following-state row renders a different icon/label set; a
            // reload repaints the SSR row with the authoritative state.
            window.location.reload();
            return;
          }
          var label = followButton.getAttribute(
            next ? "data-flora-label-unfollow" : "data-flora-label-follow",
          );
          if (label) followButton.textContent = label;
        });
        return;
      }
      var dismissButton = target.closest("[data-flora-dismiss]");
      if (dismissButton) {
        if (dismissButton.getAttribute("data-flora-busy") === "true") return;
        var userUuid = dismissButton.getAttribute("data-flora-dismiss") || "";
        var dismissCsrf = dismissButton.getAttribute("data-flora-csrf") || "";
        if (!userUuid || !dismissCsrf) return;
        dismissButton.setAttribute("data-flora-busy", "true");
        sendPeopleAction(
          "/api/people/dismiss",
          { user_uuid: userUuid },
          dismissCsrf,
        ).then(function (ok) {
          dismissButton.removeAttribute("data-flora-busy");
          if (!ok) return;
          var row = dismissButton.closest("li");
          if (row && row.remove) row.remove();
        });
      }
    });
  }

  function reactionClass(button, isLike, active) {
    var suffix = isLike ? "--liked" : "--reposted";
    var tokens = (button.className || "").split(/\s+/).filter(function (token) {
      return token.length > 0;
    });
    var base = tokens.filter(function (token) {
      return token.slice(-suffix.length) !== suffix;
    });
    if (active && base.length > 0) {
      var onClass = base[0] + suffix;
      if (base.indexOf(onClass) === -1) base.push(onClass);
    }
    return base.join(" ");
  }

  function paintReaction(button, isLike, active) {
    button.setAttribute(
      isLike ? "data-flora-liked" : "data-flora-reposted",
      active ? "true" : "false",
    );
    button.setAttribute("aria-pressed", active ? "true" : "false");
    button.className = reactionClass(button, isLike, active);
    var labelAttr = isLike
      ? active
        ? "data-flora-label-unlike"
        : "data-flora-label-like"
      : active
        ? "data-flora-label-unrepost"
        : "data-flora-label-repost";
    var label = button.getAttribute(labelAttr);
    if (label) button.setAttribute("aria-label", label);
    if (isLike) {
      var svg = button.querySelector("svg");
      if (svg) svg.setAttribute("fill", active ? "currentColor" : "none");
    }
    var count = button.querySelector("span");
    if (count) {
      var current = parseInt(count.textContent || "0", 10);
      if (!isNaN(current)) {
        count.textContent = String(Math.max(0, current + (active ? 1 : -1)));
      }
    }
  }

  function bindPostReactions() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var likeButton = target.closest("[data-flora-post-like]");
      var repostButton = likeButton
        ? null
        : target.closest("[data-flora-post-repost]");
      var button = likeButton || repostButton;
      if (!button) return;
      if (button.getAttribute("data-flora-busy") === "true") return;
      var isLike = !!likeButton;
      var postUuid =
        button.getAttribute(
          isLike ? "data-flora-post-like" : "data-flora-post-repost",
        ) || "";
      var csrf = button.getAttribute("data-flora-csrf") || "";
      if (!postUuid || !csrf) return;
      var before =
        button.getAttribute(
          isLike ? "data-flora-liked" : "data-flora-reposted",
        ) === "true";
      var next = !before;
      button.setAttribute("data-flora-busy", "true");
      paintReaction(button, isLike, next);
      sendPeopleAction(
        "/api/posts/" +
          encodeURIComponent(postUuid) +
          (isLike ? "/like" : "/repost"),
        { on: next },
        csrf,
      ).then(function (ok) {
        button.removeAttribute("data-flora-busy");
        if (!ok) paintReaction(button, isLike, before);
      });
    });
  }

  function closePostMenus(except) {
    var menus = document.querySelectorAll(".flora-parity-feed-menu");
    for (var i = 0; i < menus.length; i += 1) {
      if (menus[i] === except) continue;
      menus[i].hidden = true;
      var wrap = menus[i].closest(".flora-parity-feed-more-wrap");
      var trigger = wrap ? wrap.querySelector("[data-flora-post-menu]") : null;
      if (trigger) trigger.setAttribute("aria-expanded", "false");
    }
  }

  function removeRowsWithAttribute(attribute, value) {
    var nodes = document.querySelectorAll("[" + attribute + "]");
    for (var i = 0; i < nodes.length; i += 1) {
      if (nodes[i].getAttribute(attribute) !== value) continue;
      var row = nodes[i].closest("li");
      if (row && row.remove) row.remove();
    }
  }

  function bindPostMenuToggle() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var trigger = target.closest("[data-flora-post-menu]");
      if (!trigger) {
        if (!target.closest(".flora-parity-feed-menu")) closePostMenus(null);
        return;
      }
      var wrap = trigger.closest(".flora-parity-feed-more-wrap");
      var menu = wrap ? wrap.querySelector(".flora-parity-feed-menu") : null;
      if (!menu) return;
      var opening = menu.hidden;
      closePostMenus(menu);
      menu.hidden = !opening;
      trigger.setAttribute("aria-expanded", opening ? "true" : "false");
    });
  }

  function bindPostMenuAction(attr, pathFor, onSuccess, method) {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var button = target.closest("[" + attr + "]");
      if (!button) return;
      var value = button.getAttribute(attr) || "";
      var csrf = button.getAttribute("data-flora-csrf") || "";
      if (!value || !csrf) return;
      if (button.getAttribute("data-flora-busy") === "true") return;
      button.setAttribute("data-flora-busy", "true");
      closePostMenus(null);
      var verb = method || "POST";
      sendPeopleRequest(
        verb,
        pathFor(value),
        verb === "POST" ? {} : null,
        csrf,
      ).then(function (ok) {
        button.removeAttribute("data-flora-busy");
        if (ok && onSuccess) onSuccess(button, value);
      });
    });
  }

  function bindAvatarActions() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var uploadButton = target.closest("[data-flora-avatar-upload]");
      if (uploadButton) {
        if (uploadButton.getAttribute("data-flora-busy") === "true") return;
        var block = uploadButton.closest(".flora-settings__avatar-block");
        var input = block
          ? block.querySelector("[data-flora-avatar-file]")
          : null;
        if (!input || !input.click) return;
        input.click();
        return;
      }
      var deleteButton = target.closest("[data-flora-avatar-delete]");
      if (deleteButton) {
        if (deleteButton.getAttribute("data-flora-busy") === "true") return;
        var deleteCsrf = deleteButton.getAttribute("data-flora-csrf") || "";
        if (!deleteCsrf) return;
        deleteButton.setAttribute("data-flora-busy", "true");
        sendPeopleRequest(
          "DELETE",
          "/api/auth/profile/avatar",
          null,
          deleteCsrf,
        ).then(function (ok) {
          deleteButton.removeAttribute("data-flora-busy");
          if (ok) window.location.reload();
        });
      }
    });
    document.addEventListener("change", function (event) {
      var input = event.target;
      if (
        !input ||
        !input.matches ||
        !input.matches("[data-flora-avatar-file]")
      )
        return;
      var file = input.files && input.files[0];
      if (!file) return;
      var block = input.closest(".flora-settings__avatar-block");
      var uploadButton = block
        ? block.querySelector("[data-flora-avatar-upload]")
        : null;
      var csrf = uploadButton
        ? uploadButton.getAttribute("data-flora-csrf") || ""
        : "";
      if (!csrf) return;
      if (uploadButton) uploadButton.setAttribute("data-flora-busy", "true");
      var form = new window.FormData();
      form.append("file", file);
      window
        .fetch("/api/auth/profile/avatar", {
          method: "POST",
          credentials: "same-origin",
          cache: "no-store",
          redirect: "error",
          headers: {
            accept: "application/json",
            "x-flora-csrf": csrf,
          },
          body: form,
        })
        .then(function (response) {
          if (response.status === 401) {
            window.location.replace("/login");
            return;
          }
          if (response.ok) window.location.reload();
        })
        .catch(function () {})
        .then(function () {
          if (uploadButton) uploadButton.removeAttribute("data-flora-busy");
        });
    });
  }

  function paintCommunityJoin(button, joined) {
    var communityId =
      button.getAttribute(
        joined ? "data-flora-community-leave" : "data-flora-community-join",
      ) ||
      button.getAttribute(
        joined ? "data-flora-community-join" : "data-flora-community-leave",
      ) ||
      "";
    if (!communityId) return;
    if (joined) {
      button.setAttribute("data-flora-community-leave", communityId);
      button.removeAttribute("data-flora-community-join");
    } else {
      button.setAttribute("data-flora-community-join", communityId);
      button.removeAttribute("data-flora-community-leave");
    }
    button.setAttribute("data-flora-joined", joined ? "true" : "false");
    button.setAttribute("aria-pressed", joined ? "true" : "false");
    var label = button.getAttribute(
      joined ? "data-flora-label-leave" : "data-flora-label-join",
    );
    if (label) button.textContent = label;
  }

  function bindCommunityJoin() {
    document.addEventListener("click", function (event) {
      var target = event.target;
      if (!target || !target.closest) return;
      var joinButton = target.closest("[data-flora-community-join]");
      var leaveButton = joinButton
        ? null
        : target.closest("[data-flora-community-leave]");
      var button = joinButton || leaveButton;
      if (!button) return;
      if (button.getAttribute("data-flora-busy") === "true") return;
      var isJoin = !!joinButton;
      var communityId =
        button.getAttribute(
          isJoin ? "data-flora-community-join" : "data-flora-community-leave",
        ) || "";
      var csrf = button.getAttribute("data-flora-csrf") || "";
      if (!communityId || !csrf) return;
      var path =
        "/api/communities/" + encodeURIComponent(communityId) + "/join";
      button.setAttribute("data-flora-busy", "true");
      paintCommunityJoin(button, isJoin);
      sendPeopleRequest(
        isJoin ? "POST" : "DELETE",
        path,
        isJoin ? {} : null,
        csrf,
      ).then(function (ok) {
        button.removeAttribute("data-flora-busy");
        if (!ok) paintCommunityJoin(button, !isJoin);
      });
    });
  }

  if (list) {
    restoreTab();
    fillSsrTimes();
    bindList();
    initialLoad();
  }
  bindPeopleActions();
  bindCommunityJoin();
  bindAvatarActions();
  bindVideoStatusPolling();
  bindPostReactions();
  bindPostComments();
  bindSettingsPrivacy();
  bindFeedSettings();
  bindPostMenuToggle();
  bindPostMenuAction(
    "data-flora-post-not-interested",
    function (uuid) {
      return "/api/posts/" + encodeURIComponent(uuid) + "/not-interested";
    },
    function (button) {
      var row = button.closest("li");
      if (row && row.remove) row.remove();
    },
  );
  bindPostMenuAction(
    "data-flora-hide-author",
    function (uuid) {
      return "/api/feed/authors/" + encodeURIComponent(uuid) + "/hide";
    },
    function (_button, uuid) {
      removeRowsWithAttribute("data-flora-hide-author", uuid);
    },
  );
  bindPostMenuAction(
    "data-flora-dismiss-community",
    function (uuid) {
      return "/api/communities/" + encodeURIComponent(uuid) + "/dismiss";
    },
    function (_button, uuid) {
      removeRowsWithAttribute("data-flora-dismiss-community", uuid);
    },
  );
  bindPostMenuAction(
    "data-flora-post-delete",
    function (uuid) {
      return "/api/posts/" + encodeURIComponent(uuid);
    },
    function (button) {
      var row = button.closest("li");
      if (row && row.remove) row.remove();
    },
    "DELETE",
  );

  var source = new window.EventSource(EVENTS_PATH);
  source.addEventListener("connected", scheduleBadges);
  source.addEventListener("message", scheduleBadges);
  source.addEventListener("read", scheduleBadges);
  source.addEventListener("notification", function () {
    scheduleBadges();
    schedule();
  });
  source.addEventListener("notification_removed", function () {
    scheduleBadges();
    schedule();
  });
  source.addEventListener("resync", function () {
    scheduleBadges();
    schedule();
  });
  window.addEventListener("pagehide", function () {
    source.close();
  });
  if (hasBadges) {
    scheduleBadges();
    window.setInterval(scheduleBadges, BADGE_REFRESH_MS);
  }
})();
