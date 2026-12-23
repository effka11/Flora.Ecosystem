import { useCallback, useEffect, useRef, useState } from "react";
import { floraNewUuid } from "@/lib/flora_uuid";
import { mergeMessageImageFiles, type MergeMessageImagesResult } from "@/lib/message_images";
import { MAX_MESSAGE_VIDEOS } from "@/lib/message_videos";
import {
  cancelMessageImagePrepare,
  scheduleMessageImagePrepare,
} from "@/lib/message_image_send_prepare";
import {
  cancelMessageVideoPrepare,
  scheduleMessageVideoPrepare,
} from "@/lib/message_video_send_prepare";
import { cancelVoicePrepare, scheduleVoiceTranscode } from "@/lib/voice_send_prepare";
import { MAX_STAGED_VOICES } from "@/lib/message_stage";
import type { DraftVoiceBlock } from "./message_blocks";
import type { RecordedVoiceDraft } from "./use_voice_recorder";

export type ComposeMode = "text" | "voice";

export type DraftImage = {
  id: string;
  sourceFile: File;
  /** URL маленького превью (появляется после подготовки); пусто — ещё готовится. */
  objectUrl: string;
  preparing: boolean;
  /** Prepared JPEG/PNG/WebP size; 0 while preparation is still running. */
  sizeBytes: number;
};

export type DraftVideo = {
  id: string;
  sourceFile: File;
  objectUrl: string;
  contentType: string;
  durationMs: number;
  width: number;
  height: number;
  preparing: boolean;
  sizeBytes: number;
};

/** Voice take in the shared attachment stage. */
export type DraftVoice = DraftVoiceBlock & {
  sizeBytes: number;
};

function makeVoiceBlock(voice: RecordedVoiceDraft): DraftVoice {
  return {
    id: floraNewUuid(),
    kind: "voice",
    blob: voice.blob,
    objectUrl: URL.createObjectURL(voice.blob),
    durationMs: voice.durationMs,
    waveform: voice.waveform,
    contentType: voice.contentType,
    sizeBytes: voice.blob.size,
  };
}

