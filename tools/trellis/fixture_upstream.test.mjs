import assert from "node:assert/strict";
import { test } from "node:test";

import {
  classifyRequest,
  COMMUNITIES_PROFILE_BODY,
  COMMUNITIES_PROFILE_PATH_PREFIX,
  COMMUNITIES_PROFILE_SLUG,
  COMMUNITIES_RECOMMENDED_BODY,
  createFixtureServer,
  DEFAULT_PORT,
  FIXTURE_PASSWORD,
  FIXTURE_TOTP_SECRET,
  loginResponse,
  meResponse,
  MUSIC_ARTIST_BODY,
  MUSIC_ARTIST_PATH_PREFIX,
  MUSIC_ARTIST_TRACKS_BODY,
  MUSIC_ARTIST_UUID,
  MUSIC_CATALOG_BODY,
  MUSIC_CATALOG_PATH,
  MUSIC_GENRE_ID,
  MUSIC_GENRE_PATH_PREFIX,
  MUSIC_GENRE_ROCK_BODY,
  MUSIC_PLAYLIST_BODY,
  MUSIC_PLAYLIST_ID,
  MUSIC_PLAYLIST_PATH_PREFIX,
  NOTIFICATIONS_LIST_BODY,
  NOTIFICATIONS_UNREAD_BODY,
  parseArguments,
  startFixture,
  TOKEN_TTL_SECONDS,
  twoFactorSetupResponse,
} from "./fixture_upstream.mjs";

function closeFixture(fixture) {
  return new Promise((resolve) => {
    fixture.server.close(resolve);
    fixture.server.closeIdleConnections?.();
  });
}

// ---------------------------------------------------------------------------
// parseArguments
// ---------------------------------------------------------------------------

test("fixture parseArguments: default port and explicit port", () => {
  assert.deepEqual(parseArguments([]), {
    ok: true,
    options: { help: false, port: DEFAULT_PORT },
  });
  assert.equal(DEFAULT_PORT, 5290);

  const explicit = parseArguments(["--port", "5301"]);
  assert.equal(explicit.ok, true);
  assert.equal(explicit.options.port, 5301);

  const help = parseArguments(["--help"]);
  assert.equal(help.ok, true);
  assert.equal(help.options.help, true);
});

test("fixture parseArguments: invalid ports are rejected", () => {
  for (const argv of [
    ["--port"],
    ["--port", "--help"],
    ["--port", "abc"],
    ["--port", "2.5"],
    ["--port", "-1"],
    ["--port", "65536"],
    ["--port", "1", "--port", "2"],
    ["--nope"],
  ]) {
    const parsed = parseArguments(argv);
    assert.equal(parsed.ok, false, argv.join(" "));
    assert.equal(typeof parsed.message, "string");
    assert.notEqual(parsed.message.length, 0);
  }
});

// ---------------------------------------------------------------------------
// contract payloads
// ---------------------------------------------------------------------------

test("loginResponse carries the exact generated contract field names", () => {
  const now = Date.parse("2026-12-12T10:00:00.000Z");
  const response = loginResponse({ now, sequence: 2 });
  assert.deepEqual(Object.keys(response), [
    "accessToken",
    "refreshToken",
    "tokenType",
    "expiresAt",
    "requiresProfileCompletion",
  ]);
  assert.equal(response.accessToken, "fixture-access-2");
  assert.equal(response.refreshToken, "fixture-refresh-2");
  assert.equal(response.tokenType, "Bearer");
  assert.equal(response.requiresProfileCompletion, false);
  assert.equal(Date.parse(response.expiresAt), now + TOKEN_TTL_SECONDS * 1000);
});

