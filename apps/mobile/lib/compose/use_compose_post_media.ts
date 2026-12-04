import { getInfoAsync } from "expo-file-system";
import { FloraCameraError, pickImage, type FloraCameraAsset } from "flora-camera";
import { useCallback, useState } from "react";
import { Image } from "react-native-compressor";
import {
  MAX_POST_IMAGE_BYTES,
  MAX_POST_IMAGES,
  MAX_POST_VIDEO_BYTES,
} from "@/lib/compose/compose_modes";
import type { ComposeUploadFile } from "@/lib/compose/post_media_upload";

const ALLOWED_IMAGE_TYPES = new Set(["image/jpeg", "image/png", "image/webp"]);
const ALLOWED_VIDEO_TYPES = new Set([
  "video/mp4",
  "video/quicktime",
  "video/webm",
  "video/x-matroska",
]);

export type DraftPostImage = {
  id: string;
  uri: string;
  contentType: string;
  fileName: string;
  preparing: boolean;
  /** Already stored on the post — skip upload. */
  existingUuid?: string;
};

export type DraftPostVideo = {
  id: string;
  uri: string;
  contentType: string;
  fileName: string;
  existingUuid?: string;
};

function newDraftId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Russian copy for gallery picker failures; the module's own messages are English. */
function galleryPickError(error: unknown): string {
  if (error instanceof FloraCameraError) {
    if (error.code === "module_unavailable") return "Галерея недоступна на устройстве.";
    if (error.code === "permission_denied") return "Нужен доступ к галерее.";
  }
  return "Не удалось открыть галерею.";
}

export function normalizeImageMime(mimeType?: string | null, fileName?: string | null): string | null {
  const raw = (mimeType ?? "").toLowerCase().split(";")[0].trim();
  if (ALLOWED_IMAGE_TYPES.has(raw)) return raw;
  const ext = (fileName ?? "").split(".").pop()?.toLowerCase();
  if (ext === "jpg" || ext === "jpeg") return "image/jpeg";
  if (ext === "png") return "image/png";
  if (ext === "webp") return "image/webp";
  return null;
}

export function normalizeVideoMime(mimeType?: string | null, fileName?: string | null): string | null {
  const raw = (mimeType ?? "").toLowerCase().split(";")[0].trim();
  if (ALLOWED_VIDEO_TYPES.has(raw)) return raw;
  const name = (fileName ?? "").toLowerCase();
  if (name.endsWith(".mp4") || name.endsWith(".m4v")) return "video/mp4";
  if (name.endsWith(".mov")) return "video/quicktime";
  if (name.endsWith(".webm")) return "video/webm";
  if (name.endsWith(".mkv")) return "video/x-matroska";
  return null;
}

function fileNameForImageType(type: string): string {
  if (type === "image/png") return "photo.png";
  if (type === "image/webp") return "photo.webp";
  return "photo.jpg";
}

async function fileSize(uri: string): Promise<number | null> {
  try {
    const info = await getInfoAsync(uri);
    if (!info.exists || typeof info.size !== "number") return null;
    return info.size;
  } catch {
    return null;
  }
}

async function preparePostImage(asset: FloraCameraAsset): Promise<ComposeUploadFile> {
  const initialType = normalizeImageMime(asset.mimeType, asset.fileName);
  if (!initialType) throw new Error("Поддерживаются JPEG, PNG и WebP до 5 МБ.");

  let uri = asset.uri;
  let type = initialType;
  const initialSize = await fileSize(asset.uri);
  if (initialSize == null || initialSize > MAX_POST_IMAGE_BYTES * 0.9) {
    try {
      uri = await Image.compress(asset.uri, {
        maxWidth: 2048,
        maxHeight: 2048,
        quality: 0.88,
        output: "jpg",
      });
      type = "image/jpeg";
    } catch {
      uri = asset.uri;
      type = initialType;
    }
  }

  const size = await fileSize(uri);
  if (size != null && size > MAX_POST_IMAGE_BYTES) {
    throw new Error("Фото слишком большое даже после сжатия.");
  }

  return { uri, mimeType: type, fileName: fileNameForImageType(type) };
}

