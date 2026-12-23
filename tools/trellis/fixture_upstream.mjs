#!/usr/bin/env node
// Local upstream fixture for the client trellis measurement harness.
//
// This is a measurement fixture, never a production server: it accepts one
// fixed password, issues fake tokens and serves an empty inbox so a live shell
// can render authenticated Tier 1 surfaces without flora-api.
//
//   node tools/trellis/fixture_upstream.mjs [--port 5290]
//
// The only accepted login password is `secret` (FIXTURE_PASSWORD): a wrong
// password answers 401 so the measurement harness can prove its failure path.
//
// Routes (JSON):
//   POST /api/auth/login                         -> 200 LoginResponse (401 on a wrong password)
//   POST /api/auth/refresh                       -> 200 rotated LoginResponse
//   POST /api/auth/logout                        -> 204
//   GET  /api/auth/me                            -> 200 MeResponse
//   POST /api/auth/me/2fa/setup                  -> 200 TwoFactorSetupResponse (401 on a wrong password)
//   POST /api/auth/me/2fa/enable                 -> 204 (enrolment confirmed)
//   DELETE|POST /api/auth/me/2fa                 -> 204 (enrolment disabled)
//   GET  /api/auth/notifications                 -> 200 [two unread items]
//   GET  /api/auth/notifications/unread-count    -> 200 {"unreadCount":2}
//   GET  /api/notifications                      -> 200 [two unread items] (alias)
//   GET  /api/auth/communities/recommended       -> 200 RecommendedCommunitiesDto (two cards)
//   GET  /api/auth/communities/slug/{slug}       -> 200 CommunityProfileDto (`rustaceans`), else 404
//   GET  /api/music/genres                       -> 200 MusicGenreCatalogDto (eight genres)
//   GET  /api/music/genres/{genreId}             -> 200 MusicGenrePageDto (`rock`), else 404
//   GET  /api/music/artists/{uuid}               -> 200 MusicArtistDto (one artist), else 404
//   GET  /api/music/artists/{uuid}/tracks        -> 200 PagedMusicTracksDto (two tracks), else 404
//   GET  /api/music/playlists/{id}               -> 200 MusicPlaylistDetailDto (`playlist-favorites`), else 404
//   anything else                                -> 404 {"error":"not_found"}
//
// Exit codes: 0 on --help or SIGINT/SIGTERM; 2 bad arguments or bind failure.

import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const DEFAULT_PORT = 5290;
/** The only password this fixture accepts; measurement use only. */
export const FIXTURE_PASSWORD = "secret";
export const TOKEN_TTL_SECONDS = 3600;
/** Fixed TOTP secret the fixture issues; measurement use only. */
export const FIXTURE_TOTP_SECRET = "JBSWY3DPEHPK3PXP";

const LOGIN_PATH = "/api/auth/login";
const REFRESH_PATH = "/api/auth/refresh";
const LOGOUT_PATH = "/api/auth/logout";
const ME_PATH = "/api/auth/me";
const TWO_FACTOR_SETUP_PATH = "/api/auth/me/2fa/setup";
const TWO_FACTOR_ENABLE_PATH = "/api/auth/me/2fa/enable";
const TWO_FACTOR_PATH = "/api/auth/me/2fa";
const NOTIFICATIONS_PATH = "/api/auth/notifications";
const NOTIFICATIONS_UNREAD_PATH = "/api/auth/notifications/unread-count";
const NOTIFICATIONS_ALIAS_PATH = "/api/notifications";
const COMMUNITIES_RECOMMENDED_PATH = "/api/auth/communities/recommended";
export const COMMUNITIES_PROFILE_PATH_PREFIX = "/api/auth/communities/slug/";
/** The only slug this fixture serves a profile for. */
export const COMMUNITIES_PROFILE_SLUG = "rustaceans";
export const MUSIC_CATALOG_PATH = "/api/music/genres";
export const MUSIC_GENRE_PATH_PREFIX = "/api/music/genres/";
/** The only genre id this fixture serves a page for. */
export const MUSIC_GENRE_ID = "rock";
export const MUSIC_ARTIST_PATH_PREFIX = "/api/music/artists/";
/** The only artist uuid this fixture serves. */
export const MUSIC_ARTIST_UUID = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
export const MUSIC_PLAYLIST_PATH_PREFIX = "/api/music/playlists/";
/** The only playlist id this fixture serves. */
export const MUSIC_PLAYLIST_ID = "playlist-favorites";

