import { asRecord, readBool, readNum, readStr, type ParseContext } from "./parse.js";

export type NotificationPayload = {
  kind?: string;
  deviceUuid?: string;
  deviceName?: string;
  platform?: string | null;
  sessionId?: string;
};

export type NotificationDto = {
  notificationUuid: string;
  type: string;
  category: "social" | "developer";
  text: string;
  createdAt: string;
  isRead: boolean;
  postUuid?: string | null;
  commentUuid?: string | null;
  payload?: NotificationPayload | null;
};

function parseNotificationPayload(raw: unknown, ctx?: ParseContext): NotificationPayload | null {
  const o = asRecord(raw);
  if (!o) return null;
  const fb = ctx?.onPascalFallback;
  const kind = readStr(o, ["kind", "Kind"], fb);
  const deviceUuid = readStr(o, ["deviceUuid", "DeviceUuid"], fb);
  const deviceName = readStr(o, ["deviceName", "DeviceName"], fb);
  const platform = readStr(o, ["platform", "Platform"], fb);
  const sessionId = readStr(o, ["sessionId", "SessionId"], fb);
  return {
    ...(kind ? { kind } : {}),
    ...(deviceUuid ? { deviceUuid } : {}),
    ...(deviceName ? { deviceName } : {}),
    ...(platform ? { platform } : {}),
    ...(sessionId ? { sessionId } : {}),
  };
}

export function parseNotification(raw: unknown, ctx?: ParseContext): NotificationDto | null {
  const o = asRecord(raw);
  if (!o) return null;
  const fb = ctx?.onPascalFallback;
  const notificationUuid = readStr(o, ["notificationUuid", "NotificationUuid"], fb);
  if (!notificationUuid) return null;
  const categoryRaw = readStr(o, ["category", "Category"], fb).toLowerCase();
  const payload = parseNotificationPayload(o.payload ?? o.Payload, ctx);
  return {
    notificationUuid,
    type: readStr(o, ["type", "Type"], fb) || "default",
    category: categoryRaw === "developer" ? "developer" : "social",
    text: readStr(o, ["text", "Text"], fb),
    createdAt: readStr(o, ["createdAt", "CreatedAt"], fb),
    isRead: readBool(o, ["isRead", "IsRead"], fb),
    postUuid: readStr(o, ["postUuid", "PostUuid"], fb) || null,
    commentUuid: readStr(o, ["commentUuid", "CommentUuid"], fb) || null,
    ...(payload ? { payload } : {}),
  };
}

export function parseNotificationsList(raw: unknown, ctx?: ParseContext): NotificationDto[] {
  if (Array.isArray(raw)) {
    return raw.map((x) => parseNotification(x, ctx)).filter((x): x is NotificationDto => x !== null);
  }
  const o = asRecord(raw);
  if (!o) return [];
  const itemsRaw = o.items ?? o.Items;
  if (!Array.isArray(itemsRaw)) return [];
  return itemsRaw.map((x) => parseNotification(x, ctx)).filter((x): x is NotificationDto => x !== null);
}

export function parseUnreadCount(raw: unknown, ctx?: ParseContext): number {
  const o = asRecord(raw);
  if (!o) return 0;
  const fb = ctx?.onPascalFallback;
  return readNum(o, ["count", "Count", "unreadCount", "UnreadCount"], fb) ?? 0;
}