export function useComposePostMedia() {
  const [images, setImages] = useState<DraftPostImage[]>([]);
  const [video, setVideo] = useState<DraftPostVideo | null>(null);

  const clearMedia = useCallback(() => {
    setImages([]);
    setVideo(null);
  }, []);

  const removeImageAt = useCallback((index: number) => {
    setImages((prev) => prev.filter((_, i) => i !== index));
  }, []);

  const clearVideo = useCallback(() => {
    setVideo(null);
  }, []);

  const resetMedia = useCallback((nextImages: DraftPostImage[], nextVideo: DraftPostVideo | null) => {
    setImages(nextImages);
    setVideo(nextVideo);
  }, []);

  const pickImages = useCallback(async (): Promise<string | null> => {
    const remaining = MAX_POST_IMAGES - images.length;
    if (remaining <= 0) return `Можно прикрепить не более ${MAX_POST_IMAGES} фото.`;

    let assets: FloraCameraAsset[];
    try {
      assets = await pickImage({ source: "gallery", mediaType: "images", allowsMultiple: true });
    } catch (error) {
      return galleryPickError(error);
    }
    if (assets.length === 0) return null;

    const nextDrafts: DraftPostImage[] = [];
    let skippedInvalid = 0;

    for (const asset of assets) {
      if (images.length + nextDrafts.length >= MAX_POST_IMAGES) break;
      const id = newDraftId();
      nextDrafts.push({
        id,
        uri: asset.uri,
        contentType: "image/jpeg",
        fileName: "photo.jpg",
        preparing: true,
      });
      void preparePostImage(asset)
        .then((prepared) => {
          setImages((current) =>
            current.map((image) =>
              image.id === id
                ? {
                    ...image,
                    uri: prepared.uri,
                    contentType: prepared.mimeType,
                    fileName: prepared.fileName,
                    preparing: false,
                  }
                : image,
            ),
          );
        })
        .catch(() => {
          skippedInvalid += 1;
          setImages((current) => current.filter((image) => image.id !== id));
        });
    }

    if (nextDrafts.length > 0) {
      setVideo(null);
      setImages((prev) => [...prev, ...nextDrafts]);
    }

    if (nextDrafts.length === 0 && skippedInvalid > 0) {
      return "Поддерживаются JPEG, PNG и WebP до 5 МБ.";
    }
    return null;
  }, [images.length]);

  const pickVideo = useCallback(async (): Promise<string | null> => {
    let assets: FloraCameraAsset[];
    try {
      assets = await pickImage({ source: "gallery", mediaType: "videos", allowsMultiple: false });
    } catch (error) {
      return galleryPickError(error);
    }
    const asset = assets[0];
    if (!asset) return null;

    const mime = normalizeVideoMime(asset.mimeType, asset.fileName);
    if (!mime) return "Поддерживаются MP4 и MOV.";

    // The camera module reports the copied file's size; no extra stat call.
    if (asset.sizeBytes > MAX_POST_VIDEO_BYTES) return "Видео до 200 МБ.";

    const name = asset.fileName.trim() || "video.mp4";
    setVideo({
      id: newDraftId(),
      uri: asset.uri,
      contentType: mime,
      fileName: name,
    });
    setImages([]);
    return null;
  }, []);

  const hasPendingPrepare = images.some((image) => image.preparing);
  const readyImageFiles: ComposeUploadFile[] = images
    .filter((image) => !image.preparing && !image.existingUuid)
    .map((image) => ({
      uri: image.uri,
      fileName: image.fileName,
      mimeType: image.contentType,
    }));

  const videoFile: ComposeUploadFile | null =
    video && !video.existingUuid
      ? { uri: video.uri, fileName: video.fileName, mimeType: video.contentType }
      : null;

  return {
    images,
    video,
    hasPendingPrepare,
    readyImageFiles,
    videoFile,
    clearMedia,
    removeImageAt,
    clearVideo,
    resetMedia,
    pickImages,
    pickVideo,
  };
}