const MAX_BODY_BYTES = 16 * 1024;

const USAGE = [
  "usage: node tools/trellis/fixture_upstream.mjs [options]",
  "  --port <int>  loopback port to listen on (default 5290)",
  "  --help        print this help",
].join("\n");

/**
 * Parses the fixture CLI.
 * Returns `{ok: true, options}` or `{ok: false, message}`.
 */
export function parseArguments(argv) {
  const options = { help: false, port: DEFAULT_PORT };
  let portGiven = false;

  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--help") {
      options.help = true;
      continue;
    }
    if (argument !== "--port") {
      return { ok: false, message: `unknown argument: ${argument}` };
    }
    if (portGiven) {
      return { ok: false, message: "--port given more than once" };
    }
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("--")) {
      return { ok: false, message: "--port needs a value" };
    }
    if (!/^\d+$/.test(value)) {
      return { ok: false, message: "--port must be an integer" };
    }
    const port = Number(value);
    if (!Number.isSafeInteger(port) || port < 0 || port > 65535) {
      return { ok: false, message: "--port must be between 0 and 65535" };
    }
    portGiven = true;
    options.port = port;
    index += 1;
  }

  return { ok: true, options };
}

/** Login/refresh response with the exact generated contract field names. */
export function loginResponse({ now = Date.now(), sequence = 1 } = {}) {
  return {
    accessToken: `fixture-access-${sequence}`,
    refreshToken: `fixture-refresh-${sequence}`,
    tokenType: "Bearer",
    expiresAt: new Date(now + TOKEN_TTL_SECONDS * 1000).toISOString(),
    requiresProfileCompletion: false,
  };
}

/** `GET /api/auth/me` response with every required field and no optionals. */
export function meResponse() {
  return {
    accountBlocked: false,
    displayName: "Alice Fixture",
    email: "alice@example.com",
    followersCount: 0,
    followingCount: 0,
    phone: "+10000000000",
    status: "Measuring trellis",
    userUuid: "11111111-1111-4111-8111-111111111111",
    username: "alice",
  };
}

/** `POST /api/auth/me/2fa/setup` response; both fields are required. */
export function twoFactorSetupResponse() {
  return {
    secret: FIXTURE_TOTP_SECRET,
    otpAuthUri: `otpauth://totp/Flora:alice@example.com?secret=${FIXTURE_TOTP_SECRET}&issuer=Flora`,
  };
}

/**
 * Inbox rows and counter as the generated DTOs accept them.
 *
 * The client trellis conformance pass needs a non-empty inbox: two rows make
 * the repeat rule measurable (row 0 and row 1) and `unreadCount` 2 keeps the
 * unread badge visible in the measured state.
 */
export const NOTIFICATIONS_LIST_BODY = JSON.stringify([
  {
    notificationUuid: "44444444-4444-4444-8444-444444444444",
    type: "like",
    category: "social",
    text: "Alice liked your post",
    createdAt: "2026-11-24T10:00:00Z",
    isRead: false,
    postUuid: "8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d",
    commentUuid: null,
  },
  {
    notificationUuid: "55555555-5555-4555-8555-555555555555",
    type: "follow",
    category: "social",
    text: "Bob started following you",
    createdAt: "2026-11-24T09:00:00Z",
    isRead: false,
    postUuid: null,
    commentUuid: null,
  },
]);
export const NOTIFICATIONS_UNREAD_BODY = '{"unreadCount":2}';

/**
 * Recommendation page for the `/communities` conformance pass.
 *
 * Two cards make the repeat rows measurable; the second card has no avatar so
 * the nullable field stays exercised and the member counter reaches zero.
 */
