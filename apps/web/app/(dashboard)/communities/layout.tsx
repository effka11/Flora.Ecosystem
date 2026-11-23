import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Сообщества");

export default function CommunitiesLayout({ children }: { children: ReactNode }) {
  return children;
}