test("meResponse carries every required field and no optional fields", () => {
  const me = meResponse();
  assert.deepEqual(Object.keys(me), [
    "accountBlocked",
    "displayName",
    "email",
    "followersCount",
    "followingCount",
    "phone",
    "status",
    "userUuid",
    "username",
  ]);
  assert.equal(me.accountBlocked, false);
  assert.equal(me.followersCount, 0);
  assert.equal(me.followingCount, 0);
  for (const field of [
    "displayName",
    "email",
    "phone",
    "status",
    "userUuid",
    "username",
  ]) {
    assert.equal(typeof me[field], "string", field);
    assert.notEqual(me[field].length, 0, field);
  }
});

test("twoFactorSetupResponse carries the generated contract fields", () => {
  const setup = twoFactorSetupResponse();
  assert.deepEqual(Object.keys(setup).sort(), ["otpAuthUri", "secret"]);
  assert.equal(setup.secret, FIXTURE_TOTP_SECRET);
  assert.match(setup.secret, /^[A-Z2-7]+$/);
  assert.ok(setup.otpAuthUri.startsWith("otpauth://totp/"));
  assert.ok(setup.otpAuthUri.includes(`secret=${FIXTURE_TOTP_SECRET}`));
});

test("the fixture inbox is the non-empty measured state", () => {
  const rows = JSON.parse(NOTIFICATIONS_LIST_BODY);
  assert.equal(rows.length, 2, "the repeat rule needs two measurable rows");
  assert.deepEqual(
    rows.map((row) => row.isRead),
    [false, false],
    "both rows are unread",
  );
  for (const row of rows) {
    assert.deepEqual(Object.keys(row).sort(), [
      "category",
      "commentUuid",
      "createdAt",
      "isRead",
      "notificationUuid",
      "postUuid",
      "text",
      "type",
    ]);
    assert.equal(typeof row.notificationUuid, "string");
    assert.notEqual(row.text.length, 0);
  }
  assert.deepEqual(JSON.parse(NOTIFICATIONS_UNREAD_BODY), { unreadCount: 2 });
});

test("the fixture recommendation page is the two-card measured state", () => {
  const page = JSON.parse(COMMUNITIES_RECOMMENDED_BODY);
  assert.deepEqual(Object.keys(page).sort(), [
    "expiresAt",
    "generatedAt",
    "items",
  ]);
  assert.equal(
    page.items.length,
    2,
    "the repeat rule needs two measurable rows",
  );
  assert.equal(page.items[0].memberCount, 48);
  assert.equal(page.items[1].memberCount, 0);
  assert.equal(page.items[1].avatarUuid, null);
  for (const card of page.items) {
    assert.deepEqual(Object.keys(card).sort(), [
      "avatarUuid",
      "communityId",
      "memberCount",
      "name",
      "slug",
    ]);
  }
});

test("the fixture community profile is the measured owner state", () => {
  const profile = JSON.parse(COMMUNITIES_PROFILE_BODY);
  assert.deepEqual(Object.keys(profile).sort(), [
    "avatarUuid",
    "communityId",
    "isPrivate",
    "memberCount",
    "name",
    "role",
    "slug",
  ]);
  assert.equal(profile.slug, COMMUNITIES_PROFILE_SLUG);
  assert.equal(profile.name, "Rustaceans");
  assert.equal(profile.memberCount, 48);
  assert.equal(profile.isPrivate, true);
  assert.equal(profile.role, "Owner");
  assert.equal(profile.avatarUuid, null);
});

test("the fixture genre catalog is the source taxonomy", () => {
  const catalog = JSON.parse(MUSIC_CATALOG_BODY);
  assert.deepEqual(Object.keys(catalog), ["genres"]);
  assert.deepEqual(
    catalog.genres.map((genre) => genre.id),
    [
      "pop",
      "hiphop",
      "electronics",
      "rock",
      "instrumental",
      "jazz",
      "folk",
      "rnb",
    ],
  );
  assert.deepEqual(
    catalog.genres.map((genre) => genre.title),
    [
      "Поп",
      "Хип-хоп",
      "Электроника",
      "Рок",
      "Инструментальная",
      "Джаз",
      "Фолк",
      "R&B",
    ],
  );
  assert.deepEqual(
    catalog.genres.map((genre) => genre.trackCount),
    [0, 1, 2, 3, 4, 5, 6, 7],
  );
  for (const genre of catalog.genres) {
    assert.deepEqual(Object.keys(genre).sort(), [
      "id",
      "subgenres",
      "title",
      "trackCount",
    ]);
    assert.deepEqual(genre.subgenres, []);
  }
});