export const COMMUNITIES_RECOMMENDED_BODY = JSON.stringify({
  items: [
    {
      avatarUuid: "9d7c0f2e-5a3b-4c8d-8e1f-2b3a4c5d6e7f",
      communityId: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11",
      memberCount: 48,
      name: "Rustaceans",
      slug: "rustaceans",
    },
    {
      avatarUuid: null,
      communityId: "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22",
      memberCount: 0,
      name: "Quiet Corner",
      slug: "quiet-corner",
    },
  ],
  generatedAt: "2026-12-13T10:00:00.000Z",
  expiresAt: "2026-12-13T10:05:00.000Z",
});

/**
 * Community profile for `/communities/{slug}` conformance.
 *
 * The owner sees the private flag, so the measured page carries the privacy
 * note; the member counter matches the first recommended card.
 */
export const COMMUNITIES_PROFILE_BODY = JSON.stringify({
  avatarUuid: null,
  communityId: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11",
  isPrivate: true,
  memberCount: 48,
  name: "Rustaceans",
  role: "Owner",
  slug: COMMUNITIES_PROFILE_SLUG,
});

/**
 * Genre catalog for `/music` conformance.
 *
 * The eight genres repeat the source taxonomy order and titles; the track
 * counters run 0..7 so every card title is measurable, and every subgenre
 * list stays empty exactly as the generated `MusicGenreDto` allows.
 */
export const MUSIC_CATALOG_BODY = JSON.stringify({
  genres: [
    { id: "pop", title: "Поп", trackCount: 0, subgenres: [] },
    { id: "hiphop", title: "Хип-хоп", trackCount: 1, subgenres: [] },
    { id: "electronics", title: "Электроника", trackCount: 2, subgenres: [] },
    { id: "rock", title: "Рок", trackCount: 3, subgenres: [] },
    {
      id: "instrumental",
      title: "Инструментальная",
      trackCount: 4,
      subgenres: [],
    },
    { id: "jazz", title: "Джаз", trackCount: 5, subgenres: [] },
    { id: "folk", title: "Фолк", trackCount: 6, subgenres: [] },
    { id: "rnb", title: "R&B", trackCount: 7, subgenres: [] },
  ],
});

/**
 * Genre page for `/music/genre/{genreId}` conformance.
 *
 * Two subgenres make the chip repeat measurable, and the two collections keep
 * the declared popular/fresh boxes populated; optional track fields are absent
 * exactly as the generated `MusicTrackDto` expects them on the wire.
 */
export const MUSIC_GENRE_ROCK_BODY = JSON.stringify({
  genre: {
    id: MUSIC_GENRE_ID,
    title: "Рок",
    trackCount: 6,
    subgenres: [
      { id: "indie", title: "Инди", trackCount: 2 },
      { id: "punk", title: "Панк", trackCount: 2 },
    ],
  },
  collections: [
    {
      id: "popular",
      title: "Популярное",
      tracks: [
        {
          trackUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
          scope: "platform",
          title: "Ночной город",
          artistDisplay: "Аврора",
          artistCredits: [
            {
              artistUuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
              displayName: "Аврора",
              joinerBefore: "",
            },
          ],
          hasCoverImage: false,
          durationMs: 225000,
          createdAt: "2026-12-01T10:00:00.000Z",
        },
        {
          trackUuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
          scope: "platform",
          title: "Тихий дождь",
          artistDisplay: "Моно",
          artistCredits: [
            {
              artistUuid: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
              displayName: "Моно",
              joinerBefore: "",
            },
          ],
          hasCoverImage: false,
          durationMs: 198000,
          createdAt: "2026-12-01T09:00:00.000Z",
        },
      ],
    },
    {
      id: "new",
      title: "Новое",
      tracks: [
        {
          trackUuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
          scope: "platform",
          title: "Первый свет",
          artistDisplay: "Аврора",
          artistCredits: [
            {
              artistUuid: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
              displayName: "Аврора",
              joinerBefore: "",
            },
          ],
          hasCoverImage: false,
          durationMs: 241000,
          createdAt: "2026-12-02T10:00:00.000Z",
        },
      ],
    },
  ],
});

