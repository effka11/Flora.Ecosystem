import assert from "node:assert/strict";
import test from "node:test";
import type { feedWire } from "@flora/client-core/contracts";
import { parseFeedPageResponse, type FeedPageDto } from "./social_api";

const WIRE_VIDEO: feedWire.PostVideoDto = {
  videoUuid: "0191a000-0000-7000-8000-0000000000e1",
  status: "ready",
  width: 1920,
  height: 1080,
  durationMs: 42000,
};

const WIRE_REPOSTER: feedWire.FollowedReposterDto = {
  username: "boris_krav",
  displayName: "Boris Kravtsov",
  avatarUuid: null,
  userUuid: "0191a000-0000-7000-8000-0000000000a2",
  accountBlocked: false,
};

const WIRE_POST: feedWire.FeedPostDto = {
  postUuid: "0191a000-0000-7000-8000-000000000001",
  content: "Wire post body.",
  createdAt: "2026-11-17T09:00:00Z",
  authorUserUuid: "0191a000-0000-7000-8000-0000000000a1",
  authorUsername: "anna_moroz",
  authorDisplayName: "Anna Moroz",
  authorAvatarUuid: "0191a000-0000-7000-8000-0000000000b1",
  authorAccountBlocked: false,
  communityId: "0191a000-0000-7000-8000-0000000000c1",
  communityName: "Flora Design",
  communitySlug: "flora-design",
  communityAvatarUuid: null,
  imageUuids: [
    "0191a000-0000-7000-8000-0000000000d1",
    "0191a000-0000-7000-8000-0000000000d2",
  ],
  video: WIRE_VIDEO,
  commentsCount: 3,
  likesCount: 12,
  repostsCount: 1,
  viewsCount: 340,
  liked: true,
  reposted: false,
  hasCommented: true,
  followedReposts: [WIRE_REPOSTER],
};

const WIRE_PAGE: feedWire.FeedPageDto = {
  items: [WIRE_POST],
  nextCursor: "cursor:2026-11-17T08:30:00Z",
  hasMore: true,
  generatedAt: "2026-11-17T09:30:00Z",
  expiresAt: "2026-11-17T09:35:00Z",
};

function pageWithPost(post: unknown): Record<string, unknown> {
  return { ...WIRE_PAGE, items: [post] };
}

test("full wire page parses into a feedWire.FeedPageDto", () => {
  const parsed: feedWire.FeedPageDto = parseFeedPageResponse(WIRE_PAGE);
  // The app-level alias is the wire type; the parser must populate every required field.
  const consumerView: FeedPageDto = parsed;

  assert.deepEqual(consumerView, WIRE_PAGE);
  assert.equal(parsed.items.length, 1);
  const post = parsed.items[0];
  assert.equal(post.postUuid, WIRE_POST.postUuid);
  assert.equal(post.content, WIRE_POST.content);
  assert.equal(post.authorUserUuid, WIRE_POST.authorUserUuid);
  assert.equal(post.communityId, WIRE_POST.communityId);
  assert.equal(post.communityName, WIRE_POST.communityName);
  assert.equal(post.communitySlug, WIRE_POST.communitySlug);
  assert.equal(post.communityAvatarUuid, null);
  assert.equal(post.hasCommented, true);
  assert.deepEqual(post.imageUuids, WIRE_POST.imageUuids);
  assert.deepEqual(post.video, WIRE_VIDEO);
  assert.deepEqual(post.followedReposts, [WIRE_REPOSTER]);
});

test("followedReposts parses null, a non-empty list and an empty list", () => {
  const withNull = parseFeedPageResponse(
    pageWithPost({ ...WIRE_POST, followedReposts: null }),
  );
  assert.equal(withNull.items[0].followedReposts, null);

  const withList = parseFeedPageResponse(
    pageWithPost({ ...WIRE_POST, followedReposts: [WIRE_REPOSTER] }),
  );
  assert.deepEqual(withList.items[0].followedReposts, [WIRE_REPOSTER]);

  const withEmptyList = parseFeedPageResponse(
    pageWithPost({ ...WIRE_POST, followedReposts: [] }),
  );
  assert.equal(withEmptyList.items[0].followedReposts, null);
});