test("the fixture genre page is the measured rock state", () => {
  const page = JSON.parse(MUSIC_GENRE_ROCK_BODY);
  assert.deepEqual(Object.keys(page).sort(), ["collections", "genre"]);
  assert.deepEqual(Object.keys(page.genre).sort(), [
    "id",
    "subgenres",
    "title",
    "trackCount",
  ]);
  assert.equal(page.genre.id, MUSIC_GENRE_ID);
  assert.equal(page.genre.title, "Рок");
  assert.equal(page.genre.trackCount, 6);
  assert.equal(page.genre.subgenres.length, 2);
  assert.deepEqual(
    page.collections.map((collection) => collection.id),
    ["popular", "new"],
  );
  assert.deepEqual(
    page.collections.map((collection) => collection.tracks.length),
    [2, 1],
  );
  const requiredTrackKeys = [
    "artistCredits",
    "artistDisplay",
    "createdAt",
    "durationMs",
    "hasCoverImage",
    "scope",
    "title",
    "trackUuid",
  ].sort();
  for (const collection of page.collections) {
    for (const track of collection.tracks) {
      assert.deepEqual(
        Object.keys(track).sort(),
        requiredTrackKeys,
        "optional track fields stay absent on the wire",
      );
      assert.equal(track.hasCoverImage, false);
      assert.equal(track.scope, "platform");
      assert.equal(track.artistCredits.length, 1);
      assert.equal(track.artistCredits[0].joinerBefore, "");
    }
  }
});

test("classifyRequest maps the upstream routes", () => {
  assert.equal(classifyRequest("POST", "/api/auth/login"), "login");
  assert.equal(classifyRequest("POST", "/api/auth/refresh"), "refresh");
  assert.equal(classifyRequest("POST", "/api/auth/logout"), "logout");
  assert.equal(classifyRequest("GET", "/api/auth/me"), "me");
  assert.equal(
    classifyRequest("GET", "/api/auth/notifications"),
    "notifications",
  );
  assert.equal(
    classifyRequest("GET", "/api/auth/notifications/unread-count"),
    "notifications-unread",
  );
  assert.equal(classifyRequest("GET", "/api/notifications"), "notifications");
  assert.equal(
    classifyRequest("GET", "/api/auth/communities/recommended"),
    "communities-recommended",
  );
  assert.equal(
    classifyRequest(
      "GET",
      `${COMMUNITIES_PROFILE_PATH_PREFIX}${COMMUNITIES_PROFILE_SLUG}`,
    ),
    "communities-profile",
  );
  assert.equal(
    classifyRequest("GET", `${COMMUNITIES_PROFILE_PATH_PREFIX}other`),
    "communities-profile",
  );
  assert.equal(
    classifyRequest(
      "POST",
      `${COMMUNITIES_PROFILE_PATH_PREFIX}${COMMUNITIES_PROFILE_SLUG}`,
    ),
    "not-found",
  );
  assert.equal(
    classifyRequest("GET", "/api/auth/communities/slug"),
    "not-found",
  );
  assert.equal(
    classifyRequest("GET", `${MUSIC_GENRE_PATH_PREFIX}${MUSIC_GENRE_ID}`),
    "music-genre",
  );
  assert.equal(
    classifyRequest("GET", `${MUSIC_GENRE_PATH_PREFIX}other`),
    "music-genre",
  );
  assert.equal(
    classifyRequest("POST", `${MUSIC_GENRE_PATH_PREFIX}${MUSIC_GENRE_ID}`),
    "not-found",
  );
  assert.equal(classifyRequest("GET", MUSIC_CATALOG_PATH), "music-catalog");
  assert.equal(classifyRequest("POST", MUSIC_CATALOG_PATH), "not-found");
  assert.equal(
    classifyRequest("GET", `${MUSIC_ARTIST_PATH_PREFIX}${MUSIC_ARTIST_UUID}`),
    "music-artist",
  );
  assert.equal(
    classifyRequest("GET", `${MUSIC_ARTIST_PATH_PREFIX}other`),
    "music-artist",
  );
  assert.equal(
    classifyRequest(
      "GET",
      `${MUSIC_ARTIST_PATH_PREFIX}${MUSIC_ARTIST_UUID}/tracks`,
    ),
    "music-artist-tracks",
  );
  assert.equal(
    classifyRequest("POST", `${MUSIC_ARTIST_PATH_PREFIX}${MUSIC_ARTIST_UUID}`),
    "not-found",
  );
  assert.equal(
    classifyRequest("GET", `${MUSIC_PLAYLIST_PATH_PREFIX}${MUSIC_PLAYLIST_ID}`),
    "music-playlist",
  );
  assert.equal(
    classifyRequest("GET", `${MUSIC_PLAYLIST_PATH_PREFIX}other`),
    "music-playlist",
  );
  assert.equal(
    classifyRequest(
      "POST",
      `${MUSIC_PLAYLIST_PATH_PREFIX}${MUSIC_PLAYLIST_ID}`,
    ),
    "not-found",
  );
  assert.equal(classifyRequest("GET", "/api/auth/me/2fa"), "not-found");
  assert.equal(classifyRequest("POST", "/api/auth/notifications"), "not-found");
});