/**
 * Artist read for `/music/artist/{uuid}` conformance.
 *
 * The linked user and the non-zero track counter exercise the optional field
 * and the unsigned counter of the generated `MusicArtistDto`.
 */
export const MUSIC_ARTIST_BODY = JSON.stringify({
  artistUuid: MUSIC_ARTIST_UUID,
  displayName: "Аврора",
  linkedUserUuid: "11111111-1111-4111-8111-111111111111",
  createdByUserUuid: "11111111-1111-4111-8111-111111111111",
  tracksCount: 2,
  hasCoverImage: false,
});

/**
 * Artist track page for `/music/artist/{uuid}` conformance.
 *
 * Two tracks and `totalCount: 2` make the page repeat measurable; the page
 * and size are echoed from the query so the shell query passthrough is visible.
 */
export const MUSIC_ARTIST_TRACKS_BODY = JSON.stringify({
  tracks: [
    {
      trackUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      scope: "platform",
      title: "Ночной город",
      artistDisplay: "Аврора",
      artistCredits: [
        {
          artistUuid: MUSIC_ARTIST_UUID,
          displayName: "Аврора",
          joinerBefore: "",
        },
      ],
      hasCoverImage: false,
      durationMs: 225000,
      createdAt: "2026-12-01T10:00:00.000Z",
    },
    {
      trackUuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
      scope: "platform",
      title: "Первый свет",
      artistDisplay: "Аврора",
      artistCredits: [
        {
          artistUuid: MUSIC_ARTIST_UUID,
          displayName: "Аврора",
          joinerBefore: "",
        },
      ],
      hasCoverImage: false,
      durationMs: 241000,
      createdAt: "2026-12-02T10:00:00.000Z",
    },
  ],
  totalCount: 2,
  page: 1,
  pageSize: 20,
});

/**
 * Playlist detail for `/music/playlist/{id}` conformance.
 *
 * The cover color and one track exercise the optional field and the non-empty
 * track list of the generated `MusicPlaylistDetailDto`.
 */
export const MUSIC_PLAYLIST_BODY = JSON.stringify({
  id: MUSIC_PLAYLIST_ID,
  title: "Избранное",
  trackCount: 1,
  kind: "custom",
  variant: "grid",
  canDelete: true,
  coverColorId: "aurora",
  tracks: [
    {
      trackUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      scope: "platform",
      title: "Ночной город",
      artistDisplay: "Аврора",
      artistCredits: [
        {
          artistUuid: MUSIC_ARTIST_UUID,
          displayName: "Аврора",
          joinerBefore: "",
        },
      ],
      hasCoverImage: false,
      durationMs: 225000,
      createdAt: "2026-12-01T10:00:00.000Z",
    },
  ],
});
export function classifyRequest(method, pathname) {
  if (method === "POST" && pathname === LOGIN_PATH) return "login";
  if (method === "POST" && pathname === REFRESH_PATH) return "refresh";
  if (method === "POST" && pathname === LOGOUT_PATH) return "logout";
  if (method === "GET" && pathname === ME_PATH) return "me";
  if (method === "POST" && pathname === TWO_FACTOR_SETUP_PATH)
    return "two-factor-setup";
  if (method === "POST" && pathname === TWO_FACTOR_ENABLE_PATH)
    return "two-factor-enable";
  if (
    (method === "DELETE" || method === "POST") &&
    pathname === TWO_FACTOR_PATH
  ) {
    return "two-factor-disable";
  }
  if (method === "GET" && pathname === NOTIFICATIONS_PATH)
    return "notifications";
  if (method === "GET" && pathname === NOTIFICATIONS_UNREAD_PATH) {
    return "notifications-unread";
  }
  if (method === "GET" && pathname === NOTIFICATIONS_ALIAS_PATH) {
    return "notifications";
  }
  if (method === "GET" && pathname === COMMUNITIES_RECOMMENDED_PATH) {
    return "communities-recommended";
  }
  if (
    method === "GET" &&
    pathname.startsWith(COMMUNITIES_PROFILE_PATH_PREFIX)
  ) {
    return "communities-profile";
  }
  if (method === "GET" && pathname === MUSIC_CATALOG_PATH) {
    return "music-catalog";
  }
  if (method === "GET" && pathname.startsWith(MUSIC_GENRE_PATH_PREFIX)) {
    return "music-genre";
  }
  if (method === "GET" && pathname.startsWith(MUSIC_ARTIST_PATH_PREFIX)) {
    // The track page shares the artist prefix, so the `/tracks` suffix is
    // classified before the single-artist root.
    if (pathname.endsWith("/tracks")) return "music-artist-tracks";
    return "music-artist";
  }
  if (method === "GET" && pathname.startsWith(MUSIC_PLAYLIST_PATH_PREFIX)) {
    return "music-playlist";
  }
  return "not-found";
}

