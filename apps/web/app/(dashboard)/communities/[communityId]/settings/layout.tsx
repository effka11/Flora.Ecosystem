import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Настройки сообщества");

export default function CommunitySettingsLayout({ children }: { children: ReactNode }) {
  return children;
}
