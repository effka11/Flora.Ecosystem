import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Сообщество");

export default function CommunityLayout({ children }: { children: ReactNode }) {
  return children;
}