export function useMessageComposeDraft() {
  const [mode, setMode] = useState<ComposeMode>("text");
  const [text, setText] = useState("");
  const [images, setImages] = useState<DraftImage[]>([]);
  const imagesRef = useRef<DraftImage[]>([]);
  const [videos, setVideos] = useState<DraftVideo[]>([]);
  const videosRef = useRef<DraftVideo[]>([]);
  const [voices, setVoices] = useState<DraftVoice[]>([]);
  const voicesRef = useRef<DraftVoice[]>([]);

  imagesRef.current = images;
  videosRef.current = videos;
  voicesRef.current = voices;

  useEffect(
    () => () => {
      for (const voice of voicesRef.current) {
        cancelVoicePrepare(voice.id);
        URL.revokeObjectURL(voice.objectUrl);
      }
      for (const image of imagesRef.current) {
        if (image.objectUrl) URL.revokeObjectURL(image.objectUrl);
      }
      for (const video of videosRef.current) URL.revokeObjectURL(video.objectUrl);
    },
    [],
  );

  const openVoiceMode = useCallback(() => {
    setMode("voice");
  }, []);

  const openTextMode = useCallback(() => {
    setMode("text");
  }, []);

  const clearVoices = useCallback(() => {
    setVoices((prev) => {
      for (const voice of prev) {
        cancelVoicePrepare(voice.id);
        URL.revokeObjectURL(voice.objectUrl);
      }
      return [];
    });
  }, []);

  const addVoiceFromRecording = useCallback((recorded: RecordedVoiceDraft): DraftVoice | null => {
    if (voicesRef.current.length >= MAX_STAGED_VOICES) {
      setMode("text");
      return null;
    }
    const block = makeVoiceBlock(recorded);
    void scheduleVoiceTranscode(block.id, block.blob).catch(() => undefined);
    setVoices((prev) => [...prev, block]);
    setMode("text");
    return block;
  }, []);

  const removeVoiceAt = useCallback((index: number) => {
    setVoices((prev) => {
      const removed = prev[index];
      if (removed) {
        cancelVoicePrepare(removed.id);
        URL.revokeObjectURL(removed.objectUrl);
      }
      return prev.filter((_, i) => i !== index);
    });
  }, []);

  const mergeImages = useCallback((files: FileList | File[]): MergeMessageImagesResult => {
    const prev = imagesRef.current;
    const result = mergeMessageImageFiles(
      prev.map((image) => image.sourceFile),
      files,
    );

    const nextDrafts: DraftImage[] = [];
    for (const file of result.next) {
      const existing = prev.find((image) => image.sourceFile === file);
      if (existing) {
        nextDrafts.push(existing);
        continue;
      }

      const id = floraNewUuid();
      const draft: DraftImage = {
        id,
        sourceFile: file,
        objectUrl: "",
        preparing: true,
        sizeBytes: 0,
      };
      void scheduleMessageImagePrepare(id, file)
        .then((prepared) => {
          const previewUrl = URL.createObjectURL(prepared.previewBlob);
          setImages((current) => {
            const item = current.find((image) => image.id === id);
            if (!item) {
              URL.revokeObjectURL(previewUrl);
              return current;
            }
            if (item.objectUrl) URL.revokeObjectURL(item.objectUrl);
            return current.map((image) =>
              image.id === id
                ? {
                    ...image,
                    objectUrl: previewUrl,
                    preparing: false,
                    sizeBytes: prepared.blob.size,
                  }
                : image,
            );
          });
        })
        .catch(() => {
          setImages((current) => {
            const item = current.find((image) => image.id === id);
            if (item?.objectUrl) URL.revokeObjectURL(item.objectUrl);
            return current.filter((image) => image.id !== id);
          });
        });
      nextDrafts.push(draft);
    }

    for (const removed of prev) {
      if (!nextDrafts.some((image) => image.id === removed.id)) {
        cancelMessageImagePrepare(removed.id);
        URL.revokeObjectURL(removed.objectUrl);
      }
    }

    setImages(nextDrafts);
    return result;
  }, []);

  const removeImageAt = useCallback((index: number) => {
    setImages((prev) => {
      const removed = prev[index];
      if (removed) {
        cancelMessageImagePrepare(removed.id);
        if (removed.objectUrl) URL.revokeObjectURL(removed.objectUrl);
      }
      return prev.filter((_, i) => i !== index);
    });
  }, []);

  const clearImages = useCallback(() => {
    setImages((prev) => {
      for (const image of prev) {
        cancelMessageImagePrepare(image.id);
        if (image.objectUrl) URL.revokeObjectURL(image.objectUrl);
      }
      return [];
    });
  }, []);

  const addVideoFromFile = useCallback((file: File) => {
    if (videosRef.current.length >= MAX_MESSAGE_VIDEOS) return;
    const id = floraNewUuid();
    const objectUrl = URL.createObjectURL(file);
    const placeholder: DraftVideo = {
      id,
      sourceFile: file,
      objectUrl,
      contentType: file.type || "video/mp4",
      durationMs: 0,
      width: 0,
      height: 0,
      preparing: true,
      sizeBytes: file.size,
    };

    setVideos((prev) => [...prev, placeholder]);

    void scheduleMessageVideoPrepare(id, file)
      .then((prepared) => {
        setVideos((current) => {
          const item = current.find((video) => video.id === id);
          if (!item) return current;
          URL.revokeObjectURL(item.objectUrl);
          return current.map((video) =>
            video.id === id
              ? {
                  ...video,
                  objectUrl: URL.createObjectURL(prepared.blob),
                  contentType: prepared.contentType,
                  durationMs: prepared.durationMs,
                  width: prepared.width,
                  height: prepared.height,
                  preparing: false,
                  sizeBytes: prepared.blob.size,
                }
              : video,
          );
        });
      })
      .catch(() => {
        setVideos((current) => {
          const item = current.find((video) => video.id === id);
          if (item) URL.revokeObjectURL(item.objectUrl);
          return current.filter((video) => video.id !== id);
        });
      });
  }, []);

  const removeVideoAt = useCallback((index: number) => {
    setVideos((prev) =>
      prev.filter((video, i) => {
        if (i !== index) return true;
        cancelMessageVideoPrepare(video.id);
        URL.revokeObjectURL(video.objectUrl);
        return false;
      }),
    );
  }, []);

  const clearVideos = useCallback(() => {
    setVideos((prev) => {
      for (const video of prev) {
        cancelMessageVideoPrepare(video.id);
        URL.revokeObjectURL(video.objectUrl);
      }
      return [];
    });
  }, []);

  const reset = useCallback(() => {
    setText("");
    clearVoices();
    clearImages();
    clearVideos();
    setMode("text");
  }, [clearVoices, clearImages, clearVideos]);

  const canSend =
    text.trim().length > 0 || images.length > 0 || videos.length > 0 || voices.length > 0;

  const mediaPreparing =
    images.some((image) => image.preparing) || videos.some((video) => video.preparing);

  return {
    mode,
    text,
    setText,
    images,
    mergeImages,
    removeImageAt,
    clearImages,
    videos,
    addVideoFromFile,
    removeVideoAt,
    clearVideos,
    voices,
    addVoiceFromRecording,
    removeVoiceAt,
    clearVoices,
    mediaPreparing,
    openVoiceMode,
    openTextMode,
    reset,
    canSend,
  };
}