test("classifyRequest maps the two-factor enrolment routes", () => {
  assert.equal(
    classifyRequest("POST", "/api/auth/me/2fa/setup"),
    "two-factor-setup",
  );
  assert.equal(
    classifyRequest("POST", "/api/auth/me/2fa/enable"),
    "two-factor-enable",
  );
  assert.equal(
    classifyRequest("DELETE", "/api/auth/me/2fa"),
    "two-factor-disable",
  );
  assert.equal(
    classifyRequest("POST", "/api/auth/me/2fa"),
    "two-factor-disable",
  );
  assert.equal(classifyRequest("GET", "/api/auth/me/2fa"), "not-found");
  assert.equal(classifyRequest("PUT", "/api/auth/me/2fa"), "not-found");
  assert.equal(classifyRequest("GET", "/api/auth/me/2fa/setup"), "not-found");
  assert.equal(
    classifyRequest("POST", "/api/auth/me/2fa/unknown"),
    "not-found",
  );
});

// ---------------------------------------------------------------------------
// HTTP surface
// ---------------------------------------------------------------------------

test("the fixture serves the frozen upstream routes", async (context) => {
  const fixture = await startFixture(0);
  context.after(() => closeFixture(fixture));
  const json = (path) => `${fixture.baseUrl}${path}`;

  const login = await fetch(json("/api/auth/login"), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      email: "alice@example.com",
      password: FIXTURE_PASSWORD,
    }),
  });
  assert.equal(login.status, 200);
  const tokens = await login.json();
  assert.equal(tokens.tokenType, "Bearer");
  assert.equal(tokens.requiresProfileCompletion, false);
  assert.equal(
    login.headers.get("content-type"),
    "application/json; charset=utf-8",
  );

  const refresh = await fetch(json("/api/auth/refresh"), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ refreshToken: tokens.refreshToken }),
  });
  assert.equal(refresh.status, 200);
  const rotated = await refresh.json();
  assert.notEqual(rotated.accessToken, tokens.accessToken);
  assert.notEqual(rotated.refreshToken, tokens.refreshToken);

  const me = await fetch(json("/api/auth/me"));
  assert.equal(me.status, 200);
  assert.equal((await me.json()).username, "alice");

  const list = await fetch(json("/api/auth/notifications"));
  assert.equal(list.status, 200);
  const rows = await list.json();
  assert.equal(rows.length, 2);
  assert.deepEqual(
    rows.map((row) => row.isRead),
    [false, false],
    "the measured state keeps both rows unread",
  );

  const unread = await fetch(json("/api/auth/notifications/unread-count"));
  assert.equal(unread.status, 200);
  assert.deepEqual(await unread.json(), { unreadCount: 2 });

  const alias = await fetch(json("/api/notifications"));
  assert.equal(alias.status, 200);
  assert.deepEqual(await alias.json(), rows);

  const recommended = await fetch(
    json("/api/auth/communities/recommended?take=30"),
  );
  assert.equal(recommended.status, 200);
  const recommendationPage = await recommended.json();
  assert.equal(recommendationPage.items.length, 2);
  assert.equal(recommendationPage.items[0].name, "Rustaceans");

  const logout = await fetch(json("/api/auth/logout"), { method: "POST" });
  assert.equal(logout.status, 204);
  assert.equal(await logout.text(), "");

  const profile = await fetch(
    json(`${COMMUNITIES_PROFILE_PATH_PREFIX}${COMMUNITIES_PROFILE_SLUG}`),
  );
  assert.equal(profile.status, 200);
  assert.deepEqual(await profile.json(), JSON.parse(COMMUNITIES_PROFILE_BODY));

  const missingProfile = await fetch(
    json(`${COMMUNITIES_PROFILE_PATH_PREFIX}quiet-corner`),
  );
  assert.equal(missingProfile.status, 404);
  assert.deepEqual(await missingProfile.json(), { error: "not_found" });

  const catalog = await fetch(json(MUSIC_CATALOG_PATH));
  assert.equal(catalog.status, 200);
  assert.deepEqual(await catalog.json(), JSON.parse(MUSIC_CATALOG_BODY));

  const genre = await fetch(
    json(`${MUSIC_GENRE_PATH_PREFIX}${MUSIC_GENRE_ID}`),
  );
  assert.equal(genre.status, 200);
  assert.deepEqual(await genre.json(), JSON.parse(MUSIC_GENRE_ROCK_BODY));

  const missingGenre = await fetch(json(`${MUSIC_GENRE_PATH_PREFIX}jazz`));
  assert.equal(missingGenre.status, 404);
  assert.deepEqual(await missingGenre.json(), { error: "not_found" });

  const missing = await fetch(json("/api/unknown"));
  assert.equal(missing.status, 404);
  assert.deepEqual(await missing.json(), { error: "not_found" });
});