function sendJson(response, status, body) {
  const payload = `${JSON.stringify(body)}\n`;
  response.writeHead(status, {
    "content-type": "application/json; charset=utf-8",
    "content-length": Buffer.byteLength(payload),
    "cache-control": "no-store",
  });
  response.end(payload);
}

function sendEmpty(response, status) {
  response.writeHead(status, { "cache-control": "no-store" });
  response.end();
}

async function readBody(request) {
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    if (size > MAX_BODY_BYTES) {
      throw new Error("request body too large");
    }
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

async function readCredentials(request) {
  const text = await readBody(request);
  if (text.trim().length === 0) return null;
  try {
    const parsed = JSON.parse(text);
    return typeof parsed === "object" && parsed !== null ? parsed : null;
  } catch {
    return null;
  }
}

/**
 * Builds the fixture HTTP server without listening.
 * @param {{now?: () => number}} [clock]
 */
export function createFixtureServer({ now = () => Date.now() } = {}) {
  let sequence = 0;
  return createServer(async (request, response) => {
    try {
      const url = new URL(request.url ?? "/", "http://fixture.invalid");
      const route = classifyRequest(request.method ?? "GET", url.pathname);
      switch (route) {
        case "login": {
          const credentials = await readCredentials(request);
          if (credentials === null) {
            sendJson(response, 400, { error: "bad_request" });
            return;
          }
          if (credentials.password !== FIXTURE_PASSWORD) {
            sendJson(response, 401, { error: "invalid_credentials" });
            return;
          }
          sequence += 1;
          sendJson(response, 200, loginResponse({ now: now(), sequence }));
          return;
        }
        case "refresh": {
          sequence += 1;
          sendJson(response, 200, loginResponse({ now: now(), sequence }));
          return;
        }
        case "logout":
          sendEmpty(response, 204);
          return;
        case "me":
          sendJson(response, 200, meResponse());
          return;
        case "two-factor-setup": {
          const credentials = await readCredentials(request);
          if (credentials === null) {
            sendJson(response, 400, { error: "bad_request" });
            return;
          }
          if (credentials.password !== FIXTURE_PASSWORD) {
            sendJson(response, 401, { error: "invalid_credentials" });
            return;
          }
          sendJson(response, 200, twoFactorSetupResponse());
          return;
        }
        case "two-factor-enable":
        case "two-factor-disable": {
          const payload = await readCredentials(request);
          if (payload === null) {
            sendJson(response, 400, { error: "bad_request" });
            return;
          }
          sendEmpty(response, 204);
          return;
        }
        case "notifications":
          sendJson(response, 200, JSON.parse(NOTIFICATIONS_LIST_BODY));
          return;
        case "notifications-unread":
          sendJson(response, 200, JSON.parse(NOTIFICATIONS_UNREAD_BODY));
          return;
        case "communities-recommended":
          sendJson(response, 200, JSON.parse(COMMUNITIES_RECOMMENDED_BODY));
          return;
        case "communities-profile": {
          const slug = url.pathname.slice(
            COMMUNITIES_PROFILE_PATH_PREFIX.length,
          );
          if (slug === COMMUNITIES_PROFILE_SLUG) {
            sendJson(response, 200, JSON.parse(COMMUNITIES_PROFILE_BODY));
          } else {
            sendJson(response, 404, { error: "not_found" });
          }
          return;
        }
        case "music-catalog":
          sendJson(response, 200, JSON.parse(MUSIC_CATALOG_BODY));
          return;
        case "music-genre": {
          const genreId = url.pathname.slice(MUSIC_GENRE_PATH_PREFIX.length);
          if (genreId === MUSIC_GENRE_ID) {
            sendJson(response, 200, JSON.parse(MUSIC_GENRE_ROCK_BODY));
          } else {
            sendJson(response, 404, { error: "not_found" });
          }
          return;
        }
        case "music-artist": {
          const artistUuid = url.pathname.slice(
            MUSIC_ARTIST_PATH_PREFIX.length,
          );
          if (artistUuid === MUSIC_ARTIST_UUID) {
            sendJson(response, 200, JSON.parse(MUSIC_ARTIST_BODY));
          } else {
            sendJson(response, 404, { error: "not_found" });
          }
          return;
        }
        case "music-artist-tracks": {
          const rest = url.pathname.slice(MUSIC_ARTIST_PATH_PREFIX.length);
          const artistUuid = rest.slice(0, -"tracks".length - 1);
          if (artistUuid === MUSIC_ARTIST_UUID) {
            const body = JSON.parse(MUSIC_ARTIST_TRACKS_BODY);
            const page = url.searchParams.get("page");
            const pageSize = url.searchParams.get("pageSize");
            if (page !== null) body.page = Number(page);
            if (pageSize !== null) body.pageSize = Number(pageSize);
            sendJson(response, 200, body);
          } else {
            sendJson(response, 404, { error: "not_found" });
          }
          return;
        }
        case "music-playlist": {
          const playlistId = url.pathname.slice(
            MUSIC_PLAYLIST_PATH_PREFIX.length,
          );
          if (playlistId === MUSIC_PLAYLIST_ID) {
            sendJson(response, 200, JSON.parse(MUSIC_PLAYLIST_BODY));
          } else {
            sendJson(response, 404, { error: "not_found" });
          }
          return;
        }
        default:
          sendJson(response, 404, { error: "not_found" });
      }
    } catch {
      if (!response.headersSent) {
        sendJson(response, 400, { error: "bad_request" });
      } else {
        response.destroy();
      }
    }
  });
}

/** Listens on loopback and resolves with the bound port. */
export function listen(server, port) {
  return new Promise((resolve, reject) => {
    const onError = (error) => {
      server.removeListener("listening", onListening);
      reject(error);
    };
    const onListening = () => {
      server.removeListener("error", onError);
      resolve(server.address().port);
    };
    server.once("error", onError);
    server.once("listening", onListening);
    server.listen(port, "127.0.0.1");
  });
}

/** Starts a fixture on an ephemeral or explicit port (tests and CLI). */
export async function startFixture(port = 0) {
  const server = createFixtureServer();
  const boundPort = await listen(server, port);
  return { server, port: boundPort, baseUrl: `http://127.0.0.1:${boundPort}` };
}

function closeServer(server) {
  return new Promise((resolve) => {
    server.close(() => resolve());
    server.closeIdleConnections?.();
  });
}

/** CLI entry point; resolves with the process exit code. */
export async function main(argv) {
  const parsed = parseArguments(argv);
  if (!parsed.ok) {
    console.error(`fixture_upstream: ${parsed.message}`);
    console.error(USAGE);
    return 2;
  }
  if (parsed.options.help) {
    console.log(USAGE);
    return 0;
  }

  let server;
  try {
    server = createFixtureServer();
    const boundPort = await listen(server, parsed.options.port);
    console.log(`fixture_upstream: http://127.0.0.1:${boundPort}`);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.error(
      `fixture_upstream: cannot listen on port ${parsed.options.port}: ${message}`,
    );
    return 2;
  }

  await new Promise((resolve) => {
    process.once("SIGINT", resolve);
    process.once("SIGTERM", resolve);
  });
  await closeServer(server);
  return 0;
}

const isMain =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  main(process.argv.slice(2))
    .then((code) => {
      process.exitCode = code;
    })
    .catch((error) => {
      const message = error instanceof Error ? error.message : String(error);
      console.error(`fixture_upstream: ${message}`);
      process.exitCode = 2;
    });
}
