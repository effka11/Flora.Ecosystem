import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Сообщения");

export default function MessagesLayout({ children }: { children: ReactNode }) {
  return children;
}