test("the fixture serves the music artist and playlist reads", async (context) => {
  const fixture = await startFixture(0);
  context.after(() => closeFixture(fixture));
  const url = (path) => `${fixture.baseUrl}${path}`;

  const artist = await fetch(
    url(`${MUSIC_ARTIST_PATH_PREFIX}${MUSIC_ARTIST_UUID}`),
  );
  assert.equal(artist.status, 200);
  assert.deepEqual(await artist.json(), JSON.parse(MUSIC_ARTIST_BODY));

  const missingArtist = await fetch(url(`${MUSIC_ARTIST_PATH_PREFIX}missing`));
  assert.equal(missingArtist.status, 404);
  assert.deepEqual(await missingArtist.json(), { error: "not_found" });

  const tracks = await fetch(
    url(
      `${MUSIC_ARTIST_PATH_PREFIX}${MUSIC_ARTIST_UUID}/tracks?page=2&pageSize=20`,
    ),
  );
  assert.equal(tracks.status, 200);
  const trackPage = await tracks.json();
  const expectedTracks = JSON.parse(MUSIC_ARTIST_TRACKS_BODY);
  assert.deepEqual(trackPage, { ...expectedTracks, page: 2 });

  const missingTracks = await fetch(
    url(`${MUSIC_ARTIST_PATH_PREFIX}missing/tracks`),
  );
  assert.equal(missingTracks.status, 404);
  assert.deepEqual(await missingTracks.json(), { error: "not_found" });

  const playlist = await fetch(
    url(`${MUSIC_PLAYLIST_PATH_PREFIX}${MUSIC_PLAYLIST_ID}`),
  );
  assert.equal(playlist.status, 200);
  assert.deepEqual(await playlist.json(), JSON.parse(MUSIC_PLAYLIST_BODY));

  const missingPlaylist = await fetch(
    url(`${MUSIC_PLAYLIST_PATH_PREFIX}missing`),
  );
  assert.equal(missingPlaylist.status, 404);
  assert.deepEqual(await missingPlaylist.json(), { error: "not_found" });
});