test("video parses null, an object and an unknown status", () => {
  const withoutVideo = parseFeedPageResponse(
    pageWithPost({ ...WIRE_POST, video: null }),
  );
  assert.equal(withoutVideo.items[0].video, null);

  const withVideo = parseFeedPageResponse(pageWithPost(WIRE_POST));
  assert.deepEqual(withVideo.items[0].video, WIRE_VIDEO);

  const unknownStatus = parseFeedPageResponse(
    pageWithPost({ ...WIRE_POST, video: { ...WIRE_VIDEO, status: "queued" } }),
  );
  assert.deepEqual(unknownStatus.items[0].video, { ...WIRE_VIDEO, status: "processing" });
});

test("legacy PascalCase feed pages still parse", () => {
  const legacy = {
    Items: [
      {
        PostUuid: "legacy-post",
        Content: "Legacy body.",
        CreatedAt: "2026-11-17T08:00:00Z",
        AuthorUserUuid: "legacy-user",
        AuthorUsername: "legacy_author",
        AuthorDisplayName: "Legacy Author",
        AuthorAvatarUuid: null,
        AuthorAccountBlocked: true,
        CommunityId: "legacy-community",
        CommunityName: "Legacy Community",
        CommunitySlug: "legacy-community",
        CommunityAvatarUuid: null,
        ImageUuids: ["legacy-image"],
        Video: {
          VideoUuid: "legacy-video",
          Status: "processing",
          Width: 640,
          Height: 360,
          DurationMs: 1500,
        },
        CommentsCount: 2,
        LikesCount: 5,
        RepostsCount: 1,
        ViewsCount: 9,
        Liked: true,
        Reposted: true,
        HasCommented: true,
        FollowedReposts: [
          {
            Username: "legacy_reposter",
            DisplayName: "Legacy Reposter",
            AvatarUuid: null,
            UserUuid: "legacy-reposter-uuid",
            AccountBlocked: false,
          },
        ],
      },
    ],
    NextCursor: "legacy-cursor",
    HasMore: true,
    GeneratedAt: "2026-11-17T08:00:00Z",
    ExpiresAt: "2026-11-17T08:05:00Z",
  };

  const parsed: feedWire.FeedPageDto = parseFeedPageResponse(legacy);
  assert.equal(parsed.nextCursor, "legacy-cursor");
  assert.equal(parsed.hasMore, true);
  assert.equal(parsed.generatedAt, "2026-11-17T08:00:00Z");
  assert.equal(parsed.expiresAt, "2026-11-17T08:05:00Z");
  assert.equal(parsed.items.length, 1);
  const post = parsed.items[0];
  assert.equal(post.postUuid, "legacy-post");
  assert.equal(post.authorUserUuid, "legacy-user");
  assert.equal(post.authorAccountBlocked, true);
  assert.equal(post.content, "Legacy body.");
  assert.equal(post.communityId, "legacy-community");
  assert.equal(post.likesCount, 5);
  assert.equal(post.hasCommented, true);
  assert.deepEqual(post.video, {
    videoUuid: "legacy-video",
    status: "processing",
    width: 640,
    height: 360,
    durationMs: 1500,
  });
  assert.deepEqual(post.followedReposts, [
    {
      username: "legacy_reposter",
      displayName: "Legacy Reposter",
      avatarUuid: null,
      userUuid: "legacy-reposter-uuid",
      accountBlocked: false,
    },
  ]);
});

test("missing wire values yield the required null and empty defaults", () => {
  const parsed: feedWire.FeedPageDto = parseFeedPageResponse({
    items: [{ postUuid: "bare-post" }],
    hasMore: false,
  });

  assert.deepEqual(parsed, {
    items: [
      {
        postUuid: "bare-post",
        content: "",
        createdAt: "",
        authorUserUuid: "",
        authorUsername: "",
        authorDisplayName: "",
        authorAvatarUuid: null,
        authorAccountBlocked: false,
        communityId: null,
        communityName: null,
        communitySlug: null,
        communityAvatarUuid: null,
        imageUuids: [],
        video: null,
        commentsCount: 0,
        likesCount: 0,
        repostsCount: 0,
        viewsCount: 0,
        liked: false,
        reposted: false,
        hasCommented: false,
        followedReposts: null,
      },
    ],
    nextCursor: null,
    hasMore: false,
    generatedAt: "",
    expiresAt: "",
  });

  assert.deepEqual(parseFeedPageResponse(null), {
    items: [],
    nextCursor: null,
    hasMore: false,
    generatedAt: "",
    expiresAt: "",
  });
});
