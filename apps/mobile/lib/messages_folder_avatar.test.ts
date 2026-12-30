import { describe, expect, it } from "vitest";
import { safeGroupAvatarUri } from "@/lib/messages_folder_avatar";

describe("safeGroupAvatarUri", () => {
  it("keeps absolute https URLs", () => {
    expect(safeGroupAvatarUri("https://social.flora-s.net/api/media/avatar.jpg")).toBe(
      "https://social.flora-s.net/api/media/avatar.jpg",
    );
    expect(safeGroupAvatarUri("https://cdn.example/a.png")).toBe("https://cdn.example/a.png");
  });

  it("rejects local schemes and non-https URLs", () => {
    for (const uri of [
      "file://a.jpg",
      "file:///data/user/0/social.flora.mobile/files/secret.jpg",
      "content://media/external/images/1",
      "javascript:alert(1)",
      "data:image/svg+xml,<svg/>",
      "http://social.flora-s.net/a.jpg",
      "//evil.example/a.jpg",
      "not a url",
      "",
      "   ",
      null,
      undefined,
    ]) {
      expect(safeGroupAvatarUri(uri), String(uri)).toBeNull();
    }
  });

  it("rejects credentials, non-default ports and oversized URIs", () => {
    expect(safeGroupAvatarUri("https://user:pass@social.flora-s.net/a.jpg")).toBeNull();
    expect(safeGroupAvatarUri("https://social.flora-s.net:8443/a.jpg")).toBeNull();
    expect(safeGroupAvatarUri(`https://social.flora-s.net/${"a".repeat(600)}`)).toBeNull();
  });
});