test("the fixture serves the two-factor enrolment routes", async (context) => {
  const fixture = await startFixture(0);
  context.after(() => closeFixture(fixture));
  const url = (path) => `${fixture.baseUrl}${path}`;
  const headers = {
    authorization: "Bearer fixture-access-1",
    "content-type": "application/json",
  };

  const setup = await fetch(url("/api/auth/me/2fa/setup"), {
    method: "POST",
    headers,
    body: JSON.stringify({ password: FIXTURE_PASSWORD }),
  });
  assert.equal(setup.status, 200);
  const enrollment = await setup.json();
  assert.equal(enrollment.secret, FIXTURE_TOTP_SECRET);
  assert.ok(enrollment.otpAuthUri.startsWith("otpauth://totp/"));

  const rejected = await fetch(url("/api/auth/me/2fa/setup"), {
    method: "POST",
    headers,
    body: JSON.stringify({ password: "wrong" }),
  });
  assert.equal(rejected.status, 401);
  assert.deepEqual(await rejected.json(), { error: "invalid_credentials" });

  const malformed = await fetch(url("/api/auth/me/2fa/setup"), {
    method: "POST",
    headers,
    body: "{",
  });
  assert.equal(malformed.status, 400);

  const enabled = await fetch(url("/api/auth/me/2fa/enable"), {
    method: "POST",
    headers,
    body: JSON.stringify({ code: "123456" }),
  });
  assert.equal(enabled.status, 204);
  assert.equal(await enabled.text(), "");

  const disabled = await fetch(url("/api/auth/me/2fa"), {
    method: "DELETE",
    headers,
    body: JSON.stringify({ password: FIXTURE_PASSWORD, code: "123456" }),
  });
  assert.equal(disabled.status, 204);
  assert.equal(await disabled.text(), "");

  const disabledByPost = await fetch(url("/api/auth/me/2fa"), {
    method: "POST",
    headers,
    body: JSON.stringify({ password: FIXTURE_PASSWORD, code: "123456" }),
  });
  assert.equal(disabledByPost.status, 204);

  const enableMalformed = await fetch(url("/api/auth/me/2fa/enable"), {
    method: "POST",
    headers,
    body: "",
  });
  assert.equal(enableMalformed.status, 400);
});

test("the fixture rejects a wrong password without issuing tokens", async (context) => {
  const fixture = await startFixture(0);
  context.after(() => closeFixture(fixture));

  const rejected = await fetch(`${fixture.baseUrl}/api/auth/login`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ email: "alice@example.com", password: "wrong" }),
  });
  assert.equal(rejected.status, 401);
  assert.deepEqual(await rejected.json(), { error: "invalid_credentials" });

  const malformed = await fetch(`${fixture.baseUrl}/api/auth/login`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: "{",
  });
  assert.equal(malformed.status, 400);
});

test("createFixtureServer builds a listenable server without the CLI", async (context) => {
  const server = createFixtureServer();
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  context.after(
    () =>
      new Promise((resolve) => {
        server.close(resolve);
        server.closeIdleConnections?.();
      }),
  );
  const { port } = server.address();
  const response = await fetch(`http://127.0.0.1:${port}/api/auth/me`);
  assert.equal(response.status, 200);
});
