import { describe, expect, it } from "vitest";
import { decryptAesGcmBlob, encryptAesGcmBlob } from "./aes_gcm.js";

describe("AES-GCM media crypto", () => {
  it("roundtrips a blob with WebCrypto", async () => {
    const subtle = globalThis.crypto.subtle;
    const source = new Blob(["voice-payload"], { type: "audio/aac" });
    const enc = await encryptAesGcmBlob(subtle, source, "audio/aac");
    const dec = await decryptAesGcmBlob(subtle, {
      encryptedBlob: enc.encryptedBlob,
      keyBase64Url: enc.keyBase64Url,
      nonceBase64Url: enc.nonceBase64Url,
      contentType: enc.contentType,
    });
    expect(await dec.text()).toBe("voice-payload");
  });

  it("downgrades active-document content types to octet-stream", async () => {
    const subtle = globalThis.crypto.subtle;
    const source = new Blob(["<script>alert(1)</script>"], { type: "text/html" });
    const enc = await encryptAesGcmBlob(subtle, source, "text/html;charset=utf-8");
    expect(enc.contentType).toBe("application/octet-stream");
    const svg = await decryptAesGcmBlob(subtle, {
      encryptedBlob: enc.encryptedBlob,
      keyBase64Url: enc.keyBase64Url,
      nonceBase64Url: enc.nonceBase64Url,
      contentType: "image/svg+xml",
    });
    expect(svg.type).toBe("application/octet-stream");
    const audio = await decryptAesGcmBlob(subtle, {
      encryptedBlob: enc.encryptedBlob,
      keyBase64Url: enc.keyBase64Url,
      nonceBase64Url: enc.nonceBase64Url,
      contentType: "Audio/AAC; codecs=mp4a",
    });
    expect(audio.type).toBe("audio/aac");
  });
});
